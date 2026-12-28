//! Raise Dead through Ratadrabik of Urborg.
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
    zero: bool,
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
        c.min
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
        if !self.targets.is_empty() {
            return self.targets.clone();
        }
        let r = &c.requirements[0];
        self.limits.push(r.max_targets);
        for &i in &self.prefer {
            if r.legal_targets.contains(&O(i))
                && r.aggregate_constraint
                    .as_ref()
                    .is_none_or(|a| a.allows(&[O(i)]))
            {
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
use ironsmith_core::CoinFace::{Heads, Tails};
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
fn raise(c: &Case) {
    let mut g = game();
    let mut d = Decide::default();
    match c.id {
        51667 | 51668 => {
            let t = put(&mut g, &plain(T::Creature, 1), G);
            let k = g.object(t).unwrap().stable_id;
            let z = put(&mut g, &plain(T::Creature, 2), G);
            d.prefer.push(t);
            let x = put(&mut g, &c.def, H);
            fund(&mut g, "b");
            cast(&mut g, x, &mut d);
            assert_eq!(g.stack[0].targets, vec![O(t)]);
            assert!(g.object(t).unwrap().zone.is_public());
            assert_eq!(g.object(t).unwrap().stable_id, k);
            if c.id == 51667 {
                g.move_object_by_effect(t, X).unwrap();
            }
            pop(&mut g, &mut d);
            assert!(g.players[0].graveyard.contains(&z));
            if c.id == 51667 {
                assert!(g.players[0].hand.is_empty());
            } else {
                assert_eq!(g.find_object_by_stable_id(k), Some(g.players[0].hand[0]));
                // The card was announced by object ID in a public zone, not chosen secretly.
                assert_eq!(g.object(g.players[0].hand[0]).unwrap().stable_id, k);
            }
        }
        51685 => {
            let s = place(&mut g, &c.def, A);
            let x = vanilla(&mut g);
            named_a(&mut g, "Savannah Lions", "savannah-lions");
            upkeep(&mut g, s);
            for blue in [true, false] {
                let mut h = g.clone();
                if blue {
                    named_a(&mut h, "Prodigal Sorcerer", "prodigal-sorcerer");
                }
                yes(&mut h);
                assert_eq!(h.damage_on(x), if blue { 3 } else { 1 });
            }
        }
        51686 => {
            let s = place(&mut g, &c.def, A);
            fund(&mut g, "6");
            for _ in 0..3 {
                activate(&mut g, s, &mut d);
                yes(&mut g);
                assert!(g.battlefield.contains(&s));
            }
            spell(
                &mut g,
                &named("Lightning Bolt", "lightning-bolt"),
                A,
                vec![Pl(B)],
                0,
            );
            yes(&mut g);
            assert_eq!(g.players[1].life, 20);
            let q = step(&mut g, Step::End);
            runq(&mut g, q, &mut d);
            yes(&mut g);
            assert_eq!(g.players[0].hand.len(), 1);
        }
        51714 | 51715 => {
            let s = place(&mut g, &c.def, A);
            let y = fighter(&mut g, A, Subtype::Demon);
            for _ in 0..3 {
                filler(&mut g, A, T::Land, F);
            }
            let q = go(&mut g, &[s]);
            assert_eq!(stack(&mut g, q, s), 1);
            d.prefer = vec![s, y];
            pop(&mut g, &mut d);
            assert!(g.battlefield.contains(&s) && g.battlefield.contains(&y));
            assert_eq!(g.players[0].graveyard.len(), 2);
        }
        51727 | 51728 => {
            let w = named_a(&mut g, "Blood Artist", "blood-artist");
            let y = if c.id == 51727 {
                vanilla(&mut g)
            } else {
                place(
                    &mut g,
                    &body(Subtype::Human, 2, 2).indestructible().build(),
                    A,
                )
            };
            let s = enter(&mut g, &c.def, &mut d);
            assert_eq!(after(&mut g, s), 1);
            g.force_next_coin_flip(Tails);
            g.force_next_coin_flip(Tails);
            yes(&mut g);
            assert!(!g.battlefield.contains(&w));
            assert_eq!(g.battlefield.contains(&y), c.id == 51728);
            if c.id == 51727 {
                assert_eq!(after(&mut g, w), 2);
            }
        }
        51734 => {
            let t = named_a(&mut g, "Forest", "forest");
            let s = put(&mut g, &c.def, H);
            fund(&mut g, "2");
            activate(&mut g, s, &mut d);
            yes(&mut g);
            let x = g.exile[0];
            g.move_object_by_effect(x, G).unwrap();
            mana(&mut g, t, true);
            assert_eq!(g.players[0].mana_pool.red, 1);
        }
        51754 | 51756 => {
            g = table(3);
            let s = place(&mut g, &c.def, A);
            let t = g.create_object_from_definition(&named("Raging Goblin", "raging-goblin"), B, G);
            let k = g.object(t).unwrap().stable_id;
            let q = go(&mut g, &[s]);
            assert_eq!(stack(&mut g, q, s), 1);
            yes(&mut g);
            let id = g.find_object_by_stable_id(k).unwrap();
            assert_eq!(g.current_controller(id), Some(A));
            assert!(g.battlefield.contains(&id));
            assert!(
                g.combat
                    .as_ref()
                    .unwrap()
                    .attackers
                    .iter()
                    .all(|a| a.creature != id)
            );
            if c.id == 51754 {
                g.mark_player_lost(A).unwrap();
                assert!(g.exile.contains(&g.find_object_by_stable_id(k).unwrap()));
            }
        }
        51765 => {
            let s = place(&mut g, &c.def, A);
            let t = vanilla(&mut g);
            named_a(&mut g, "Rest in Peace", "rest-in-peace");
            let k = g.object(t).unwrap().stable_id;
            g.push_to_stack(StackEntry::ability(
                s,
                A,
                vec![ironsmith::Effect::destroy(
                    ironsmith::ChooseSpec::SpecificObject(t),
                )],
            ));
            yes(&mut g);
            let y = g.find_object_by_stable_id(k).unwrap();
            assert!(g.exile.contains(&y));
            assert_eq!(after(&mut g, s), 0);
            let x = filler(&mut g, A, T::Land, G);
            g.move_object_by_effect(x, X).unwrap();
            assert_eq!(after(&mut g, s), 1);
        }
        _ => unreachable!(),
    }
}
fn ral(c: &Case) {
    let mut g = game();
    let mut d = Decide::default();
    for f in &c.faces {
        g.register_linked_face_definition(f);
    }
    let s = place(&mut g, &c.def, A);
    match c.id {
        51767 => {
            let a = vanilla(&mut g);
            let b = vanilla(&mut g);
            g.tap(a);
            d.targets = vec![O(a), O(b)];
            activate(&mut g, s, &mut d);
            assert_eq!(g.stack[0].targets, d.targets);
            yes(&mut g);
            assert!(g.is_tapped(a) && !g.is_tapped(b));
        }
        51771 => {
            prog(&mut g, s, true, 2, vec![]);
            yes(&mut g);
            let y = *g.battlefield.last().unwrap();
            assert_eq!(g.current_name(y).unwrap(), "Spellgorger Weird");
            assert_eq!(g.current_power(y), Some(2));
            let t = put(&mut g, &plain(T::Instant, 0), H);
            cast(&mut g, t, &mut d);
            after(&mut g, y);
            yes(&mut g);
            assert_eq!(g.counter_count(y, P), 1);
        }
        51776 | 51777 => {
            let n = g.current_power(s).unwrap();
            let mut h = g.clone();
            let q = go(&mut h, &[s]);
            assert_eq!(stack(&mut h, q, s), 0);
            let r = named_a(&mut g, "Ral Zarek", "ral-zarek");
            let q = go(&mut g, &[s]);
            assert_eq!(stack(&mut g, q, s), 1);
            for _ in 0..3 {
                filler(&mut g, A, T::Land, H);
            }
            for gone in [false, true] {
                let mut h = g.clone();
                if gone {
                    h.move_object_by_effect(r, G).unwrap();
                }
                yes(&mut h);
                if !gone {
                    h.move_object_by_effect(r, G).unwrap();
                }
                filler(&mut h, A, T::Land, H);
                assert_eq!(h.current_power(s), Some(if gone { n } else { n + 3 }));
            }
        }
        51785 => {
            prog(&mut g, s, false, 2, vec![]);
            yes(&mut g);
            let y = vanilla(&mut g);
            cards(&mut g, 3);
            d.prefer.push(y);
            let x = put(&mut g, &plain(T::Instant, 0), H);
            cast(&mut g, x, &mut d);
            assert_eq!(g.stack[1].targets, vec![O(y)]);
            g.move_object_by_effect(y, X).unwrap();
            yes(&mut g);
            assert!(g.players[0].hand.is_empty());
        }
        51792 | 51800 | 51804 => {
            let k = g.object(s).unwrap().stable_id;
            for _ in 0..2 {
                let x = put(&mut g, &plain(T::Instant, 1), H);
                cast(&mut g, x, &mut d);
                after(&mut g, s);
            }
            assert_eq!(g.stack.len(), 4);
            g.force_next_coin_flip(Heads);
            yes(&mut g);
            let id = g.find_object_by_stable_id(k).unwrap();
            assert_ne!(id, s);
            assert_eq!(g.current_name(id).unwrap(), "Ral, Leyline Prodigy");
            assert_eq!(g.counter_count(id, CounterType::Loyalty), 4);
            yes(&mut g);
            g.force_next_coin_flip(Heads);
            yes(&mut g);
            assert_eq!(g.find_object_by_stable_id(k), Some(id));
            assert_eq!(g.counter_count(id, CounterType::Loyalty), 4);
        }
        51809 => {
            let x = put(&mut g, &named("Twincast", "twincast"), H);
            fund(&mut g, "uu");
            assert!(offers(&g, x).is_empty());
            let y = spell(&mut g, &plain(T::Instant, 1), B, vec![], 0);
            d.targets = vec![O(y)];
            d.prefer.push(y);
            d.targets.clear();
            cast(&mut g, x, &mut d);
            assert_eq!(g.stack[1].targets, vec![O(y)]);
            assert_eq!(g.stack[2].object_id, s);
        }
        _ => unreachable!(),
    }
}
fn lands(g: &GameState, t: ObjectId) -> bool {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .contains(&LegalAction::PlayLand { land_id: t })
}
fn rally(c: &Case) {
    let mut g = game();
    let mut d = Decide::default();
    match c.id {
        51813 => {
            let y = vanilla(&mut g);
            let x = put(&mut g, &c.def, H);
            d.targets = vec![O(y)];
            fund(&mut g, "2w");
            cast(&mut g, x, &mut d);
            yes(&mut g);
            assert_eq!(g.current_power(y), Some(5));
            assert_eq!(g.current_toughness(y), Some(3));
            assert!(g.object_has_ability(y, &S::first_strike()));
            assert!(!g.object_has_ability(y, &S::lifelink()));
        }
        51822 | 51845 => {
            let y = vanilla(&mut g);
            spell(&mut g, &c.def, A, vec![], 0);
            yes(&mut g);
            go(&mut g, &[y]);
            assert_eq!(g.current_power(y), Some(if c.id == 51822 { 3 } else { 4 }));
            assert!(!g.object_has_ability(y, &S::first_strike()));
            if c.id == 51822 {
                close(&mut g);
                spell(&mut g, &c.def, A, vec![], 0);
                yes(&mut g);
                assert_eq!(g.current_power(y), Some(3));
            }
        }
        51856 => {
            let s = place(&mut g, &c.def, A);
            filler(&mut g, B, T::Land, L);
            let q = hit(&g, s, B);
            assert_eq!(stack(&mut g, q, s), 1);
            yes(&mut g);
            assert!(!lands(&g, g.exile[0]));
        }
        51863 => {
            let s = place(&mut g, &c.def, A);
            g.add_counters(s, P, 4).unwrap();
            let t = put(&mut g, &named("Opt", "opt"), H);
            assert!(offers(&g, t).is_empty());
            fund(&mut g, "u");
            cast(&mut g, t, &mut d);
            after(&mut g, s);
            assert_eq!(g.counter_count(s, P), 4);
            yes(&mut g);
            assert_eq!(g.counter_count(s, P), 5);
            mana(&mut g, s, false);
            assert_eq!(g.players[0].mana_pool.total(), 10);
        }
        51877 | 51878 => {
            if c.id == 51877 {
                named_a(&mut g, "Doubling Season", "doubling-season");
                filler(&mut g, A, T::Artifact, F);
            } else {
                named_a(&mut g, "Darksteel Ingot", "darksteel-ingot");
                named_a(&mut g, "Rest in Peace", "rest-in-peace");
                filler(&mut g, A, T::Artifact, F);
            }
            spell(&mut g, &c.def, A, vec![], 0);
            yes(&mut g);
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&id| g.current_has_subtype(id, Subtype::Centaur))
                    .count(),
                2
            );
        }
        51895 => {
            let s = place(&mut g, &c.def, A);
            for p in [A, B] {
                spell(&mut g, &plain(T::Creature, 1), p, vec![], 0);
                yes(&mut g);
                assert_eq!(after(&mut g, s), 1);
                yes(&mut g);
                assert_eq!(g.player(p).unwrap().life, 19);
            }
        }
        51898 => {
            let s = place(&mut g, &c.def, A);
            for p in [A, B] {
                let q = hit(&g, s, p);
                assert_eq!(
                    q.entries.iter().filter(|e| e.source == s).count(),
                    usize::from(p == B)
                );
            }
        }
        51904 => {
            let x = put(&mut g, &c.def, H);
            let y = filler(&mut g, A, T::Artifact, F);
            cards(&mut g, 1);
            fund(&mut g, "2r");
            activate(&mut g, x, &mut d);
            assert!(g.stack.iter().all(|e| e.targets.is_empty()));
            let n = g.stack.len();
            assert!(n > 0);
            for _ in 0..n {
                yes(&mut g);
            }
            assert!(g.battlefield.contains(&y));
            assert_eq!(g.players[0].hand.len(), 1);
        }
        51906 => {
            let t = g.create_token_object_from_definition(
                &CardDefinitionBuilder::new(CardId::new(), "Bauble")
                    .card_types(vec![T::Artifact])
                    .build(),
                B,
                F,
            );
            let y = place(&mut g, &plain(T::Artifact, 1), B);
            enter(&mut g, &c.def, &mut d);
            let q = drain(&mut g);
            d.prefer = vec![y, t];
            runq(&mut g, q, &mut d);
            assert_eq!(g.stack[0].targets, vec![O(t)]);
            yes(&mut g);
            assert!(!g.battlefield.contains(&t));
            assert!(g.battlefield.contains(&y));
        }
        _ => unreachable!(),
    }
}
fn ramses(c: &Case) {
    let mut g = table(4);
    let mut d = Decide::default();
    match c.id {
        51909 | 51910 => {
            if c.id == 51910 {
                g.mark_player_lost(B).unwrap();
            }
            let s = place(&mut g, &c.def, A);
            assert_eq!(g.current_power(s), Some(if c.id == 51910 { 13 } else { 3 }));
            if c.id == 51909 {
                g.mark_player_lost(B).unwrap();
            }
            g.players[2].life = 0;
            ironsmith::apply_state_based_actions(&mut g).unwrap();
            assert!(!g.players[2].is_in_game());
            assert_eq!(g.current_power(s), Some(23));
        }
        51915 => {
            let s = place(&mut g, &c.def, A);
            let t = vanilla(&mut g);
            assert!(action(&g, s).is_empty());
            let a = place(&mut g, &named("Pacifism", "pacifism"), B);
            attach(&mut g, a, t);
            activate(&mut g, s, &mut d);
            yes(&mut g);
            assert!(!g.battlefield.contains(&t));
        }
        51916..=51919 => {
            let s = place(&mut g, &c.def, A);
            let t = vanilla(&mut g);
            let a = fighter(&mut g, A, Subtype::Assassin);
            match c.id {
                51916 => {
                    go(&mut g, &[a]);
                }
                51917 => {
                    let w = place(&mut g, &named("Ral Zarek", "ral-zarek"), B);
                    g.add_counters(w, CounterType::Loyalty, 4).unwrap();
                    attack(&mut g, &[(a, At::Planeswalker(w))]);
                }
                51918 => {
                    go(&mut g, &[t]);
                    change(
                        &mut g,
                        t,
                        Modification::AddSubtypes(vec![Subtype::Assassin]),
                    );
                }
                _ => {
                    go(&mut g, &[t]);
                    let y = fighter(&mut g, A, Subtype::Assassin);
                    g.combat
                        .as_mut()
                        .unwrap()
                        .attackers
                        .push(ironsmith::AttackerInfo {
                            creature: y,
                            target: At::Player(B),
                        });
                }
            }
            g.players[1].life = 0;
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::check_and_apply_sbas(&mut g, &mut q).unwrap();
            assert!(!g.players[1].is_in_game());
            assert_eq!(
                q.entries.iter().filter(|e| e.source == s).count(),
                usize::from(c.id == 51916)
            );
        }
        51922 => {
            let s = place(&mut g, &c.def, A);
            let n = g.current_power(s).unwrap();
            let desert = named("Desert", "desert");
            put(&mut g, &desert, F);
            assert_eq!(g.current_power(s), Some(n + 1));
            put(&mut g, &desert, G);
            assert_eq!(g.current_power(s), Some(n + 2));
        }
        51927 => {
            for _ in 0..3 {
                put(&mut g, &body(Subtype::Dragon, 1, 1).build(), G);
            }
            let x = put(&mut g, &c.def, H);
            fund(&mut g, "3rr");
            cast(&mut g, x, &mut d);
            yes(&mut g);
            let s = g.battlefield[0];
            assert_eq!(after(&mut g, s), 1);
            g.tap(s);
            g.add_counters(s, P, 4).unwrap();
            change(&mut g, s, Modification::AddSubtypes(vec![Subtype::Goblin]));
            yes(&mut g);
            let t = g.battlefield[1];
            assert!(!g.is_tapped(t));
            assert_eq!(g.current_power(t), Some(4));
            assert!(!g.current_has_subtype(t, Subtype::Goblin));
            assert!(!g.current_has_supertype(t, ironsmith::Supertype::Legendary));
        }
        51932..=51934 => {
            let s = place(&mut g, &c.def, A);
            if c.id == 51932 {
                let x = filler(&mut g, A, T::Land, H);
                g.move_object_by_effect(x, X).unwrap();
            } else if c.id == 51933 {
                for _ in 0..3 {
                    filler(&mut g, B, T::Artifact, F);
                }
                spell(&mut g, &named("Farewell", "farewell"), A, vec![], 0);
                g.stack.last_mut().unwrap().chosen_modes = Some(vec![0]);
                yes(&mut g);
                assert_eq!(g.exile.len(), 3);
            } else {
                let t = g.create_token_object_from_definition(&plain(T::Creature, 1), B, F);
                spell(
                    &mut g,
                    &named("Swords to Plowshares", "swords-to-plowshares"),
                    A,
                    vec![O(t)],
                    0,
                );
                yes(&mut g);
            }
            assert_eq!(after(&mut g, s), 1);
            yes(&mut g);
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&x| g.current_has_subtype(x, Subtype::Spirit) && x != s)
                    .count(),
                1
            );
        }
        _ => unreachable!(),
    }
}
fn shield(g: &mut GameState, x: ObjectId, bonus: bool) {
    spell(
        g,
        &named("Mending Hands", "mending-hands"),
        B,
        vec![Pl(B)],
        0,
    );
    yes(g);
    let mut life = vec![];
    for last in [false, true] {
        let mut h = g.clone();
        let mut d = Decide {
            last,
            ..Default::default()
        };
        pop(&mut h, &mut d);
        assert!(d.choices.contains(&B));
        life.push(h.players[1].life);
    }
    life.sort();
    assert_eq!(life, if bonus { vec![19, 20] } else { vec![18, 20] });
    assert_eq!(g.stack.last().unwrap().object_id, x);
}
fn rank(c: &Case) {
    let mut g = game();
    let mut d = Decide::default();
    match c.id {
        51953 | 51954 | 51957 | 51960 => {
            let s = place(&mut g, &c.def, A);
            assert!(g.set_class_level(s, if c.id == 51957 { 2 } else { 3 }));
            g.refresh_continuous_state().unwrap();
            if c.id == 51957 {
                let a = vanilla(&mut g);
                let b = vanilla(&mut g);
                let q = go(&mut g, &[a, b]);
                assert_eq!(stack(&mut g, q, s), 1);
                yes(&mut g);
                assert_eq!(g.counter_count(a, P) + g.counter_count(b, P), 1);
            } else {
                cards(&mut g, 1);
                assert!(g.current_has_static_ability_id(
                    s,
                    ironsmith::static_abilities::StaticAbilityId::LookAtTopCardOfLibrary
                ));
                if c.id == 51953 {
                    g.turn.priority_player = Some(B);
                    assert!(g.static_library_top_visible_during_announcements(A));
                    assert!(g.stack.is_empty());
                } else if c.id == 51954 {
                    struct Window(bool);
                    impl DecisionMaker for Window {
                        fn decide_targets(
                            &mut self,
                            g: &GameState,
                            c: &TargetsContext,
                        ) -> Vec<Target> {
                            assert!(g.has_library_top_announcement());
                            assert!(!g.static_library_top_visible_during_announcements(A));
                            self.0 = true;
                            First.decide_targets(g, c)
                        }
                    }
                    vanilla(&mut g);
                    let t = put(&mut g, &named("Gemrazer", "gemrazer"), L);
                    fund(&mut g, "1gg");
                    let a = offers(&g, t).pop().unwrap();
                    let mut w = Window(false);
                    super::myriad::act(&mut g, A, a, &mut w).unwrap();
                    assert!(w.0);
                    assert!(g.static_library_top_visible_during_announcements(A));
                } else {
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
        }
        51994 => {
            for _ in 0..3 {
                filler(&mut g, A, T::Land, H);
            }
            let s = enter(&mut g, &c.def, &mut d);
            assert_eq!(after(&mut g, s), 1);
            yes(&mut g);
            assert_eq!(g.players[0].hand.len(), 2);
            assert_eq!(g.battlefield.len(), 2);
        }
        51996 | 51997 | 51998 | 51999 | 52004 => {
            let s = place(&mut g, &c.def, A);
            let a = vanilla(&mut g);
            let b = fighter(&mut g, B, Subtype::Elf);
            let order = matches!(c.id, 51998 | 52004);
            if order {
                fighter(&mut g, B, Subtype::Elf);
            }
            let q = hit(&g, s, B);
            assert_eq!(q.entries.len(), 1);
            let picks = match c.id {
                51999 => vec![vec![], vec![0], vec![0, 1, 2]],
                51998 => vec![vec![1]],
                _ => vec![vec![2]],
            };
            for ms in picks {
                let mut h = g.clone();
                let mut dm = Decide {
                    modes: ms.clone(),
                    zero: ms.is_empty(),
                    prefer: vec![a, b],
                    ..Default::default()
                };
                let qr = hit(&h, s, B);
                runq(&mut h, qr, &mut dm);
                if ms.is_empty() && h.stack.is_empty() {
                    assert_eq!(h.battlefield.len(), 3);
                    assert!(
                        h.battlefield.contains(&a)
                            && h.battlefield.contains(&b)
                            && h.battlefield.contains(&s)
                    );
                    continue;
                }
                assert_eq!(
                    h.stack[0].chosen_modes.as_deref().unwrap_or(&[]),
                    ms.as_slice()
                );
                pop(&mut h, &mut dm);
                if c.id == 51998 || c.id == 52004 {
                    assert_eq!(
                        dm.record.iter().map(|r| (r.0, r.2)).collect::<Vec<_>>(),
                        vec![(A, 4), (B, 4)]
                    );
                    assert!(!h.battlefield.contains(&a) && !h.battlefield.contains(&b));
                } else if c.id == 51999 {
                    assert_eq!(
                        h.battlefield.len(),
                        if ms.is_empty() {
                            3
                        } else if ms.len() == 1 {
                            5
                        } else {
                            3
                        }
                    );
                } else {
                    let x = spell(
                        &mut h,
                        &named("Lightning Bolt", "lightning-bolt"),
                        A,
                        vec![Pl(B)],
                        0,
                    );
                    if c.id == 51996 {
                        shield(&mut h, x, true);
                    } else {
                        yes(&mut h);
                        assert_eq!(h.players[1].life, 15);
                        assert!(
                            h.turn_store
                                .turn_history
                                .source_dealt_damage_to_player_this_turn(x, None, B)
                        );
                    }
                }
            }
        }
        52002 => {
            let t = put(&mut g, &c.def, H);
            fund(&mut g, "2bb");
            d.modes = vec![0, 1, 2];
            cast(&mut g, t, &mut d);
            assert_eq!(g.stack[0].chosen_modes, Some(d.modes));
            yes(&mut g);
            assert_eq!(g.players[1].life, 16);
        }
        _ => unreachable!(),
    }
}
fn rapid(c: &Case) {
    let mut g = game();
    let mut d = Decide::default();
    match c.id {
        52036 | 52037 => {
            let s = place(&mut g, &c.def, A);
            cards(&mut g, 1);
            enter(&mut g, &plain(T::Creature, 1), &mut d);
            assert_eq!(after(&mut g, s), 1);
            yes(&mut g);
            let t = g.exile[0];
            if c.id == 52036 {
                let z = g.move_object_by_effect(s, G).unwrap();
                let s = g.move_object_by_effect(z, F).unwrap();
                g.remove_summoning_sickness(s);
                let q = go(&mut g, &[s]);
                stack(&mut g, q, s);
                if !g.stack.is_empty() {
                    yes(&mut g);
                }
                close(&mut g);
                assert!(!lands(&g, t));
            } else {
                let q = go(&mut g, &[s]);
                assert_eq!(stack(&mut g, q, s), 1);
                yes(&mut g);
                assert!(!lands(&g, t));
                close(&mut g);
                assert!(lands(&g, t));
                let other = filler(&mut g, A, T::Land, H);
                super::myriad::act(&mut g, A, LegalAction::PlayLand { land_id: other }, &mut d)
                    .unwrap();
                assert!(!lands(&g, t));
            }
        }
        52043 => {
            place(&mut g, &c.def, A);
            let t = named_a(&mut g, "Lightning Crafter", "lightning-crafter");
            g.add_counters(t, P, 1).unwrap();
            ability(&mut g, t, false, vec![Pl(B)]);
            shield(&mut g, t, false);
        }
        52058 => {
            let x = put(&mut g, &c.def, H);
            let a = filler(&mut g, B, T::Land, G);
            let b = filler(&mut g, B, T::Land, G);
            fund(&mut g, "1b");
            d.targets = vec![O(a), O(b)];
            cast(&mut g, x, &mut d);
            assert_eq!(g.stack[0].targets, d.targets);
            g.move_object_by_effect(a, H).unwrap();
            yes(&mut g);
            assert_eq!(g.exile.len(), 1);
        }
        52061 => {
            let t = place(
                &mut g,
                &body(Subtype::Elf, 2, 2).indestructible().build(),
                B,
            );
            spell(&mut g, &c.def, A, vec![O(t)], 0);
            yes(&mut g);
            assert!(g.battlefield.contains(&t));
            let y = g.battlefield[1];
            assert_eq!(g.current_controller(y), Some(B));
            assert!(
                g.current_has_subtype(y, Subtype::Frog)
                    && g.current_has_subtype(y, Subtype::Lizard)
            );
        }
        52097 => {
            let t = vanilla(&mut g);
            g.add_counters(t, CounterType::Dream, 10).unwrap();
            let ab = c
                .def
                .abilities
                .iter()
                .rev()
                .find_map(|a| match &a.kind {
                    AbilityKind::Static(s) => Some(s.clone()),
                    _ => None,
                })
                .unwrap();
            change(&mut g, t, Modification::AddAbility(ab));
            ironsmith::apply_state_based_actions(&mut g).unwrap();
            assert_eq!(g.counter_count(t, CounterType::Dream), 7);
        }
        52098 => {
            let s = place(&mut g, &c.def, A);
            for tapped in [false, true] {
                let mut h = g.clone();
                h.turn.active_player = B;
                if tapped {
                    h.tap(s);
                }
                h.next_turn();
                assert_eq!(h.turn.active_player, A);
                h.untap(s);
                let q = step(&mut h, Step::Upkeep);
                assert_eq!(
                    q.entries.iter().filter(|e| e.source == s).count(),
                    usize::from(!tapped)
                );
            }
        }
        52107 => {
            let s = place(&mut g, &c.def, A);
            let x = named_a(
                &mut g,
                "Thalia, Guardian of Thraben",
                "thalia-guardian-of-thraben",
            );
            g.add_counters(x, P, 3).unwrap();
            change(&mut g, x, Modification::AddSubtypes(vec![Subtype::Goblin]));
            g.move_object_by_effect(x, G).unwrap();
            assert_eq!(after(&mut g, s), 1);
            yes(&mut g);
            let t = g.battlefield[1];
            assert!(g.current_has_subtype(t, Subtype::Zombie));
            assert!(!g.current_has_subtype(t, Subtype::Goblin));
            assert_eq!(g.current_power(t), Some(2));
            assert!(!g.current_has_supertype(t, ironsmith::Supertype::Legendary));
            assert!(g.object_has_ability(t, &S::first_strike()));
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "raise" => raise(c),
        "ral" => ral(c),
        "rally" => rally(c),
        "ramses" => ramses(c),
        "rank" => rank(c),
        "rapid" => rapid(c),
        _ => unreachable!(),
    }
}
