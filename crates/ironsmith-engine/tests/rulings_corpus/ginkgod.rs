//! Geistblast through Giada.
use super::myriad::{act as action, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, AttackerInfo,
    CardType::*,
    ChooseSpec, Color, CombatState, DecisionMaker, Effect, LegalAction, ManaCost, StackEntry,
    StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker,
    decisions::context::{
        BooleanContext, ColorsContext, NumberContext, SelectObjectsContext, SelectOptionsContext,
        TargetsContext,
    },
    game_loop::{
        build_target_assignments, check_and_apply_sbas, execute_combat_damage_step,
        extract_target_requirements_from_program_with_modes, generate_and_queue_step_triggers,
        put_triggers_on_stack_with_dm, queue_combat_damage_triggers, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
fn resolve(g: &mut GameState, e: StackEntry) {
    g.push_to_stack(e);
    resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
}
fn combat(id: ObjectId) -> CombatState {
    let mut t = CombatState::default();
    t.attackers.push(AttackerInfo {
        creature: id,
        target: AttackTarget::Player(B),
    });
    t
}
fn plain() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Test vampire")
        .card_types(vec![CardType::Creature])
        .subtypes(vec![Subtype::Vampire])
        .power_toughness(PowerToughness::fixed(2, 6))
        .build()
}
fn named(n: &str, r: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":r,"faces":[n]})).remove(0)
}
fn put(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(d, p, Zone::Battlefield)
}
fn act(g: &mut GameState, p: PlayerId, effects: Vec<Effect>) {
    let src = g.create_object_from_definition(&plain(), p, Zone::Exile);
    resolve(g, StackEntry::ability(src, p, effects));
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn drain(g: &mut GameState, id: ObjectId) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == id);
    q
}
const BF: Zone = Zone::Battlefield;
const P: CounterType = CounterType::PlusOnePlusOne;
fn unit(g: &mut GameState, p: PlayerId, power: i32, t: i32) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Guard")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(power, t))
        .build();
    put(g, &d, p)
}
fn stock(g: &mut GameState, n: usize) {
    let d = CardDefinitionBuilder::new(CardId::new(), "Page")
        .card_types(vec![Land])
        .build();
    for _ in 0..n {
        g.create_object_from_definition(&d, A, Zone::Library);
    }
}
fn refresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap();
}
fn attach(g: &mut GameState, s: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    refresh(g);
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let id = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(id, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    refresh(g);
}
fn sba(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    check_and_apply_sbas(g, &mut q).unwrap();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn step(g: &mut GameState, upkeep: bool) -> TriggerQueue {
    g.turn.phase = if upkeep {
        Phase::Beginning
    } else {
        Phase::Ending
    };
    g.turn.step = Some(if upkeep { Step::Upkeep } else { Step::End });
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    q
}
#[derive(Default)]
struct Pick {
    illegal: Option<Target>,
    num: Option<u32>,
    to: Option<Target>,
    decline: bool,
    choice: Option<ObjectId>,
    limit: Option<usize>,
    seen: Vec<Vec<ObjectId>>,
    seats: Vec<PlayerId>,
    red: bool,
    mode: Option<usize>,
    look: usize,
    other: Option<Target>,
}
impl DecisionMaker for Pick {
    fn decide_distribute(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::DistributeContext,
    ) -> Vec<(Target, u32)> {
        vec![(self.to.unwrap(), c.total)]
    }
    fn view_cards(
        &mut self,
        _: &GameState,
        _: PlayerId,
        ids: &[ObjectId],
        _: &ironsmith::decisions::context::ViewCardsContext,
    ) {
        self.look = self.look.max(ids.len());
    }

    fn decide_colors(&mut self, _: &GameState, c: &ColorsContext) -> Vec<Color> {
        self.seats.push(c.player);
        vec![if self.red { Color::Red } else { Color::White }; c.count as usize]
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        self.seats.push(c.player);
        if let Some(id) = self.choice {
            if let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.object_id == Some(id))
            {
                return vec![o.index];
            }
        }
        if let Some(i) = self.mode {
            if c.min == 0 {
                return vec![c.options.iter().filter(|o| o.legal).nth(i).unwrap().index];
            }
        }
        SelectFirstDecisionMaker.decide_options(g, c)
    }

    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        if self.decline {
            0
        } else {
            self.num.unwrap_or(3).clamp(c.min, c.max)
        }
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.decline && c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut ids = c
            .candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .collect::<Vec<_>>();
        self.seats.push(c.player);
        self.seen.push(ids.clone());
        if let Some(id) = self.choice {
            ids.sort_by_key(|x| *x != id);
        }
        let n = self
            .limit
            .unwrap_or(if self.decline { c.min } else { 1 })
            .max(c.min)
            .min(c.max.unwrap_or(ids.len()));
        ids.truncate(n);
        ids
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(x) = self.illegal {
            assert!(!c.requirements[0].legal_targets.contains(&x));
        }
        if let Some(t) = self.to {
            assert!(c.requirements[0].legal_targets.contains(&t));
            self.other.map_or_else(|| vec![t], |u| vec![t, u])
        } else {
            SelectFirstDecisionMaker.decide_targets(g, c)
        }
    }
}
fn pop(g: &mut GameState, dm: &mut Pick) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn run_queue(g: &mut GameState, mut q: TriggerQueue, n: usize, to: Option<Target>) {
    assert_eq!(q.entries.len(), n);
    let mut dm = Pick {
        to,
        ..Default::default()
    };
    put_triggers_on_stack_with_dm(g, &mut q, &mut dm).unwrap();
    assert_eq!(g.stack.len(), n);
    for _ in 0..n {
        pop(g, &mut dm);
    }
}
fn damage_step(g: &mut GameState, t: CombatState) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::CombatDamage);
    g.combat = Some(t.clone());
    let ev = execute_combat_damage_step(g, &t, false);
    let mut q = TriggerQueue::new();
    queue_combat_damage_triggers(g, &ev, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn blocked(x: ObjectId, y: ObjectId) -> CombatState {
    let mut t = combat(x);
    t.blockers.insert(x, vec![y]);
    t.blocked_attackers.insert(x);
    t
}
fn stack(g: &mut GameState, mut q: TriggerQueue, n: usize, to: Option<Target>) {
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut Pick {
            to,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(g.stack.len(), n);
}
fn count(g: &GameState, p: PlayerId) -> usize {
    g.battlefield
        .iter()
        .filter(|&&i| g.current_controller(i) == Some(p))
        .count()
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn grant(g: &mut GameState, id: ObjectId, a: StaticAbility) {
    change(g, id, Modification::AddAbility(a));
}
fn from(mut q: TriggerQueue, id: ObjectId) -> TriggerQueue {
    q.entries.retain(|x| x.source == id);
    q
}
fn cast(g: &mut GameState, d: &CardDefinition, p: PlayerId, x: u32, ts: Vec<Target>) {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    g.object_mut(id).unwrap().x_value = Some(x);
    resolve(g, StackEntry::new(id, p).with_x(x).with_targets(ts));
}
fn spell(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>) -> StackEntry {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    let mut e = StackEntry::new(id, p).with_targets(ts);
    let req = extract_target_requirements_from_program_with_modes(
        g,
        d.spell_effect.as_ref().unwrap(),
        p,
        Some(id),
        None,
    );
    if req.len() > 1 {
        e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
    }
    e
}
fn gone(g: &mut GameState, id: ObjectId) {
    g.move_object_by_effect(id, Zone::Exile).unwrap();
}
fn card(t: CardType) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Object")
        .card_types(vec![t])
        .mana_cost(ManaCost::from_generic(3))
        .build()
}
fn activated(g: &GameState, x: ObjectId) -> LegalAction {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
        .expect("activation available")
}
fn activate(g: &mut GameState, id: ObjectId, dm: &mut Pick) {
    let a = activated(g, id);
    action(g, A, a, dm).unwrap();
}
fn play(g: &mut GameState, d: &CardDefinition, dm: &mut Pick) -> ObjectId {
    let x = g.create_object_from_definition(d, A, Zone::Hand);
    let key = g.object(x).unwrap().stable_id;
    let a = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
        .unwrap();
    action(g, A, a, dm).unwrap();
    g.find_object_by_stable_id(key).unwrap()
}
fn enter(g: &mut GameState, d: &CardDefinition) -> ObjectId {
    let id = g.create_object_from_definition(d, A, Zone::Hand);
    g.move_object_by_effect(id, BF).unwrap()
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
const C: PlayerId = PlayerId(2);
fn table(team: bool) -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
    if team {
        g.enable_two_headed_giant(vec![vec![A, B], vec![C, PlayerId(3)]])
            .unwrap();
    }
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn attack(g: &mut GameState, ds: &[(ObjectId, PlayerId)]) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    let mut cs = CombatState::default();
    let mut q = TriggerQueue::new();
    let declarations = ds
        .iter()
        .map(|&(creature, p)| {
            g.remove_summoning_sickness(creature);
            AttackerDeclaration {
                creature,
                target: AttackTarget::Player(p),
            }
        })
        .collect::<Vec<_>>();
    refresh(g);
    ironsmith::apply_attacker_declarations(g, &mut cs, &mut q, &declarations).unwrap();
    g.combat = Some(cs);
    q
}
use ironsmith::static_abilities::StaticAbilityId as K;
fn castable(g: &GameState, x: ObjectId) -> bool {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
}

use Target::{Object as O, Player as T};
const GY: Zone = Zone::Graveyard;
const L: CounterType = CounterType::Loyalty;
fn declare(g: &mut GameState, attacks: &[(ObjectId, AttackTarget)]) -> (bool, TriggerQueue) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    let mut cs = CombatState::default();
    let mut q = TriggerQueue::new();
    let ds = attacks
        .iter()
        .map(|(creature, target)| AttackerDeclaration {
            creature: *creature,
            target: target.clone(),
        })
        .collect::<Vec<_>>();
    refresh(g);
    let ok = ironsmith::apply_attacker_declarations(g, &mut cs, &mut q, &ds).is_ok()
        && cs.attackers.len() == ds.len();
    g.combat = Some(cs);
    (ok, q)
}

struct Order(usize, Vec<PlayerId>);
impl DecisionMaker for Order {
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if c.options.len() == 2 {
            self.1.push(c.player);
            vec![c.options[self.0].index]
        } else {
            SelectFirstDecisionMaker.decide_options(g, c)
        }
    }
}

