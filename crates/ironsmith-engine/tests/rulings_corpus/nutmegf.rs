//! Ratchet through Relentless Assault.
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
    specific: Option<ObjectId>,
    pay_life: bool,
    red: bool,
    modes: Vec<usize>,
    last: bool,
    number: u32,
    pending_equipment: Vec<ObjectId>,
    zero: bool,
    reverse: bool,
    options: Vec<String>,
    seen: Vec<(PlayerId, usize, usize)>,
    targets: Vec<Target>,
    followup_targets: Vec<Target>,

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
        self.number.clamp(c.min, c.max)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.no && c.can_accept
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        self.choices.push(c.player);
        if self.zero && c.description.to_lowercase().contains("mode") {
            return vec![];
        }
        if let Some(x) = self.specific
            && let Some(o) = c.options.iter().find(|o| o.legal && o.object_id == Some(x))
        {
            return vec![o.index];
        }
        if self.pay_life
            && let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.description.to_lowercase().contains("life"))
        {
            return vec![o.index];
        }
        if !self.modes.is_empty() && c.description.to_lowercase().contains("mode") {
            return self.modes.clone();
        }
        if self.last
            && c.options.len() > 1
            && !c.options.iter().any(|o| o.description == "Confirm payment")
        {
            return vec![c.options.iter().filter(|o| o.legal).last().unwrap().index];
        }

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
        if self.seen.len() > 1 && !self.followup_targets.is_empty() {
            return self.followup_targets.clone();
        }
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
        if !self.pending_equipment.is_empty() {
            for &x in &self.pending_equipment {
                assert!(
                    g.object(x).unwrap().attached_to.is_none(),
                    "Equipment moved while attachment choices were still being made"
                );
            }
            for candidate in c.candidates.iter().filter(|o| o.legal) {
                if let Some(i) = self.prefer.iter().position(|&id| id == candidate.id) {
                    return vec![self.prefer.remove(i)];
                }
            }
        }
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
fn mana(g: &mut GameState, x: ObjectId, last: bool) {
    let mut all = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter_map(|a| match a {
            LegalAction::ActivateManaAbility {
                source,
                ability_index,
            } if source == x => Some(ability_index),
            _ => None,
        });
    let idx = if last { all.last() } else { all.next() }.unwrap();
    ironsmith::special_actions::perform_activate_mana_ability(
        g,
        A,
        x,
        idx,
        &mut Decide {
            red: last,
            ..Default::default()
        },
    )
    .unwrap();
}
fn action(g: &GameState, x: ObjectId) -> Vec<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
        .collect()
}
fn last(g: &mut GameState, x: ObjectId, d: &mut Decide) {
    let a = action(g, x).pop().unwrap();
    super::myriad::act(g, A, a, d).unwrap();
}
fn combat(g: &mut GameState) -> TriggerQueue {
    g.turn.step = Some(Step::CombatDamage);
    let cs = g.combat.clone().unwrap();
    let ev = ironsmith::execute_combat_damage_step(g, &cs, false);
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::queue_combat_damage_triggers(g, &ev, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
use ironsmith::{
    StaticAbility as S, TriggerEvent,
    events::{DamageEvent, DamageTarget, EventCause},
};

fn hit(g: &GameState, s: ObjectId, p: PlayerId) -> TriggerQueue {
    let ev = TriggerEvent::new_with_provenance(
        DamageEvent::with_cause(
            s,
            DamageTarget::Player(p),
            3,
            true,
            EventCause::combat_damage(s),
        ),
        Default::default(),
    );
    let mut q = TriggerQueue::new();
    q.entries.extend(ironsmith::check_triggers(g, &ev));
    q
}
fn close(g: &mut GameState) {
    g.combat = None;
    g.turn.phase = Phase::NextMain;
    g.turn.step = None;
    g.turn.priority_player = Some(A);
}
fn prog(g: &mut GameState, s: ObjectId, trig: bool, n: usize, ts: Vec<Target>) {
    let (i, pr) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Triggered(x) if trig => Some((i, x.effects)),
            AbilityKind::Activated(x) if !trig => Some((i, x.effects)),
            _ => None,
        })
        .nth(n)
        .unwrap();
    g.push_to_stack(
        StackEntry::ability(s, A, pr)
            .with_ability_index(i)
            .with_targets(ts),
    );
}
fn on(g: &mut GameState, id: ObjectId, d: &mut Decide) {
    let mut q = drain(g);
    q.entries.retain(|e| e.source == id);
    assert_eq!(q.entries.len(), 1);
    runq(g, q, d);
}
fn aid(g: &mut GameState, x: ObjectId, n: i32) {
    g.push_to_stack(StackEntry::ability(x, A, vec![Effect::gain_life(n)]));
    yes(g);
}
fn ratchet(c: &Case) {
    let mut g = game();
    let mut d = Decide::default();
    for f in &c.faces {
        g.register_linked_face_definition(f);
    }
    match c.id {
        52133 | 52134 => {
            let x = place(&mut g, &c.def, A);
            if c.id == 52133 {
                let u = body(Subtype::Elf, 1, 1).lifelink().build();
                let a = place(&mut g, &u, A);
                let b = place(&mut g, &u, A);
                go(&mut g, &[a, b]);
                let q = combat(&mut g);
                assert_eq!(stack(&mut g, q, x), 2);
                yes(&mut g);
                assert_eq!(g.current_name(x).unwrap(), "Ratchet, Rescue Racer");
                yes(&mut g);
                assert_eq!(g.current_name(x).unwrap(), "Ratchet, Rescue Racer");
            } else {
                aid(&mut g, x, 2);
                assert_eq!(after(&mut g, x), 1);
                assert!(g.stack[0].targets.is_empty());
                let y = put(&mut g, &plain(T::Artifact, 2), G);
                yes(&mut g);
                assert_eq!(after(&mut g, x), 1);
                assert_eq!(g.stack[0].targets, vec![O(y)]);
                yes(&mut g);
                assert!(g.is_tapped(g.battlefield[1]));
            }
        }
        52146 => {
            let x = place(&mut g, &c.def, A);
            let y = put(&mut g, &named("Konda's Banner", "konda-s-banner"), G);
            let k = g.object(y).unwrap().stable_id;
            let q = hit(&g, x, B);
            assert_eq!(stack(&mut g, q, x), 1);
            yes(&mut g);
            assert_eq!(after(&mut g, x), 1);
            assert_eq!(g.stack[0].targets, vec![O(y)]);
            yes(&mut g);
            let t = g.find_object_by_stable_id(k).unwrap();
            assert!(g.battlefield.contains(&t));
            assert_eq!(g.object(t).unwrap().attached_to, None);
        }
        52152 => {
            let x = place(&mut g, &c.def, A);
            let y = vanilla(&mut g);
            let t = put(&mut g, &named("Shock", "shock"), H);
            fund(&mut g, "r");
            // act() already stacks crime triggers from its local queue.
            d.targets = vec![Pl(B)];
            d.followup_targets = vec![O(y)];
            cast(&mut g, t, &mut d);
            assert_eq!(g.stack[0].targets, vec![Pl(B)]);
            assert_eq!(g.stack.len(), 2);
            assert_eq!(g.stack[1].object_id, x);
            assert_eq!(g.stack[1].targets, vec![O(y)]);
            assert!(g.stack[1].chosen_modes.is_none());
            for last in [true, false] {
                let mut h = g.clone();
                pop(
                    &mut h,
                    &mut Decide {
                        last,
                        ..Default::default()
                    },
                );
                assert_eq!(h.object_has_ability(y, &S::lifelink()), last);
                assert_eq!(h.object_has_ability(y, &S::menace()), !last);
            }
        }
        52170 => {
            let x = place(&mut g, &c.def, A);
            let t = vanilla(&mut g);
            let e = named_a(&mut g, "Konda's Banner", "konda-s-banner");
            attach(&mut g, e, x);
            d.targets = vec![O(e), O(t)];
            let q = go(&mut g, &[x, t]);
            runq(&mut g, q, &mut d);
            assert_eq!(g.stack[0].targets, d.targets);
            yes(&mut g);
            assert_eq!(
                g.object(e).unwrap().attached_to,
                Some(AttachmentTarget::Object(x))
            );
        }
        52171 => {
            let x = place(&mut g, &c.def, A);
            let t = g.create_object_from_definition(&named("Shock", "shock"), B, H);
            g.players[1].mana_pool.add(ironsmith::ManaSymbol::Red, 1);
            g.turn.priority_player = Some(B);
            d.prefer.push(x);
            let a = ironsmith::compute_legal_actions(&g, B)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==t))
                .unwrap();
            super::myriad::act(&mut g, B, a, &mut d).unwrap();
            after(&mut g, x);
            assert_eq!(g.stack.len(), 2);
            set(&mut g, x, 6);
            for gone in [false, true] {
                let mut h = g.clone();
                if gone {
                    h.move_object_by_effect(x, G).unwrap();
                }
                yes(&mut h);
                assert_eq!(h.players[1].life, 14);
            }
        }
        52180 | 52183 => {
            let t = fighter(&mut g, B, Subtype::Elf);
            let x = enter(&mut g, &c.def, &mut d);
            d.zero = c.id == 52183;
            d.prefer.push(t);
            if c.id == 52180 {
                d.modes = vec![0];
            }
            on(&mut g, x, &mut d);
            if c.id == 52183 {
                assert!(g.stack.is_empty());
            } else {
                g.move_object_by_effect(x, G).unwrap();
                yes(&mut g);
                assert_eq!(g.damage_on(t), 0);
            }
        }
        52191 => {
            let t = fighter(&mut g, B, Subtype::Elf);
            for _ in 0..2 {
                put(&mut g, &plain(T::Instant, 1), G);
            }
            let x = put(&mut g, &c.def, H);
            fund(&mut g, "2rr");
            d.number = 2;
            d.prefer.push(t);
            cast(&mut g, x, &mut d);
            assert_eq!(g.stack[0].targets, vec![O(t)]);
            yes(&mut g);
            assert_eq!(g.players[1].life, 18);
        }
        52244 => {
            named_a(&mut g, "Glorious Anthem", "glorious-anthem");
            let y = fighter(&mut g, B, Subtype::Elf);
            let x = enter(&mut g, &c.def, &mut d);
            let n = g.current_power(x).unwrap();
            d.targets = vec![O(y)];
            on(&mut g, x, &mut d);
            set(&mut g, x, 10);
            yes(&mut g);
            assert_eq!(g.damage_on(y), n as u32);
        }
        52252 | 52253 => {
            g = table(3);
            let a = fighter(&mut g, A, Subtype::Zombie);
            let b = fighter(&mut g, B, Subtype::Elf);
            let z = fighter(&mut g, C, Subtype::Elf);
            fighter(&mut g, B, Subtype::Human);
            fighter(&mut g, C, Subtype::Human);
            let x = enter(&mut g, &c.def, &mut d);
            assert_eq!(after(&mut g, x), 1);
            d.allowed.push(a);
            pop(&mut g, &mut d);
            assert!(!g.battlefield.contains(&a));
            assert!(g.battlefield.contains(&b) && g.battlefield.contains(&z));
            assert_eq!(after(&mut g, x), 1);
            let mut choices = Decide::default();
            choices.prefer = vec![b, z];
            pop(&mut g, &mut choices);
            assert!(!g.battlefield.contains(&b) && !g.battlefield.contains(&z));
            assert_eq!(g.battlefield.len(), 3);
            if c.id == 52252 {
                return;
            }
            assert_eq!(
                choices
                    .record
                    .iter()
                    .map(|r| (r.0, r.2))
                    .collect::<Vec<_>>(),
                vec![(B, 5), (C, 5)]
            );
        }
        52257 => {
            let x = place(&mut g, &c.def, A);
            let t = fighter(&mut g, B, Subtype::Human);
            g.set_as_commander(t, B);
            let stable = g.object(t).unwrap().stable_id;
            g.refresh_continuous_state().unwrap();
            ironsmith::effects::DestroyEffect::with_spec(ironsmith::ChooseSpec::SpecificObject(t))
                .execute(&mut g, &mut EffectContext::new_default(x, A))
                .unwrap();
            let z = g.find_object_by_stable_id(stable).unwrap();
            assert!(g.exile.contains(&z));
            assert_eq!(g.counter_count(x, P), 3);
            let k = g.object(z).unwrap().stable_id;
            ironsmith::game_loop::check_and_apply_sbas_with(
                &mut g,
                &mut TriggerQueue::new(),
                &mut d,
            )
            .unwrap();
            assert_eq!(
                g.object(g.find_object_by_stable_id(k).unwrap())
                    .unwrap()
                    .zone,
                Zone::Command
            );
        }
        52263 => {
            let x = place(&mut g, &c.def, A);
            let t = fighter(&mut g, B, Subtype::Elf);
            let n = g.current_power(x).unwrap();
            d.prefer.push(t);
            let q = go(&mut g, &[x]);
            runq(&mut g, q, &mut d);
            yes(&mut g);
            assert_eq!(g.damage_on(t), 3);
            assert_eq!(g.players[1].life, 20 - (n - 3));
        }
        _ => unreachable!(),
    }
}
fn read(c: &Case) {
    let mut g = game();
    let mut d = Decide::default();
    match c.id {
        52289 => {
            let t = fighter(&mut g, B, Subtype::Elf);
            g.tap(t);
            spell(&mut g, &c.def, A, vec![O(t)], 0);
            yes(&mut g);
            assert_eq!(g.current_controller(t), Some(A));
            assert!(!g.is_tapped(t));
            change(&mut g, t, Modification::ChangeController(B));
            let q = drain(&mut g);
            runq(&mut g, q, &mut d);
            if !g.stack.is_empty() {
                yes(&mut g);
            }
            assert_eq!(g.current_controller(t), Some(B));
            assert!(g.is_tapped(t));
        }
        52299 => {
            let t = named_a(&mut g, "Grand Master of Flowers", "grand-master-of-flowers");
            g.add_counters(t, CounterType::Loyalty, 7).unwrap();
            assert!(g.current_is_creature(t));
            let x = place(&mut g, &c.def, B);
            attach(&mut g, x, t);
            change(&mut g, t, Modification::SetColors(ironsmith::ColorSet::RED));
            assert!(g.current_is_creature(t));
            assert!(!g.object_has_ability(t, &S::indestructible()));
        }
        52317 => {
            for _ in 0..2 {
                vanilla(&mut g);
            }
            for _ in 0..4 {
                fighter(&mut g, B, Subtype::Elf);
            }
            spell(&mut g, &c.def, A, vec![], 0);
            yes(&mut g);
            assert_eq!(g.battlefield.len(), 5);
            assert_eq!(g.players[1].graveyard.len(), 1);
        }
        52348 => {
            let x = place(&mut g, &c.def, A);
            let n = g.current_power(x).unwrap();
            let q = go(&mut g, &[x]);
            assert_eq!(stack(&mut g, q, x), 1);
            for i in 0..2 {
                g.add_player_counters_with_source(A, CounterType::Energy, 2, None, None)
                    .unwrap();
                if i == 0 {
                    yes(&mut g);
                }
                assert_eq!(g.current_power(x), Some(n + 3));
            }
        }
        52359 => {
            let x = place(&mut g, &c.def, A);
            let t = vanilla(&mut g);
            let q = go(&mut g, &[t]);
            assert_eq!(stack(&mut g, q, x), 1);
            yes(&mut g);
            assert!(g.current_has_subtype(g.battlefield[2], Subtype::Gremlin));
        }
        52373 => {
            let x = put(&mut g, &c.def, H);
            fund(&mut g, "2b");
            cast(&mut g, x, &mut d);
            assert_eq!(g.players[0].life, 20);
            let t = g.stack[0].object_id;
            spell(
                &mut g,
                &named("Counterspell", "counterspell"),
                B,
                vec![O(t)],
                0,
            );
            yes(&mut g);
            assert!(g.stack.is_empty());
            assert_eq!(g.players[0].life, 20);
        }
        52377 | 52378 => {
            let t = vanilla(&mut g);
            cards(&mut g, 3);
            spell(&mut g, &c.def, A, vec![], 3);
            d.no = c.id == 52377;
            pop(&mut g, &mut d);
            if c.id == 52377 {
                assert!(g.battlefield.contains(&t));
                assert!(g.players[0].hand.is_empty());
                assert_eq!(g.players[0].graveyard.len(), 4);
            } else {
                assert!(!g.battlefield.contains(&t));
                assert_eq!(g.players[0].hand.len(), 1);
                assert_eq!(d.record[0].1, 3);
            }
        }
        52383 => {
            let t = vanilla(&mut g);
            for _ in 0..2 {
                spell(&mut g, &c.faces[1], A, vec![], 0);
                yes(&mut g);
            }
            go(&mut g, &[t]);
            combat(&mut g);
            assert_eq!(g.players[0].life, 23);
            assert!(g.object_has_ability(t, &S::deathtouch()));
        }
        52413 | 52414 => {
            for mode in 0..2 {
                let mut h = game();
                let x = vanilla(&mut h);
                let y = filler(&mut h, B, T::Land, F);
                h.tap(y);
                let t = put(&mut h, &c.def, H);
                fund(&mut h, "2uu");
                let mut dm = Decide {
                    modes: vec![mode],
                    number: 2,
                    targets: vec![O(x), O(y)],
                    ..Default::default()
                };
                cast(&mut h, t, &mut dm);
                assert_eq!(h.stack[0].chosen_modes, Some(vec![mode]));
                assert_eq!(h.stack[0].targets, dm.targets);
                yes(&mut h);
                assert_eq!(h.is_tapped(x), mode == 0);
                assert_eq!(h.is_tapped(y), mode == 0);
            }
        }
        52428 | 52429 => {
            let s = place(&mut g, &c.def, A);
            let t = named_a(&mut g, "Ancient Tomb", "ancient-tomb");
            let mut types = vec![Subtype::Plains];
            if c.id == 52428 {
                change(
                    &mut g,
                    s,
                    Modification::RewriteText(
                        ironsmith_core::TextChange::basic_land_type(
                            Subtype::Swamp,
                            Subtype::Plains,
                        )
                        .unwrap(),
                    ),
                );
            } else {
                types.push(Subtype::Swamp);
            }
            change(&mut g, t, Modification::AddSubtypes(types));
            let mut v = vec![];
            for red in [true, false] {
                let mut h = g.clone();
                let idx = ironsmith::compute_legal_actions(&h, A)
                    .unwrap()
                    .into_iter()
                    .find_map(|a| match a {
                        LegalAction::ActivateManaAbility {
                            source,
                            ability_index,
                        } if source == t => Some(ability_index),
                        _ => None,
                    })
                    .unwrap();
                ironsmith::special_actions::perform_activate_mana_ability(
                    &mut h,
                    A,
                    t,
                    idx,
                    &mut Decide {
                        red,
                        ..Default::default()
                    },
                )
                .unwrap();
                let p = &h.players[0].mana_pool;
                v.push((p.red, p.green));
            }
            v.sort();
            assert_eq!(v, [(0, 2), (2, 0)]);
        }
        52432 => {
            let a = filler(&mut g, A, T::Land, H);
            for _ in 0..2 {
                filler(&mut g, B, T::Land, H);
            }
            spell(&mut g, &c.def, A, vec![], 0);
            g.move_object_by_effect(a, G).unwrap();
            yes(&mut g);
            let x = g.battlefield[0];
            filler(&mut g, A, T::Land, H);
            assert_eq!(g.counter_count(x, P), 2);
        }
        _ => unreachable!(),
    }
}
fn reap(c: &Case) {
    let mut g = game();
    let mut d = Decide::default();
    match c.id {
        52451 => {
            for n in 1usize..4 {
                let mut h = game();
                for name in ["Forest", "Island", "Plains", "Swamp"] {
                    let x = put(&mut h, &named(name, &name.to_lowercase()), L);
                    if d.allowed.len() < n {
                        d.allowed.push(x);
                    }
                }
                spell(&mut h, &c.def, A, vec![], 0);
                pop(&mut h, &mut d);
                assert_eq!(h.players[0].hand.len(), n.saturating_sub(2));
                assert_eq!(h.players[0].library.len(), 4 - n);
                d.allowed.clear();
            }
        }
        52453 | 52462 => {
            let x = place(&mut g, &c.def, A);
            if c.id == 52453 {
                let t = put(&mut g, &plain(T::Creature, 0), L);
                g.refresh_continuous_state().unwrap();
                assert!(g.current_has_static_ability_id(x, S::look_at_top_card_of_library().id()));
                assert!(offers(&g, t).is_empty());
            } else {
                g.set_chosen_creature_type(x, Subtype::Zombie);
                let t = put(&mut g, &named("Skaab Ruinator", "skaab-ruinator"), L);
                fund(&mut g, "1uu");
                assert!(offers(&g, t).is_empty());
                for _ in 0..3 {
                    put(&mut g, &plain(T::Creature, 1), G);
                }
                cast(&mut g, t, &mut d);
                assert_eq!(g.exile.len(), 3);
                assert_eq!(g.players[0].mana_pool.total(), 0);
            }
        }
        52470 | 52471 => {
            let z = place(&mut g, &named("Black Knight", "black-knight"), B);
            let t = filler(&mut g, A, T::Land, G);
            let x = put(&mut g, &c.def, H);
            fund(&mut g, "1g");
            d.targets = vec![O(t), Pl(B)];
            cast(&mut g, x, &mut d);
            assert_eq!(g.stack[0].targets, d.targets);
            g.move_object_by_effect(z, G).unwrap();
            yes(&mut g);
            assert_eq!(g.players[0].hand.len(), 1);
        }
        52473 | 52474 => {
            let def = named("Shock", "shock");
            let a = g.create_object_from_definition(&def, B, H);
            let b = g.create_object_from_definition(&def, B, L);
            g.players[1].mana_pool.add(ironsmith::ManaSymbol::Red, 1);
            d.allowed = if c.id == 52473 { vec![a, b] } else { vec![a] };
            spell(&mut g, &c.def, A, vec![Pl(B)], 1);
            pop(&mut g, &mut d);
            assert!(g.players[1].hand.is_empty());
            assert_eq!(g.exile.len(), d.allowed.len());
            assert!(g.stack.is_empty());
        }
        52476 => {
            let a = filler(&mut g, A, T::Land, G);
            let b = filler(&mut g, A, T::Artifact, G);
            spell(&mut g, &c.def, A, vec![], 2);
            pop(&mut g, &mut d);
            assert_eq!(g.players[0].hand.len(), 2);
            assert!(d.public.contains(&a) && d.public.contains(&b));
        }
        52570 => {
            let x = put(&mut g, &c.def, H);
            fund(&mut g, "1u");
            spell(&mut g, &named("Opt", "opt"), B, vec![], 0);
            assert!(offers(&g, x).is_empty());
            spell(&mut g, &named("Shock", "shock"), B, vec![Pl(A)], 0);
            assert!(!offers(&g, x).is_empty());
        }
        52573 => {
            for z in [F, G, L, X] {
                filler(&mut g, A, T::Artifact, z);
            }
            spell(&mut g, &c.def, A, vec![], 0);
            yes(&mut g);
            assert_eq!(g.players[0].hand.len(), 1);
            assert_eq!(g.players[0].graveyard.len(), 2);
            assert_eq!(g.players[0].library.len(), 1);
            assert_eq!(g.exile.len(), 1);
        }
        52578 => {
            let a = named_a(&mut g, "Sol Ring", "sol-ring");
            let b = named_a(&mut g, "Mind Stone", "mind-stone");
            let mut v = vec![];
            for reverse in [true, false] {
                let mut h = g.clone();
                spell(&mut h, &c.def, A, vec![O(a), O(b)], 0);
                pop(
                    &mut h,
                    &mut Decide {
                        reverse,
                        ..Default::default()
                    },
                );
                assert_eq!(h.players[0].library.len(), 2);
                v.push(h.current_name(h.players[0].library[0]).unwrap());
            }
            assert_ne!(v[0], v[1]);
        }
        _ => unreachable!(),
    }
}
fn copy(g: &mut GameState, x: ObjectId) -> ObjectId {
    ironsmith::effects::CreateTokenCopyEffect::one(ironsmith::ChooseSpec::SpecificObject(x))
        .execute(g, &mut EffectContext::new_default(x, A))
        .unwrap()
        .first_output_object()
        .unwrap()
}
fn reckless(c: &Case) {
    let mut g = game();
    let mut d = Decide::default();
    match c.id {
        52601 => {
            let a = named_a(&mut g, "Bonesplitter", "bonesplitter");
            let b = named_a(&mut g, "Short Sword", "short-sword");
            d.prefer = vec![a, b];
            d.pending_equipment = vec![a, b];
            spell(&mut g, &c.def, A, vec![], 0);
            pop(&mut g, &mut d);
            assert_eq!(g.battlefield.len(), 4);
            let attachments = [a, b].map(|id| g.object(id).unwrap().attached_to.clone().unwrap());
            assert_ne!(attachments[0], attachments[1]);
            assert!(g.stack.is_empty());
        }
        52651 => {
            let x = put(&mut g, &c.def, H);
            filler(&mut g, B, T::Land, H);
            fund(&mut g, "2b");
            cast(&mut g, x, &mut d);
            assert_eq!(g.stack[0].targets, vec![Pl(B)]);
            yes(&mut g);
            assert_eq!(g.players[1].hand.len(), 1);
            assert!(g.battlefield.is_empty());
        }
        52660 => {
            let y = put(&mut g, &plain(T::Artifact, 2), G);
            named_a(&mut g, "March of the Machines", "march-of-the-machines");
            spell(&mut g, &c.def, A, vec![O(y)], 0);
            yes(&mut g);
            let x = g.battlefield[1];
            assert!(g.current_is_creature(x));
            assert_eq!(g.counter_count(x, P), 1);
        }
        52666 => {
            let s = place(&mut g, &c.def, A);
            let t = named_a(&mut g, "Goblin Guide", "goblin-guide");
            filler(&mut g, B, T::Land, L);
            let q = go(&mut g, &[t]);
            assert_eq!(stack(&mut g, q, t), 1);
            activate(&mut g, s, &mut d);
            yes(&mut g);
            assert!(g.combat.as_ref().unwrap().attackers.is_empty());
            assert!(!g.is_tapped(t));
            yes(&mut g);
            assert_eq!(g.players[1].hand.len(), 1);
        }
        52683 => {
            for many in [false, true] {
                let mut h = game();
                let y = put(&mut h, &named("Nethergoyf", "nethergoyf"), L);
                put(&mut h, &plain(T::Artifact, 1), G);
                if many {
                    put(&mut h, &plain(T::Creature, 1), G);
                    put(&mut h, &plain(T::Instant, 1), G);
                }
                let s = enter(&mut h, &c.def, &mut d);
                assert_eq!(after(&mut h, s), 1);
                yes(&mut h);
                assert_eq!(h.players[0].library.contains(&y), many);
                assert_eq!(h.players[0].hand.len(), usize::from(!many));
            }
        }
        52703 => {
            let s = place(&mut g, &c.def, A);
            let t = filler(&mut g, A, T::Land, H);
            super::myriad::act(&mut g, A, LegalAction::PlayLand { land_id: t }, &mut d).unwrap();
            after(&mut g, s);
            assert_eq!(g.stack.len(), 1);
            cards(&mut g, 3);
            yes(&mut g);
            let x = put(&mut g, &plain(T::Artifact, 0), H);
            cast(&mut g, x, &mut d);
            after(&mut g, s);
            assert_eq!(g.stack.len(), 2);
            yes(&mut g);
            assert_eq!(g.players[0].hand.len(), 2);
        }
        52721 => {
            let t = place(&mut g, &named("Ornithopter", "ornithopter"), B);
            spell(&mut g, &c.def, A, vec![O(t)], 5);
            yes(&mut g);
            let y = g.battlefield[0];
            assert!(g.object_has_ability(y, &S::haste()));
            let z = copy(&mut g, y);
            assert!(!g.object_has_ability(z, &S::haste()));
            let q = step(&mut g, Step::End);
            runq(&mut g, q, &mut d);
            yes(&mut g);
            assert!(!g.battlefield.contains(&y) && g.battlefield.contains(&z));
        }
        52730 => {
            let s = place(&mut g, &c.def, A);
            let t = vanilla(&mut g);
            cards(&mut g, 1);
            upkeep(&mut g, s);
            g.move_object_by_effect(s, G).unwrap();
            yes(&mut g);
            assert!(!g.battlefield.contains(&t));
            assert_eq!(g.exile.len(), 1);
            close(&mut g);
            assert!(ironsmith::compute_legal_actions(&g, A).unwrap().contains(
                &LegalAction::PlayLand {
                    land_id: g.exile[0]
                }
            ));
        }
        _ => unreachable!(),
    }
}
fn red(c: &Case) {
    let mut g = game();
    let mut d = Decide::default();
    match c.id {
        52737..=52739 => {
            let s = place(&mut g, &c.def, A);
            let n = g.current_power(s).unwrap();
            let x = place(&mut g, &body(Subtype::Elf, 2, 1).vigilance().build(), A);
            let y = vanilla(&mut g);
            let q = go(&mut g, &[s, x]);
            assert_eq!(stack(&mut g, q, s), 1);
            assert!(!g.is_tapped(x));
            d.prefer.push(x);
            pop(&mut g, &mut d);
            assert!(g.is_tapped(x) && !g.is_tapped(y));
            assert!(
                g.combat
                    .as_ref()
                    .unwrap()
                    .attackers
                    .iter()
                    .any(|a| a.creature == x)
            );
            assert!(g.object_has_ability(s, &S::trample()));
            assert_eq!(g.current_power(s), Some(n + 1));
            assert!(g.stack.is_empty());
        }
        52751 => {
            let s = place(&mut g, &c.def, A);
            let y = vanilla(&mut g);
            prog(&mut g, s, true, 1, vec![]);
            yes(&mut g);
            g.move_object_by_effect(s, G).unwrap();
            for _ in 0..2 {
                let t = put(&mut g, &plain(T::Instant, 0), H);
                cast(&mut g, t, &mut d);
                after(&mut g, s);
                assert_eq!(g.stack.len(), 2);
                assert_eq!(g.stack[1].targets, vec![O(y)]);
                yes(&mut g);
                assert!(g.object_has_ability(y, &S::double_strike()));
                yes(&mut g);
            }
        }
        52752 | 52754..=52756 => {
            g = table(3);
            let s = place(&mut g, &c.def, A);
            let source = named_a(&mut g, "Grizzly Bears", "grizzly-bears");
            let t = copy(&mut g, source);
            g.add_counters(t, P, 2).unwrap();
            set(&mut g, t, 8);
            let q = go(&mut g, &[s]);
            assert_eq!(stack(&mut g, q, s), 1);
            d.last = c.id == 52756;
            pop(&mut g, &mut d);
            let z = *g.battlefield.last().unwrap();
            assert_ne!(z, t);
            assert_eq!(g.current_name(z).unwrap(), "Grizzly Bears");
            assert_eq!(g.current_power(z), Some(2));
            assert!(g.is_tapped(z));
            assert!(!g.creature_attacked_this_turn(z));
            let a = g
                .combat
                .as_ref()
                .unwrap()
                .attackers
                .iter()
                .find(|e| e.creature == z)
                .unwrap();
            if c.id == 52756 {
                assert_eq!(a.target, At::Player(C));
            }
        }
        52757 => {
            let x = vanilla(&mut g);
            put(&mut g, &named("Ornithopter", "ornithopter"), G);
            put(&mut g, &named("Pacifism", "pacifism"), G);
            spell(&mut g, &c.def, A, vec![], 0);
            yes(&mut g);
            assert_eq!(g.battlefield.len(), 3);
            let a = *g
                .battlefield
                .iter()
                .find(|&&id| g.current_name(id).as_deref() == Some("Pacifism"))
                .unwrap();
            assert_eq!(
                g.object(a).unwrap().attached_to,
                Some(AttachmentTarget::Object(x))
            );
        }
        _ => unreachable!(),
    }
}
fn reflect(c: &Case) {
    let mut g = game();
    let mut d = Decide::default();
    match c.id {
        52798..=52800 => {
            let s = place(&mut g, &c.def, A);
            fund(&mut g, "4");
            if c.id == 52798 {
                let t = named_a(&mut g, "Prodigal Sorcerer", "prodigal-sorcerer");
                ability(&mut g, t, false, vec![Pl(A)]);
            } else {
                spell(&mut g, &named("Opt", "opt"), B, vec![], 0);
            }
            assert!(action(&g, s).is_empty());
            let shock = g.create_object_from_definition(&named("Shock", "shock"), B, H);
            g.players[1].mana_pool.add(ironsmith::ManaSymbol::Red, 1);
            g.turn.priority_player = Some(B);
            d.targets = vec![Pl(A)];
            let a = ironsmith::compute_legal_actions(&g, B)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==shock))
                .unwrap();
            super::myriad::act(&mut g, B, a, &mut d).unwrap();
            assert_eq!(g.stack[1].targets, vec![Pl(A)]);
            let x = g.stack[1].object_id;
            g.turn.priority_player = Some(A);
            g.refresh_continuous_state().unwrap();
            let mut short = g.clone();
            short.players[0].mana_pool = Default::default();
            fund(&mut short, "1");
            assert!(action(&short, s).is_empty(), "Shock requires two mana");
            d.targets = vec![O(x)];
            d.number = 2;
            activate(&mut g, s, &mut d);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 2);
            yes(&mut g);
            assert_eq!(g.stack[1].targets, vec![Pl(B)]);
            assert_eq!(g.stack[1].controller, B);
        }
        52811..=52813 => {
            let t = match c.id {
                52811 => {
                    let x = place(&mut g, &named("Den Protector", "den-protector"), B);
                    assert!(g.set_face_down(x));
                    x
                }
                52812 => {
                    let f = subject(
                        &json!({"route":"delver-of-secrets-insectile-aberration","faces":["Delver of Secrets","Insectile Aberration"]}),
                    );
                    for face in &f {
                        g.register_linked_face_definition(face);
                    }
                    let x = place(&mut g, &f[0], B);
                    g.push_to_stack(StackEntry::ability(
                        x,
                        B,
                        vec![Effect::new(ironsmith::effects::TransformEffect::source())],
                    ));
                    yes(&mut g);
                    assert!(g.is_transformed_permanent(x));
                    x
                }
                _ => {
                    let x = place(&mut g, &named("Forest", "forest"), B);
                    change(&mut g, x, Modification::AddCardTypes(vec![T::Creature]));
                    set(&mut g, x, 3);
                    x
                }
            };
            let k = g.object(t).unwrap().stable_id;
            let s = enter(&mut g, &c.def, &mut d);
            assert_eq!(after(&mut g, s), 1);
            yes(&mut g);
            let y = g.find_object_by_stable_id(k).unwrap();
            assert!(g.players[1].hand.contains(&y));
            g.turn.active_player = B;
            g.turn.priority_player = Some(B);
            g.players[1].mana_pool.add(ironsmith::ManaSymbol::Green, 4);
            g.players[1].mana_pool.add(ironsmith::ManaSymbol::Blue, 2);
            let acts = ironsmith::compute_legal_actions(&g, B).unwrap();
            if c.id == 52813 {
                assert!(acts.contains(&LegalAction::PlayLand { land_id: y }));
            } else {
                assert!(
                    acts.iter()
                        .filter(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==y))
                        .count()
                        >= if c.id == 52811 { 2 } else { 1 }
                );
            }
        }
        52818 | 52821 => {
            let a = vanilla(&mut g);
            let b = vanilla(&mut g);
            let x = spell(&mut g, &named("Pyroclasm", "pyroclasm"), B, vec![], 0);
            let t = put(&mut g, &c.def, H);
            fund(&mut g, "3w");
            cast(&mut g, t, &mut d);
            assert_eq!(g.stack[1].targets, vec![Pl(B)]);
            d.prefer.push(x);
            d.specific = Some(x);
            pop(&mut g, &mut d);
            yes(&mut g);
            assert_eq!(g.damage_on(a) + g.damage_on(b), 1);
            assert_eq!(g.players[1].life, 17);
        }
        52847 => {
            let s = place(&mut g, &c.def, A);
            let x = named_a(&mut g, "Elvish Visionary", "elvish-visionary");
            cards(&mut g, 4);
            draw(&mut g, 2);
            d.prefer.push(x);
            on(&mut g, s, &mut d);
            yes(&mut g);
            let t = *g.battlefield.last().unwrap();
            assert_ne!(t, x);
            assert!(g.object_has_ability(t, &S::haste()));
            assert_eq!(after(&mut g, t), 1);
            yes(&mut g);
            assert_eq!(g.players[0].hand.len(), 3);
        }
        52909 => {
            place(&mut g, &c.faces[1], A);
            let a = vanilla(&mut g);
            let b = vanilla(&mut g);
            for _ in 0..2 {
                spell(&mut g, &named("Pyroclasm", "pyroclasm"), B, vec![], 0);
                yes(&mut g);
            }
            assert_eq!(g.damage_on(a), 2);
            assert_eq!(g.damage_on(b), 2);
        }
        _ => unreachable!(),
    }
}
fn rein(c: &Case) {
    let mut g = game();
    let mut d = Decide::default();
    match c.id {
        52920 => {
            let a = put(&mut g, &named("Grizzly Bears", "grizzly-bears"), G);
            let b = put(&mut g, &named("Runeclaw Bear", "runeclaw-bear"), G);
            let x = put(&mut g, &c.def, H);
            d.targets = vec![O(a), O(b)];
            fund(&mut g, "w");
            cast(&mut g, x, &mut d);
            assert_eq!(g.stack[0].targets, d.targets);
            let mut v = vec![];
            for reverse in [true, false] {
                let mut h = g.clone();
                let mut dm = Decide {
                    reverse,
                    ..Default::default()
                };
                pop(&mut h, &mut dm);
                assert_eq!(h.players[0].library.len(), 2);
                v.push(h.current_name(h.players[0].library[0]).unwrap());
            }
            assert_ne!(v[0], v[1]);
        }
        52923 | 52925 => {
            let t = vanilla(&mut g);
            change(&mut g, t, Modification::AddSubtypes(vec![Subtype::Rogue]));
            let a = place(&mut g, &c.def, A);
            attach(&mut g, a, t);
            let k = g.object(a).unwrap().stable_id;
            g.move_object_by_effect(t, G).unwrap();
            let mut q = drain(&mut g);
            ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut q).unwrap();
            assert_eq!(
                q.entries.len(),
                1,
                "expected one death trigger before stacking"
            );
            runq(&mut g, q, &mut d);
            assert!(g.stack[0].targets.is_empty());
            let bad = place(
                &mut g,
                &body(Subtype::Goblin, 1, 1)
                    .protection_from(ironsmith::ColorSet::GREEN)
                    .build(),
                A,
            );
            let y = place(&mut g, &body(Subtype::Rogue, 1, 1).shroud().build(), A);
            d.prefer = vec![bad, y];
            pop(&mut g, &mut d);
            let z = g.find_object_by_stable_id(k).unwrap();
            assert_eq!(
                g.object(z).unwrap().attached_to,
                Some(AttachmentTarget::Object(y))
            );
        }
        52927 => {
            let t = spell(&mut g, &named("Blaze", "blaze"), B, vec![Pl(A)], 3);
            let y = put(&mut g, &plain(T::Creature, 4), H);
            let z = put(&mut g, &plain(T::Creature, 5), H);
            d.prefer = vec![z, y];
            spell(&mut g, &c.def, A, vec![O(t)], 0);
            pop(&mut g, &mut d);
            assert!(g.players[0].hand.contains(&z));
            assert!(!g.players[0].hand.contains(&y));
            assert_eq!(g.stack.len(), 1);
        }
        52931 => {
            let faces = subject(
                &json!({"route":"valki-god-of-lies-tibalt-cosmic-impostor","faces":["Valki, God of Lies","Tibalt, Cosmic Impostor"]}),
            );
            for f in &faces {
                g.register_linked_face_definition(f);
            }
            put(&mut g, &faces[0], H);
            for n in [2, 7] {
                let mut h = g.clone();
                let t = spell(&mut h, &plain(T::Sorcery, n), B, vec![], 0);
                spell(&mut h, &c.def, A, vec![O(t)], 0);
                pop(
                    &mut h,
                    &mut Decide {
                        last: n == 7,
                        ..Default::default()
                    },
                );
                assert_eq!(h.stack.len(), 1);
                assert_eq!(
                    h.current_name(h.stack[0].object_id).unwrap(),
                    if n == 7 {
                        "Tibalt, Cosmic Impostor"
                    } else {
                        "Valki, God of Lies"
                    }
                );
            }
        }
        52950 => {
            let s = place(&mut g, &c.def, A);
            let x = put(&mut g, &named("Karakas", "karakas"), H);
            super::myriad::act(&mut g, A, LegalAction::PlayLand { land_id: x }, &mut d).unwrap();
            assert_eq!(after(&mut g, s), 0);
            assert!(g.stack.is_empty());
            let t = put(
                &mut g,
                &named("Isamaru, Hound of Konda", "isamaru-hound-of-konda"),
                H,
            );
            fund(&mut g, "w");
            cast(&mut g, t, &mut d);
            after(&mut g, s);
            assert_eq!(g.stack.len(), 2);
        }
        52953 => {
            g = table(3);
            let x = put(&mut g, &c.def, G);
            let t = filler(&mut g, C, T::Land, H);
            upkeep(&mut g, x);
            assert!(g.stack[0].targets.is_empty());
            filler(&mut g, B, T::Land, H);
            g.move_object_by_effect(t, G).unwrap();
            yes(&mut g);
            assert_eq!(g.players[0].hand.len(), 1);
        }
        52954 => {
            let x = place(&mut g, &c.def, A);
            d.specific = Some(x);
            let y = enter(&mut g, &named("Clone", "clone"), &mut d);
            assert_eq!(g.current_name(y).unwrap(), c.name);
            let z = put(&mut g, &c.def, G);
            g.move_object_by_effect(y, G).unwrap();
            assert_eq!(after(&mut g, y), 1);
            yes(&mut g);
            let t = *g.battlefield.last().unwrap();
            assert_ne!(t, x);
            upkeep(&mut g, t);
            assert_eq!(g.stack[0].targets, vec![O(z)]);
            yes(&mut g);
            let r = *g.battlefield.last().unwrap();
            assert_eq!(g.current_name(r).unwrap(), c.name);
            assert!(g.object_has_ability(r, &S::haste()));
        }
        52961 | 52962 => {
            let y = place(
                &mut g,
                &CardDefinitionBuilder::new(CardId::new(), "Relic")
                    .card_types(vec![T::Artifact])
                    .indestructible()
                    .build(),
                B,
            );
            let x = put(&mut g, &c.def, H);
            fund(&mut g, "4r");
            d.number = 1;
            d.targets = vec![O(y)];
            cast(&mut g, x, &mut d);
            assert_eq!(g.stack[0].targets, d.targets);
            yes(&mut g);
            assert!(g.battlefield.contains(&y));
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&i| g.current_has_subtype(i, Subtype::Gremlin))
                    .count(),
                1
            );
            if c.id == 52961 {
                let t = put(&mut g, &c.def, Z);
                g.object_mut(t).unwrap().x_value = Some(2);
                let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                    &g,
                    c.def.spell_effect.as_ref().unwrap(),
                    A,
                    Some(t),
                    None,
                );
                assert!(
                    ironsmith::game_loop::build_target_assignments(&req, &[O(y), O(y)], 0).is_err()
                );
            }
        }
        52973 | 52975 => {
            let x = named_a(&mut g, "Akoum Firebird", "akoum-firebird");
            let y = vanilla(&mut g);
            go(&mut g, &[x, y]);
            close(&mut g);
            spell(&mut g, &c.def, if c.id == 52975 { B } else { A }, vec![], 0);
            yes(&mut g);
            assert!(!g.is_tapped(x) && !g.is_tapped(y));
            assert_eq!(g.turn.active_player, A);
            assert_eq!(g.turn_store.additional_phases.len(), 2);
            g.mark_combat_phase_started();
            ready(&mut g);
            assert!(!super::myriad::attacks(&g, &[(y, B)]));
            assert!(super::myriad::attacks(&g, &[(x, B)]));
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "ratchet" => ratchet(c),
        "read" => read(c),
        "reap" => reap(c),
        "reckless" => reckless(c),
        "red" => red(c),
        "reflect" => reflect(c),
        "rein" => rein(c),
        _ => unreachable!(),
    }
}