fn loyalty(g: &mut GameState, x: ObjectId, n: u32) {
    let prev = g.counter_count(x, L);
    if n > prev {
        g.add_counters(x, L, n - prev).unwrap();
    } else if prev > n {
        g.remove_counters(x, L, prev - n, None, None).unwrap();
    }
}
const H: Zone = Zone::Hand;
const LIB: Zone = Zone::Library;
fn modal(g: &mut GameState, c: &Case, ts: Vec<Target>) -> StackEntry {
    let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
    let mut e = StackEntry::new(s, A)
        .with_chosen_modes(Some(vec![1]))
        .with_targets(ts);
    let req = extract_target_requirements_from_program_with_modes(
        g,
        c.def.spell_effect.as_ref().unwrap(),
        A,
        Some(s),
        e.chosen_modes.as_deref(),
    );
    for t in &e.targets {
        assert!(req.iter().any(|r| r.legal_targets.contains(t)));
    }
    e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
    e
}
fn hurt(g: &mut GameState, s: ObjectId, v: ObjectId, n: i32) {
    let p = g.current_controller(s).unwrap();
    resolve(
        g,
        StackEntry::ability(
            s,
            p,
            vec![Effect::deal_damage(n, ChooseSpec::SpecificObject(v))],
        ),
    );
}
fn stats(g: &GameState, x: ObjectId) -> (i32, i32) {
    (g.current_power(x).unwrap(), g.current_toughness(x).unwrap())
}
fn commander(g: &mut GameState) -> ObjectId {
    let x = g.create_object_from_definition(
        &named("Isamaru, Hound of Konda", "isamaru-hound-of-konda"),
        A,
        Zone::Command,
    );
    g.set_as_commander(x, A);
    x
}
fn token(g: &GameState) -> ObjectId {
    *g.battlefield
        .iter()
        .rev()
        .find(|&&v| g.object(v).unwrap().kind == ironsmith::ObjectKind::Token)
        .unwrap()
}
pub(super) fn run(c: &Case) {
    let mut g = game();
    let d = &c.def;
    let mut dm = Pick::default();
    match c.id {
        26116 => {
            put(&mut g, &named("Swamp", "swamp"), A);
            let x = put(&mut g, &plain(), B);
            let s = g.create_object_from_definition(d, A, GY);
            let id = g.create_object_from_definition(&named("Snuff Out", "snuff-out"), A, H);
            let a=ironsmith::compute_legal_actions(&g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method:ironsmith::CastingMethod::Alternative(_),..} if *spell_id==id)).unwrap();
            dm.to = Some(O(x));
            action(&mut g, A, a, &mut dm).unwrap();
            assert_eq!(life(&g, A), 16);
            dm.to = Some(O(g.stack[0].object_id));
            fund(&mut g, "2u");
            activate(&mut g, s, &mut dm);
            dm.decline = true;
            dm.to = None;
            pop(&mut g, &mut dm);
            assert_eq!(g.stack.len(), 2);
            assert_eq!(
                g.stack[0].casting_method.origin_method(),
                g.stack[1].casting_method.origin_method()
            );
            assert_eq!(life(&g, A), 16);
        }
        26132 => {
            for lose in [false, true] {
                let mut g = game();
                stock(&mut g, 2);
                let x = put(&mut g, &plain(), A);
                let e = spell(&mut g, d, A, vec![O(x)]);
                g.push_to_stack(e);
                if lose {
                    change(&mut g, x, Modification::ChangeController(B));
                }
                pop(&mut g, &mut dm);
                assert_eq!(hand(&g, A), if lose { 1 } else { 2 });
                assert_eq!(hand(&g, B), 0);
            }
        }
        26136 => {
            for move_it in [false, true] {
                let mut g = game();
                let x = put(&mut g, &plain(), B);
                let k = g.object(x).unwrap().stable_id;
                let s = enter(&mut g, d);
                let q = drain(&mut g, s);
                run_queue(&mut g, q, 1, Some(O(x)));
                let e = g.find_object_by_stable_id(k).unwrap();
                assert!(g.exile.contains(&e));
                if move_it {
                    g.move_object_by_effect(e, GY).unwrap();
                }
                cast(&mut g, &named("Murder", "murder"), A, 0, vec![O(s)]);
                // The duration-end return needs a player decision channel.
                ironsmith::game_loop::drain_pending_trigger_events_with_dm(
                    &mut g,
                    &mut TriggerQueue::new(),
                    &mut dm,
                ).unwrap();
                let y = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.object(y).unwrap().zone, if move_it { GY } else { BF });
            }
        }
        26138 => {
            let s = put(&mut g, d, A);
            let x = put(&mut g, &named("Serra Angel", "serra-angel"), A);
            let t = put(&mut g, d, A);
            let y = put(&mut g, &named("Frenzied Goblin", "frenzied-goblin"), A);
            attach(&mut g, s, x);
            attach(&mut g, t, y);
            assert!(g.current_has_static_ability_id(x, K::Flying));
            let q = attack(&mut g, &[(x, B), (y, B)]);
            assert_eq!(from(q, y).entries.len(), 1);
            assert!(!g.is_tapped(x));
        }
        26143..=26146 => {
            let s = put(&mut g, d, A);
            let watch = put(&mut g, &named("Raid Bombardment", "raid-bombardment"), A);
            if c.id == 26146 {
                put(&mut g, &named("Glorious Anthem", "glorious-anthem"), A);
            }
            if c.id == 26145 {
                change(&mut g, s, base(1, 1));
            }
            let q = attack(&mut g, &[(s, B)]);
            if c.id == 26145 {
                assert_eq!(q.entries.iter().filter(|t| t.source == watch).count(), 1);
            }
            let base = stats(&g, s);
            run_queue(&mut g, from(q, s), 1, None);
            let x = token(&g);
            assert!(!g.is_tapped(x));
            assert!(
                g.combat
                    .as_ref()
                    .unwrap()
                    .attackers
                    .iter()
                    .any(|a| a.creature == x)
            );
            let bonus = i32::from(c.id == 26146);
            g.add_counters(s, P, 3).unwrap();
            refresh(&mut g);
            assert_eq!(stats(&g, x), (base.0 + bonus, base.1 + bonus));
            assert!(drain(&mut g, watch).entries.is_empty());
        }
        26161 => {
            g.set_starting_player(B);
            g.turn.turn_number = 1;
            g.turn.active_player = B;
            g.turn.priority_player = None;
            // Opening actions are interpreted directly by the pregame
            // driver. BeginOnBattlefield has no stack effects.
            let spec = d
                .abilities
                .iter()
                .find_map(|a| match &a.kind {
                    AbilityKind::Static(s) => s.pregame_action_kind(),
                    _ => None,
                })
                .unwrap();
            let ironsmith::static_abilities::PregameActionKind::BeginOnBattlefield(spec) = spec else {
                panic!("missing opening placement");
            };
            assert!(spec.require_not_starting_player);
            assert_eq!(spec.exile_cards_from_hand, 1);
            for _ in 0..2 {
                let payment = g.create_object_from_definition(&plain(), A, H);
                let s = g.create_object_from_definition(d, A, H);
                let permanent = g.move_object_by_effect(s, Zone::Battlefield).unwrap();
                for (kind, amount) in spec.counters.iter().cloned() {
                    g.add_counters(permanent, kind, amount).unwrap();
                }
                assert_eq!(g.counter_count(permanent, CounterType::Luck), 1);
                g.move_object_by_effect(payment, Zone::Exile).unwrap();
                assert_eq!(g.turn.priority_player, None);
            }
            assert_eq!(count(&g, A), 2);
            assert_eq!(g.exile.len(), 2);
            step(&mut g, true);
            sba(&mut g);
            assert_eq!(count(&g, A), 1);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        }
        26162 => {
            let s = etb(&mut g, d, A);
            let k = CounterType::Mining;
            assert_eq!(g.counter_count(s, k), 3);
            g.remove_counters(s, k, 3, None, None).unwrap();
            sba(&mut g);
            assert!(g.battlefield.contains(&s));
            assert!(drain(&mut g, s).entries.is_empty());
        }
        26180 | 26188 => {
            let s = put(&mut g, d, A);
            g.create_object_from_definition(&plain(), B, GY);
            let w = enter(&mut g, &named("Jace Beleren", "jace-beleren"));
            assert!(drain(&mut g, s).entries.is_empty());
            assert!(!g.current_has_static_ability_id(w, K::Indestructible));
            let h = enter(
                &mut g,
                &named("Thalia, Guardian of Thraben", "thalia-guardian-of-thraben"),
            );
            if c.id == 26180 {
                assert_eq!(drain(&mut g, s).entries.len(), 1);
                assert_eq!(g.current_power(h), Some(3));
            } else {
                assert!(g.current_has_static_ability_id(h, K::Indestructible));
            }
        }
        26183 => {
            let s = put(&mut g, d, A);
            let a = put(&mut g, &plain(), A);
            let x = unit(&mut g, B, 2, 3);
            let y = unit(&mut g, B, 2, 3);
            attack(&mut g, &[(a, B)]);
            g.turn.step = Some(Step::DeclareBlockers);
            let mut cs = g.combat.take().unwrap();
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::apply_blocker_declarations(
                &mut g,
                &mut cs,
                &mut q,
                &[x, y].map(|blocker| ironsmith::decision::BlockerDeclaration {
                    blocker,
                    blocking: a,
                }),
                B,
            )
            .unwrap();
            g.combat = Some(cs);
            stack(&mut g, from(q, s), 1, None);
            gone(&mut g, y);
            pop(&mut g, &mut dm);
            assert_eq!(stats(&g, a), (5, 9));
        }
        26199 | 26200 => {
            let s = put(&mut g, d, A);
            stock(&mut g, 3);
            if c.id == 26200 {
                let x = g.create_object_from_definition(
                    &named("Servant of the Scale", "servant-of-the-scale"),
                    B,
                    H,
                );
                let k = g.object(x).unwrap().stable_id;
                assert!(
                    !g.move_object_with_etb_processing_with_dm(x, BF, &mut dm)
                        .unwrap()
                        .pending
                );
                let y = g.find_object_by_stable_id(k).unwrap();
                assert_eq!(g.counter_count(y, P), 1);
                assert!(drain(&mut g, s).entries.is_empty());
            }
            let x = unit(&mut g, B, 1, 4);
            act(
                &mut g,
                A,
                vec![Effect::put_counters(
                    CounterType::Charge,
                    2,
                    ChooseSpec::SpecificObject(x),
                )],
            );
            let q = drain(&mut g, s);
            run_queue(&mut g, q, 1, None);
            assert_eq!(hand(&g, A), 1);
        }
        26207 => {
            let s = put(&mut g, d, A);
            let x = unit(&mut g, A, 1, 4);
            let y = unit(&mut g, A, 1, 4);
            let z = unit(&mut g, B, 1, 4);
            act(
                &mut g,
                A,
                vec![Effect::put_counters(P, 4, ChooseSpec::SpecificObject(s))],
            );
            let q = drain(&mut g, s);
            run_queue(&mut g, q, 1, None);
            for (v, n) in [(x, 1), (y, 1), (z, 0), (s, 4)] {
                assert_eq!(g.counter_count(v, P), n);
            }
        }
        26214 => {
            let s = put(&mut g, d, A);
            let x = put(&mut g, &card(Land), A);
            stock(&mut g, 4);
            fund(&mut g, "3gg");
            activate(&mut g, s, &mut dm);
            assert!(g.battlefield.contains(&x));
            assert!(!g.battlefield.contains(&s));
            let y = put(&mut g, &card(Land), A);
            dm.limit = Some(2);
            pop(&mut g, &mut dm);
            assert!(!g.battlefield.contains(&x) && !g.battlefield.contains(&y));
            assert_eq!(count(&g, A), 2);
            assert!(g.battlefield.iter().all(|&v| g.is_tapped(v)));
        }
        26215 => {
            let x = unit(&mut g, B, 1, 7);
            let land = put(&mut g, &card(Land), A);
            grant(&mut g, land, StaticAbility::indestructible());
            let e = spell(&mut g, d, A, vec![O(x), O(land)]);
            resolve(&mut g, e);
            assert!(g.battlefield.contains(&land));
            let y = token(&g);
            assert!(g.is_tapped(y) && g.current_has_subtype(y, Subtype::Planet));
            assert_eq!(g.damage_on(x), 6);
        }
        26217 | 26218 => {
            for ty in if c.id == 26217 {
                vec![Artifact, Creature, Enchantment, Land, Instant]
            } else {
                vec![Enchantment]
            } {
                let mut g = game();
                let host = put(&mut g, &plain(), A);
                stock(&mut g, 2);
                let choice = if ty == Creature {
                    named("Grizzly Bears", "grizzly-bears")
                } else if c.id == 26218 {
                    named("Holy Strength", "holy-strength")
                } else {
                    card(ty)
                };
                g.create_object_from_definition(&choice, A, LIB);
                fund(&mut g, "3gg");
                let h = play(&mut g, d, &mut dm);
                assert_eq!(g.stack.len(), 2);
                assert_eq!(g.stack[0].x_value, Some(3));
                pop(&mut g, &mut dm);
                assert_eq!(g.stack[0].object_id, h);
                assert_eq!(
                    count(&g, A),
                    if matches!(ty, Land | Instant) { 1 } else { 2 }
                );
                if c.id == 26218 {
                    let aura = g.battlefield[1];
                    assert_eq!(
                        g.object(aura).unwrap().attached_to,
                        Some(AttachmentTarget::Object(host))
                    );
                }
            }
        }
        26225 => {
            let cmd = commander(&mut g);
            for _ in 0..2 {
                g.record_commander_cast_from_command_zone_by(cmd, A);
                g.create_object_from_definition(
                    &named("Elvish Visionary", "elvish-visionary"),
                    A,
                    LIB,
                );
                g.create_object_from_definition(&card(Land), A, LIB);
            }
            stock(&mut g, 1);
            for _ in 0..3 {
                g.create_object_from_definition(
                    &named("Elvish Visionary", "elvish-visionary"),
                    A,
                    LIB,
                );
            }
            fund(&mut g, "4gg");
            let x = play(&mut g, d, &mut dm);
            pop(&mut g, &mut dm);
            assert_eq!(g.stack.len(), 3);
            for n in (1..=3).rev() {
                assert_eq!(g.stack[0].object_id, x);
                pop(&mut g, &mut dm);
                let mut q = pending(&mut g);
                assert_eq!(q.entries.len(), 1);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
                assert_eq!(g.stack.len(), n);
                pop(&mut g, &mut dm);
                assert_eq!(hand(&g, A), 4 - n);
            }
        }
        26240 => {
            for _ in 0..2 {
                g.create_object_from_definition(&named("Soul Warden", "soul-warden"), A, LIB);
            }
            let x = g.create_object_from_definition(d, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(x, A).with_x(2));
            dm.limit = Some(2);
            pop(&mut g, &mut dm);
            assert_eq!(count(&g, A), 2);
            let q = pending(&mut g);
            run_queue(&mut g, q, 2, None);
            assert_eq!(life(&g, A), 22);
        }
        26272 | 26276 => {
            let s = put(&mut g, d, A);
            let cmd = commander(&mut g);
            let k = g.object(cmd).unwrap().stable_id;
            let t = if c.id == 26272 {
                let b = unit(&mut g, B, 5, 1);
                let t = blocked(s, b);
                g.combat = Some(t.clone());
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::CombatDamage);
                let p =
                    ironsmith::game_loop::next_combat_damage_assignment_prompt(&g, &t, false, None)
                        .unwrap();
                p.record(&mut g, &[(O(b), 1), (T(B), 4)]);
                t
            } else {
                combat(s)
            };
            let q = from(damage_step(&mut g, t), s);
            if c.id == 26272 {
                sba(&mut g);
                assert!(!g.battlefield.contains(&s));
            }
            stack(&mut g, q, 1, None);
            if c.id == 26276 {
                let mut h = g.clone();
                let mut no = Pick {
                    decline: true,
                    ..Default::default()
                };
                pop(&mut h, &mut no);
                assert!(h.stack.is_empty());
                h.turn.phase = Phase::NextMain;
                h.turn.step = None;
                assert!(!castable(&h, cmd));
            }
            pop(&mut g, &mut dm);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(Some(g.stack[0].object_id), g.find_object_by_stable_id(k));
        }
        26303 => {
            let s = put(&mut g, d, A);
            stock(&mut g, 8);
            fund(&mut g, "3");
            dm.num = Some(1);
            let x = play(
                &mut g,
                &named("Stonecoil Serpent", "stonecoil-serpent"),
                &mut dm,
            );
            assert_eq!(g.stack.last().unwrap().object_id, s);
            let n = g.stack[0].x_value.unwrap();
            assert!(n > 0);
            assert_eq!(g.stack[0].object_id, x);
            g.stack[0].x_value = Some(n * 2);
            g.object_mut(x).unwrap().x_value = Some(n * 2);
            g.refresh_cast_spell_lki_for_stack_index(0);
            pop(&mut g, &mut dm);
            assert_eq!(dm.look, (n * 2) as usize);
            assert_eq!(hand(&g, A), 1);
        }
        26308 => {
            let s = put(&mut g, d, A);
            stock(&mut g, 3);
            for _ in 0..6 {
                g.create_object_from_definition(&plain(), A, H);
            }
            assert_eq!(g.current_toughness(s), Some(1));
            act(&mut g, A, vec![Effect::draw(2), Effect::discard(2)]);
            sba(&mut g);
            assert_eq!(g.current_toughness(s), Some(1));
            assert!(g.battlefield.contains(&s));
        }
        26320 | 26324 | 26325 => {
            let s = put(&mut g, d, A);
            let key = g.object(s).unwrap().stable_id;
            if c.id == 26324 {
                g.set_as_commander(s, A);
            }
            let x = put(&mut g, &plain(), A);
            let real = g.object(x).unwrap().stable_id;
            g.move_object_by_effect(x, GY).unwrap();
            let y = g.create_object_from_definition(&plain(), A, Zone::Stack);
            let countered = g.object(y).unwrap().stable_id;
            g.push_to_stack(StackEntry::new(y, A));
            cast(
                &mut g,
                &named("Counterspell", "counterspell"),
                B,
                0,
                vec![O(y)],
            );
            assert!(g.stack.is_empty());
            if c.id == 26320 {
                fund(&mut g, "4");
                activate(&mut g, s, &mut dm);
                pop(&mut g, &mut dm);
            } else {
                g.move_object_by_effect(s, GY).unwrap();
                if c.id == 26324 {
                    // First decline the graveyard SBA. Moving to exile
                    // on resolution then creates a fresh command-zone choice.
                    let mut stay = Pick { decline: true, ..Default::default() };
                    ironsmith::rules::state_based::apply_state_based_actions_with(&mut g, &mut stay)
                        .unwrap();
                    let grave = g.find_object_by_stable_id(key).unwrap();
                    assert_eq!(g.object(grave).unwrap().zone, GY);
                }
                let q = drain(&mut g, s);
                run_queue(&mut g, q, 1, None);
            }
            let v = g.find_object_by_stable_id(real).unwrap();
            assert!(g.battlefield.contains(&v));
            assert_eq!(g.is_tapped(v), c.id == 26320);
            assert!(
                g.player(A)
                    .unwrap()
                    .graveyard
                    .contains(&g.find_object_by_stable_id(countered).unwrap())
            );
            if c.id == 26324 {
                assert!(g.exile.contains(&g.find_object_by_stable_id(key).unwrap()));
                ironsmith::rules::state_based::apply_state_based_actions_with(&mut g, &mut dm)
                    .unwrap();
                assert_eq!(
                    g.object(g.find_object_by_stable_id(key).unwrap())
                        .unwrap()
                        .zone,
                    Zone::Command
                );
            }
        }
        26333 => {
            let x = put(&mut g, &plain(), A);
            let y = put(&mut g, &card(Enchantment), A);
            for v in [x, y] {
                change(&mut g, v, Modification::ChangeController(B));
            }
            let e = modal(&mut g, c, vec![O(x), O(y)]);
            resolve(&mut g, e);
            assert_eq!((hand(&g, A), hand(&g, B)), (2, 0));
        }
        26334 => {
            let x = put(&mut g, &plain(), A);
            put(&mut g, &plain(), A);
            put(&mut g, &plain(), B);
            cast(&mut g, d, A, 0, vec![O(x)]);
            assert_eq!(stats(&g, x), (4, 8));
            assert!(g.current_has_static_ability_id(x, K::Reach));
        }
        26338 => {
            for remove in [false, true] {
                let mut g = game();
                let x = unit(&mut g, A, 3, 2);
                let y = unit(&mut g, B, 4, 5);
                let e = modal(&mut g, c, vec![O(x)]);
                g.push_to_stack(e);
                if remove {
                    gone(&mut g, y);
                }
                pop(&mut g, &mut dm);
                assert_eq!(g.battlefield.contains(&x), !remove);
            }
        }
        26353 => {
            let s = put(&mut g, d, A);
            let x = g.create_object_from_definition(&card(Artifact), B, GY);
            let y =
                g.create_object_from_definition(&named("Grizzly Bears", "grizzly-bears"), B, GY);
            for _ in 0..5 {
                g.create_object_from_definition(&plain(), B, LIB);
            }
            fund(&mut g, "3b");
            dm.to = Some(O(x));
            dm.illegal = Some(O(y));
            activate(&mut g, s, &mut dm);
            assert_eq!(g.stack[0].x_value, Some(3));
            pop(&mut g, &mut dm);
            assert_eq!(g.player(B).unwrap().graveyard.len(), 4);
            assert_eq!(count(&g, A), 2);
        }
        26356..=26358 => {
            let mut s = put(&mut g, d, A);
            loyalty(&mut g, s, 4);
            let x = unit(&mut g, B, 3, 4);
            let k = CounterType::Named("corruption".into());
            assert!(ironsmith::can_target_object(&g, s, x, B).is_legal());
            g.add_counters(x, k.clone(), 1).unwrap();
            if c.id == 26358 {
                gone(&mut g, s);
                s = put(&mut g, d, A);
                loyalty(&mut g, s, 4);
                assert_eq!(g.counter_count(x, k), 1);
            }
            refresh(&mut g);
            if c.id == 26356 {
                g.turn.active_player = B;
                g.turn.priority_player = Some(B);
                g.remove_summoning_sickness(x);
                assert!(declare(&mut g, &[(x, AttackTarget::Planeswalker(s))]).0);
                let t = g.combat.clone().unwrap();
                damage_step(&mut g, t);
            } else {
                assert!(!ironsmith::can_target_object(&g, s, x, B).is_legal());
                hurt(&mut g, x, s, 3);
            }
            assert_eq!(g.counter_count(s, L), 4);
        }
        26378 => {
            put(&mut g, d, A);
            let x = unit(&mut g, A, 2, 7);
            let y = unit(&mut g, A, 4, 1);
            let mut t = combat(x);
            t.attackers.push(AttackerInfo {
                creature: y,
                target: AttackTarget::Player(B),
            });
            damage_step(&mut g, t);
            assert_eq!(life(&g, B), 9);
            assert_eq!(stats(&g, x), (2, 7));
        }
        26400 | 26402 => {
            let mut g = table(false);
            for _ in 0..3 {
                g.create_object_from_definition(&plain(), B, GY);
            }
            cast(&mut g, d, A, 0, vec![T(B)]);
            assert_eq!(count(&g, A), 3);
            let keys = g
                .battlefield
                .iter()
                .map(|&x| {
                    assert!(g.is_manifested(x));
                    assert!(g.can_player_look_at_face_down_permanent(x, A));
                    assert!(!g.can_player_look_at_face_down_permanent(x, C));
                    g.object(x).unwrap().stable_id
                })
                .collect::<Vec<_>>();
            if c.id == 26400 {
                assert!(g.leave_game(A).unwrap());
                for key in keys {
                    assert!(g.exile.contains(&g.find_object_by_stable_id(key).unwrap()));
                }
            }
        }
        26407 => {
            for n in [1, 2] {
                let mut g = game();
                let x = unit(&mut g, B, 1, 2);
                for _ in 0..n {
                    g.create_object_from_definition(&plain(), A, GY);
                }
                cast(&mut g, d, A, 0, vec![O(x)]);
                assert_eq!(g.battlefield.contains(&x), n == 1);
            }
        }
        26421 => {
            put(&mut g, d, A);
            put(&mut g, d, A);
            let x = g.create_object_from_definition(&named("Forest", "forest"), A, H);
            for n in [2, 3] {
                g.player_mut(A).unwrap().lands_played_this_turn = n;
                assert_eq!(
                    ironsmith::compute_legal_actions(&g, A)
                        .unwrap()
                        .iter()
                        .any(|a| matches!(a,LegalAction::PlayLand{land_id} if *land_id==x)),
                    n == 2
                );
            }
        }
        26424 => {
            let s = put(&mut g, d, A);
            stock(&mut g, 6);
            let x = g.create_object_from_definition(&plain(), A, H);
            assert!(from(step(&mut g, true), s).entries.is_empty());
            gone(&mut g, x);
            assert!(drain(&mut g, s).entries.is_empty());
            g.turn.turn_number += 2;
            let q = from(step(&mut g, true), s);
            run_queue(&mut g, q, 1, None);
            assert_eq!(hand(&g, A), 3);
        }
        26427 => {
            let x = unit(&mut g, B, 1, 6);
            act(&mut g, A, vec![Effect::create_tokens(plain(), 1)]);
            fund(&mut g, "1rr");
            dm.to = Some(O(x));
            dm.num = Some(1);
            play(&mut g, d, &mut dm);
            pop(&mut g, &mut dm);
            assert_eq!(g.damage_on(x), 1);
            g.move_object_by_effect(x, GY).unwrap();
            let q = pending(&mut g);
            run_queue(&mut g, q, 1, None);
            assert_eq!(count(&g, A), 2);
        }
        26437 => {
            let s = put(&mut g, d, A);
            act(&mut g, A, vec![Effect::create_tokens(card(Artifact), 1)]);
            let x = token(&g);
            change(&mut g, x, Modification::AddCardTypes(vec![Creature]));
            change(&mut g, x, base(2, 2));
            assert!(g.current_is_creature(x));
            let q = from(attack(&mut g, &[(s, B)]), s);
            run_queue(&mut g, q, 1, None);
            let y = token(&g);
            assert_ne!(x, y);
            assert!(!g.current_is_creature(y));
            assert!(g.is_tapped(y));
            assert!(
                !g.combat
                    .as_ref()
                    .unwrap()
                    .attackers
                    .iter()
                    .any(|a| a.creature == y)
            );
        }
        26448 => {
            let s = put(&mut g, d, A);
            act(&mut g, A, vec![Effect::create_tokens(plain(), 1)]);
            let x = token(&g);
            g.tap(x);
            g.add_counters(x, P, 2).unwrap();
            change(&mut g, x, Modification::AddCardTypes(vec![Artifact]));
            dm.to = Some(O(x));
            activate(&mut g, s, &mut dm);
            pop(&mut g, &mut dm);
            let y = token(&g);
            assert_ne!(x, y);
            assert!(!g.is_tapped(y));
            assert_eq!(stats(&g, y), (2, 6));
            assert!(!g.current_has_card_type(y, Artifact));
        }
        26464 => {
            g.turn.active_player = B;
            g.turn.priority_player = Some(A);
            fund(&mut g, "5r");
            dm.to = Some(T(B));
            let id = play(&mut g, d, &mut dm);
            assert_eq!(g.stack[0].x_value, Some(3));
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            let snap = ironsmith::UnifiedObjectSnapshot::from_object(g.object(id).unwrap(), &g);
            assert_eq!(snap.mana_value(), 4);
            pop(&mut g, &mut dm);
            assert_eq!(life(&g, B), 17);
        }
        26465 => {
            let x = put(&mut g, &plain(), A);
            let s = put(&mut g, d, A);
            attach(&mut g, s, x);
            fund(&mut g, "rr");
            let acts = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==s))
                .collect::<Vec<_>>();
            assert_eq!(acts.len(), 2);
            for a in acts {
                action(&mut g, A, a, &mut dm).unwrap();
            }
            pop(&mut g, &mut dm);
            assert_eq!(hand(&g, A), 1);
            pop(&mut g, &mut dm);
            assert_eq!(g.current_power(x), Some(3));
        }
        26501 => {
            let s = put(&mut g, d, A);
            for n in [1, 2] {
                g.create_object_from_definition(&plain(), A, LIB);
                act(&mut g, A, vec![Effect::mill(1)]);
                if n == 1 {
                    g.turn_store.turn_history.clear_for_new_turn();
                    g.turn.turn_number += 1;
                }
            }
            let gy = &g.player(A).unwrap().graveyard;
            let old = gy[0];
            let new = gy[1];
            let q = from(damage_step(&mut g, combat(s)), s);
            let mut q = q;
            dm.to = Some(O(new));
            dm.illegal = Some(O(old));
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
            assert_eq!(g.stack[0].targets, vec![O(new)]);
            pop(&mut g, &mut dm);
            assert_eq!(hand(&g, A), 1);
        }
        26509 => {
            let s = put(&mut g, d, A);
            let x = put(&mut g, &plain(), A);
            let q = from(attack(&mut g, &[(s, B), (x, B)]), s);
            stack(&mut g, q, 1, None);
            gone(&mut g, x);
            pop(&mut g, &mut dm);
            assert_eq!(life(&g, B), 19);
        }
        26516 => {
            for face in [false, true] {
                let mut g = game();
                let s = put(&mut g, d, A);
                let x = if face {
                    let x = put(&mut g, &named("Grizzly Bears", "grizzly-bears"), A);
                    assert!(g.set_face_down(x));
                    g.set_manifested(x);
                    x
                } else {
                    put(&mut g, &named("Ornithopter", "ornithopter"), A)
                };
                fund(&mut g, "1");
                dm.to = Some(O(x));
                activate(&mut g, s, &mut dm);
                pop(&mut g, &mut dm);
                assert_eq!(
                    g.object(s).unwrap().attached_to,
                    Some(AttachmentTarget::Object(x))
                );
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            }
        }
        26527..=26529 => {
            for active in [false, true] {
                let mut g = game();
                if active {
                    put(&mut g, d, A);
                }
                match c.id {
                    26527 => {
                        let x = put(&mut g, &named("Silver Knight", "silver-knight"), B);
                        let bolt = g.create_object_from_definition(
                            &named("Lightning Bolt", "lightning-bolt"),
                            A,
                            Zone::Stack,
                        );
                        assert!(!ironsmith::can_target_object(&g, x, bolt, A).is_legal());
                        cast(&mut g, &named("Pyroclasm", "pyroclasm"), A, 0, vec![]);
                        assert_eq!(g.damage_on(x), if active { 2 } else { 0 });
                    }
                    26528 => {
                        let x = put(&mut g, &named("Spectral Lynx", "spectral-lynx"), B);
                        cast(
                            &mut g,
                            &named("Savage Twister", "savage-twister"),
                            A,
                            2,
                            vec![],
                        );
                        assert_eq!(g.damage_on(x), if active { 2 } else { 0 });
                    }
                    _ => {
                        let s = put(&mut g, &named("The Red Terror", "the-red-terror"), A);
                        cast(
                            &mut g,
                            &named("Lightning Bolt", "lightning-bolt"),
                            A,
                            0,
                            vec![T(B)],
                        );
                        let q = drain(&mut g, s);
                        run_queue(&mut g, q, 1, None);
                        assert_eq!(g.counter_count(s, P), 1);
                        assert_eq!(life(&g, B), 17);
                    }
                }
            }
        }
        26536 => {
            let s = put(&mut g, d, A);
            g.tap(s);
            stock(&mut g, 5);
            act(
                &mut g,
                A,
                vec![Effect::untap(ChooseSpec::SpecificObject(s))],
            );
            let q = drain(&mut g, s);
            fund(&mut g, "4");
            run_queue(&mut g, q, 1, None);
            assert_eq!(hand(&g, A), 1);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 2);
        }
        26543 => {
            put(&mut g, d, A);
            let s = unit(&mut g, A, 1, 2);
            grant(&mut g, s, StaticAbility::lifelink());
            damage_step(&mut g, combat(s));
            assert_eq!((life(&g, A), life(&g, B)), (20, 20));
            g.add_counters(s, P, 1).unwrap();
            damage_step(&mut g, combat(s));
            assert_eq!((life(&g, A), life(&g, B)), (21, 19));
        }
        26544 | 26545 => {
            let mut out = vec![];
            for i in [0, 1] {
                let mut g = game();
                put(&mut g, d, A);
                let x = unit(&mut g, A, 1, 3);
                let n = if c.id == 26544 {
                    cast(
                        &mut g,
                        &named("Mending Hands", "mending-hands"),
                        B,
                        0,
                        vec![T(B)],
                    );
                    10
                } else {
                    put(&mut g, &named("Furnace of Rath", "furnace-of-rath"), A);
                    3
                };
                let mut order = Order(i, vec![]);
                g.push_to_stack(StackEntry::ability(
                    x,
                    A,
                    vec![Effect::deal_damage(n, ChooseSpec::SpecificPlayer(B))],
                ));
                resolve_stack_entry_with(&mut g, &mut order)
                    .unwrap()
                    .expect_complete();
                assert_eq!(order.1, vec![B]);
                out.push(20 - life(&g, B));
            }
            out.sort();
            assert_eq!(
                out,
                if c.id == 26544 {
                    vec![1, 3]
                } else {
                    vec![2, 3]
                }
            );
        }
        26546 => {
            put(&mut g, d, A);
            let aura = put(&mut g, &named("Pariah", "pariah"), B);
            let x = unit(&mut g, B, 2, 8);
            attach(&mut g, aura, x);
            let s = unit(&mut g, A, 8, 5);
            damage_step(&mut g, combat(s));
            assert_eq!((life(&g, B), g.damage_on(x)), (20, 4));
        }
        26561 => {
            let s = put(&mut g, &named("Vengeful Dead", "vengeful-dead"), A);
            let x = unit(&mut g, A, 1, 1);
            cast(&mut g, d, A, 0, vec![O(x)]);
            refresh(&mut g);
            assert!(g.current_has_subtype(x, Subtype::Zombie));
            assert_eq!(g.current_colors(x), Some(ironsmith::ColorSet::BLACK));
            let q = from(sba(&mut g), s);
            assert!(!g.battlefield.contains(&x));
            run_queue(&mut g, q, 1, None);
            assert_eq!(life(&g, B), 19);
        }
        26574 => {
            g.create_object_from_definition(
                &named("Mogis, God of Slaughter", "mogis-god-of-slaughter"),
                A,
                GY,
            );
            g.create_object_from_definition(&plain(), B, GY);
            cast(&mut g, d, A, 0, vec![]);
            assert_eq!(count(&g, A), 2);
            let mut seen = 0;
            for &x in &g.battlefield {
                let creature = g.current_is_creature(x);
                seen += usize::from(creature);
                assert_eq!(g.current_has_subtype(x, Subtype::Zombie), creature);
                assert!(g.current_has_static_ability_id(x, K::CantBlock));
            }
            assert_eq!(seen, 1);
        }
        26579 => {
            let s = put(&mut g, d, A);
            let x = unit(&mut g, B, 1, 6);
            let y = unit(&mut g, B, 1, 6);
            cast(
                &mut g,
                &named("Electrickery", "electrickery"),
                A,
                0,
                vec![O(x)],
            );
            let q = drain(&mut g, s);
            run_queue(&mut g, q, 1, None);
            assert_eq!(g.damage_on(x), 3);
            cast(&mut g, &named("Tremor", "tremor"), A, 0, vec![]);
            let q = drain(&mut g, s);
            assert_eq!(q.entries.len(), 3);
            assert_eq!(g.damage_on(y), 1);
        }
        26580 => {
            let s = put(&mut g, d, A);
            let angel = named("Serra Angel", "serra-angel");
            put(&mut g, &angel, B);
            for n in 1..=3 {
                let x = etb(&mut g, &angel, A);
                assert_eq!(g.counter_count(x, P), n);
            }
            assert_eq!(g.counter_count(s, P), 0);
        }
        _ => unreachable!(),
    }
}
fn base(a: i32, b: i32) -> Modification {
    Modification::SetPowerToughness {
        power: a.into(),
        toughness: b.into(),
        sublayer: ironsmith::continuous::PtSublayer::Setting,
    }
}

fn etb(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let x = g.create_object_from_definition(d, p, H);
    let k = g.object(x).unwrap().stable_id;
    assert!(
        !g.move_object_with_etb_processing_with_dm(x, BF, &mut Pick::default())
            .unwrap()
            .pending
    );
    g.find_object_by_stable_id(k).unwrap()
}
