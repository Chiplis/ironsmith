//! Furygale through Geistflame.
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
        if self.decline { 0 } else { 3.min(c.max) }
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
fn ty(t: Subtype, a: i32, b: i32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Example")
        .card_types(vec![Creature])
        .subtypes(vec![t])
        .power_toughness(PowerToughness::fixed(a, b))
        .build()
}
fn typed(g: &mut GameState, p: PlayerId, t: Subtype) -> ObjectId {
    put(g, &ty(t, 2, 7), p)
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
use ironsmith::{ObjectFilter, static_abilities::StaticAbilityId as K};
fn untap(g: &mut GameState, p: PlayerId) {
    g.turn.active_player = p;
    g.turn.phase = Phase::Beginning;
    g.turn.step = Some(Step::Untap);
    ironsmith::turn::execute_untap_step(g);
}
fn castable(g: &GameState, x: ObjectId) -> bool {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==x))
}
fn block(g: &mut GameState, x: ObjectId, b: ObjectId) -> TriggerQueue {
    g.turn.step = Some(Step::DeclareBlockers);
    let mut cs = g.combat.take().unwrap();
    let mut q = TriggerQueue::new();
    ironsmith::game_loop::apply_blocker_declarations(
        g,
        &mut cs,
        &mut q,
        &[ironsmith::decision::BlockerDeclaration {
            blocker: b,
            blocking: x,
        }],
        B,
    )
    .unwrap();
    g.combat = Some(cs);
    q
}

fn state(g: &mut GameState, n: usize) {
    let (entries, active) = ironsmith::triggers::check_state_triggers(g, &[]);
    *g.effect_store.active_state_trigger_conditions = active;
    assert_eq!(
        entries.len(),
        n,
        "state trigger, stack size {}",
        g.stack.len()
    );
    let mut q = TriggerQueue::new();
    for t in entries {
        q.add(t);
    }
    put_triggers_on_stack_with_dm(g, &mut q, &mut SelectFirstDecisionMaker).unwrap();
}
use Target::{Object as O, Player as T};
const GY: Zone = Zone::Graveyard;
const L: CounterType = CounterType::Loyalty;
fn entry(g: &GameState, s: ObjectId, i: usize, targets: Vec<Target>) -> StackEntry {
    let (a, e) = g
        .current_abilities(s)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(a, b)| match b.kind {
            AbilityKind::Activated(x) => Some((a, x.effects)),
            _ => None,
        })
        .nth(i)
        .unwrap();
    let o = g.object(s).unwrap();
    StackEntry::ability(s, A, e)
        .with_ability_index(a)
        .with_source_info(o.stable_id, o.name.to_string())
        .with_targets(targets)
}
fn offered(g: &GameState, x: ObjectId) -> bool {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .iter()
        .any(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
}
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
pub(super) fn run(c: &Case) {
    let mut g = game();
    let d = &c.def;
    let mut dm = Pick::default();
    match c.id {
        24418 => {
            let x = put(&mut g, &plain(), A);
            let s = put(&mut g, d, A);
            attach(&mut g, s, x);
            let aura = put(&mut g, &named("Holy Strength", "holy-strength"), A);
            attach(&mut g, aura, x);
            let a = g.create_object_from_definition(
                &named("Copy Enchantment", "copy-enchantment"),
                A,
                Zone::Stack,
            );
            let key = g.object(a).unwrap().stable_id;
            dm.choice = Some(aura);
            g.push_to_stack(StackEntry::new(a, A));
            pop(&mut g, &mut dm);
            let copy = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(
                g.object(copy).unwrap().attached_to,
                Some(AttachmentTarget::Object(x))
            );
            let other = put(&mut g, &named("Phyrexian Arena", "phyrexian-arena"), A);
            fund(&mut g, "2ww");
            activate(&mut g, s, &mut dm);
            pop(&mut g, &mut dm);
            assert_eq!(count(&g, A), 1);
            let q = step(&mut g, false);
            stack(&mut g, q, 1, None);
            dm.choice = Some(other);
            dm.seen.clear();
            pop(&mut g, &mut dm);
            let new = g.find_object_by_stable_id(key).unwrap();
            assert!(g.battlefield.contains(&new));
            assert_eq!(g.current_name(new), g.current_name(other));
            assert_eq!(g.object(new).unwrap().attached_to, None);
            assert!(dm.seen.iter().all(|v| !v.contains(&other) || v.len() == 1));
        }
        24420 => {
            // A's Spirit, temporarily controlled by B, returns as a copy of
            // Voice of All via Mystic Reflection. Its owner chooses the color.
            let s = put(&mut g, d, A);
            let key = g.object(s).unwrap().stable_id;
            change(&mut g, s, Modification::ChangeController(B));
            assert_eq!(g.current_controller(s), Some(B));
            let angel = put(&mut g, &named("Voice of All", "voice-of-all"), B);
            cast(
                &mut g,
                &named("Mystic Reflection", "mystic-reflection"),
                A,
                0,
                vec![O(angel)],
            );
            let mut e = entry(&g, s, 0, vec![]);
            e.controller = B;
            g.push_to_stack(e);
            pop(&mut g, &mut dm);
            let x = g.find_object_by_stable_id(key).unwrap();
            assert_ne!(s, x);
            assert_eq!(g.current_controller(x), Some(A));
            assert_eq!(g.current_name(x), g.current_name(angel));
            assert!(dm.seats.contains(&A) && !dm.seats.contains(&B));
        }
        24815 => {
            let plains = put(&mut g, &named("Plains", "plains"), A);
            let m = put(&mut g, &named("Mountain", "mountain"), A);
            let x =
                g.create_object_from_definition(&named("Flashfires", "flashfires"), B, Zone::Stack);
            g.push_to_stack(StackEntry::new(x, B));
            change(
                &mut g,
                x,
                Modification::RewriteText(
                    ironsmith_core::TextChange::basic_land_type(Subtype::Plains, Subtype::Mountain)
                        .unwrap(),
                ),
            );
            cast(&mut g, d, A, 0, vec![O(x)]);
            assert_eq!(g.stack.len(), 2);
            pop(&mut g, &mut dm);
            assert!(!g.battlefield.contains(&plains) && g.battlefield.contains(&m));
            pop(&mut g, &mut dm);
            assert!(!g.battlefield.contains(&m));
        }
        24958 => {
            for emerge in [true, false] {
                let mut g = game();
                let s = put(&mut g, d, A);
                let x = g.create_object_from_definition(
                    &named("Decimator of the Provinces", "decimator-of-the-provinces"),
                    A,
                    Zone::Hand,
                );
                if emerge {
                    fund(&mut g, "3ggg");
                } else {
                    put(&mut g, &named("Ashnod's Altar", "ashnod-s-altar"), A);
                    fund(&mut g, "8");
                }
                dm.choice = Some(s);
                let a=ironsmith::compute_legal_actions(&g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method,..} if *spell_id==x && if emerge {matches!(casting_method,ironsmith::CastingMethod::Alternative(_))}else{matches!(casting_method,ironsmith::CastingMethod::Normal)})).unwrap();
                action(&mut g, A, a, &mut dm).unwrap();
                assert!(!g.battlefield.contains(&s));
                assert!(g.stack.iter().any(|e| e.object_id == s));
                while g.stack.len() > 1 {
                    pop(&mut g, &mut dm);
                }
                assert!(
                    g.battlefield
                        .iter()
                        .any(|&v| g.current_has_subtype(v, Subtype::Eldrazi))
                );
            }
        }
        25503 | 25504 | 25505 => {
            let pw = put(
                &mut g,
                &named("Garruk Wildspeaker", "garruk-wildspeaker"),
                B,
            );
            if c.id == 25505 {
                put(&mut g, &named("Ghostly Prison", "ghostly-prison"), B);
            }
            cast(&mut g, d, A, 0, vec![]);
            let ids = g
                .battlefield
                .iter()
                .copied()
                .filter(|&x| g.current_controller(x) == Some(A))
                .collect::<Vec<_>>();
            assert_eq!(ids.len(), 2);
            let a = ids[0];
            let b = ids[1];
            let to = AttackTarget::Player(B);
            let walker = AttackTarget::Planeswalker(pw);
            if c.id == 25504 {
                g.tap(a);
            }
            for (ds, ok) in match c.id {
                25503 => vec![
                    (vec![(a, to.clone()), (b, to.clone())], true),
                    (vec![(a, walker), (b, to.clone())], false),
                ],
                25504 => vec![(vec![(b, to.clone())], true), (vec![], false)],
                _ => vec![(vec![(a, walker)], true), (vec![], true)],
            } {
                assert_eq!(declare(&mut g.clone(), &ds).0, ok);
            }
        }
        25526 => {
            let s = put(&mut g, d, A);
            g.player_mut(B).unwrap().poison_counters = 8;
            let q = from(damage_step(&mut g, combat(s)), s);
            stack(&mut g, q, 1, None);
            gone(&mut g, s);
            pop(&mut g, &mut dm);
            assert_eq!(g.player(B).unwrap().poison_counters, 10);
            sba(&mut g);
            assert!(g.player(B).unwrap().has_lost);
        }
        25534 => {
            let s = put(&mut g, d, A);
            put(
                &mut g,
                &named("Sphere of Resistance", "sphere-of-resistance"),
                A,
            );
            fund(&mut g, "4");
            play(&mut g, &card(Artifact), &mut dm);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            assert_eq!(g.stack.last().unwrap().object_id, s);
            pop(&mut g, &mut dm);
            assert_eq!(life(&g, A), 17);
            assert_eq!(g.counter_count(*g.battlefield.last().unwrap(), P), 3);
        }
        25537 => {
            g.mark_upkeep_began(A);
            let s = put(&mut g, d, A);
            let q = from(step(&mut g, true), s);
            run_queue(&mut g, q, 1, None);
            assert!(g.current_has_static_ability_id(s, K::Flying));
            ironsmith::turn::execute_cleanup_step(&mut g);
            g.turn.turn_number += 2;
            untap(&mut g, A);
            assert!(g.current_has_static_ability_id(s, K::Flying));
            g.mark_upkeep_began(A);
            let q = from(step(&mut g, true), s);
            assert_eq!(q.entries.len(), 1);
            refresh(&mut g);
            assert!(!g.current_has_static_ability_id(s, K::Flying));
        }
        25577 => {
            for n in [0, 3] {
                let mut g = game();
                stock(&mut g, 5);
                let s = if n == 0 {
                    enter(&mut g, d)
                } else {
                    cast(&mut g, d, A, n, vec![]);
                    g.battlefield[0]
                };
                let q = drain(&mut g, s);
                run_queue(&mut g, q, 1, None);
                assert_eq!(hand(&g, A), n as usize);
            }
        }
        25578 => {
            let mut g = table(false);
            let s = put(&mut g, d, A);
            for p in [A, B, C, C] {
                put(&mut g, &card(Artifact), p);
            }
            refresh(&mut g);
            assert_eq!(
                (g.current_power(s), g.current_toughness(s)),
                (Some(4), Some(4))
            );
        }
        25581 => {
            for target in [false, true] {
                let mut g = game();
                stock(&mut g, 4);
                let x = g.create_object_from_definition(&plain(), A, GY);
                let e = spell(
                    &mut g,
                    d,
                    A,
                    if target { vec![T(A), O(x)] } else { vec![T(A)] },
                );
                g.push_to_stack(e);
                if target {
                    gone(&mut g, x);
                }
                pop(&mut g, &mut dm);
                assert_eq!(hand(&g, A), 1);
                assert!(g.turn_store.turn_history.event_records.iter().any(|r| {
                    r.event
                        .downcast::<ironsmith::events::other::ShuffleLibraryEvent>()
                        .is_some()
                }));
            }
        }
        25596 | 25597 => {
            let s = g.create_object_from_definition(d, A, Zone::Stack);
            let src = put(&mut g, &named("Bonesplitter", "bonesplitter"), A);
            let green = put(&mut g, &named("Grizzly Bears", "grizzly-bears"), A);
            if c.id == 25596 {
                g.push_to_stack(StackEntry::new(s, A));
                refresh(&mut g);
                assert!(ironsmith::can_target_object(&g, s, src, A).is_legal());
                cast(
                    &mut g,
                    &named("Counterspell", "counterspell"),
                    B,
                    0,
                    vec![O(s)],
                );
                assert_eq!(g.stack.len(), 1);
                pop(&mut g, &mut dm);
            } else {
                g.move_object_by_effect(s, BF).unwrap();
            }
            let x = *g.battlefield.last().unwrap();
            refresh(&mut g);
            assert!(!ironsmith::can_target_object(&g, x, src, A).is_legal());
            assert!(ironsmith::can_target_object(&g, x, green, A).is_legal());
        }
        25621 => {
            let mut g = table(false);
            let x = put(&mut g, &plain(), A);
            let y = put(&mut g, &plain(), A);
            let z = put(&mut g, &plain(), A);
            let w = put(
                &mut g,
                &named("Garruk Wildspeaker", "garruk-wildspeaker"),
                B,
            );
            for id in [x, y, z] {
                g.remove_summoning_sickness(id);
            }
            assert!(
                declare(
                    &mut g,
                    &[
                        (x, AttackTarget::Player(B)),
                        (y, AttackTarget::Player(C)),
                        (z, AttackTarget::Planeswalker(w))
                    ]
                )
                .0
            );
            cast(&mut g, d, A, 0, vec![]);
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&v| g.current_has_subtype(v, Subtype::Elf))
                    .count(),
                3
            );
        }
        25665 | 25666 => {
            for n in [2, 3] {
                let mut g = game();
                let obj = if c.id == 25665 {
                    let mut defs = super::subject(
                        &serde_json::json!({"route":"bonecrusher-giant-stomp","faces":["Bonecrusher Giant","Stomp"]}),
                    );
                    for face in &defs {
                        g.register_linked_face_definition(face);
                    }
                    defs.remove(0)
                } else {
                    named("Fireball", "fireball")
                };
                let x = g.create_object_from_definition(&obj, B, Zone::Stack);
                if c.id == 25666 {
                    g.object_mut(x).unwrap().x_value = Some(n);
                }
                let key = g.object(x).unwrap().stable_id;
                g.push_to_stack(
                    StackEntry::new(x, B)
                        .with_x(n)
                        .with_targets(if c.id == 25665 { vec![] } else { vec![T(A)] }),
                );
                g.force_next_die_roll(if c.id == 25665 { 1 } else { 11 });
                cast(&mut g, d, A, 0, vec![O(x)]);
                let y = g.find_object_by_stable_id(key).unwrap();
                assert!(g.exile.contains(&y));
                if c.id == 25666 {
                    assert_eq!(castable(&g, y), n == 3);
                } else {
                    fund(&mut g, "1r");
                    let a=ironsmith::compute_legal_actions(&g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id,casting_method,..} if *spell_id==y&&matches!(casting_method.origin_method(),ironsmith::CastingMethod::SplitOtherHalf|ironsmith::CastingMethod::SplitOtherHalfPlayFrom{..}))).expect("cast Stomp from Gale's permission");
                    dm.to = Some(T(B));
                    action(&mut g, A, a, &mut dm).unwrap();
                    pop(&mut g, &mut dm);
                    assert_eq!(life(&g, B), 18);
                    break;
                }
            }
        }
        25704 | 25705 | 25706 => {
            for n in if c.id == 25706 { vec![0, 1] } else { vec![3] } {
                let mut g = game();
                let s = put(&mut g, d, A);
                let x = put(&mut g, &plain(), A);
                let y = put(&mut g, &plain(), A);
                stock(&mut g, 6);
                for _ in 0..n {
                    g.create_object_from_definition(&plain(), A, Zone::Hand);
                }
                let q = from(attack(&mut g, &[(s, B), (x, B), (y, B)]), s);
                stack(&mut g, q, 1, None);
                if c.id == 25704 {
                    gone(&mut g, x);
                    gone(&mut g, y);
                }
                pop(&mut g, &mut dm);
                assert_eq!(g.player(A).unwrap().graveyard.len(), usize::from(n > 0));
                assert_eq!(hand(&g, A), if n == 0 { 0 } else { n + 1 });
            }
        }
        25717 | 25718 | 25719 => {
            let s = enter(&mut g, d);
            let x = if c.id == 25718 {
                s
            } else {
                put(&mut g, &plain(), A)
            };
            g.add_counters(x, P, 3).unwrap();
            let q = drain(&mut g, s);
            stack(&mut g, q, 1, None);
            if c.id == 25717 {
                gone(&mut g, s);
            }
            dm.choice = Some(x);
            pop(&mut g, &mut dm);
            assert!(g.stack.is_empty());
            if x != s {
                assert_eq!(g.counter_count(x, P), 0);
            }
            if c.id != 25717 {
                assert_eq!(g.counter_count(s, P), 6);
            }
        }
        25723 => {
            let x = put(&mut g, &plain(), A);
            let y = put(&mut g, &plain(), A);
            cast(&mut g, d, A, 0, vec![O(x)]);
            g.add_counters(x, P, 2).unwrap();
            assert_eq!(g.current_power(x), Some(5));
            g.move_object_by_effect(x, GY).unwrap();
            let q = drain(&mut g, x);
            run_queue(&mut g, q, 1, Some(O(y)));
            assert_eq!(g.counter_count(y, P), 5);
        }
        25724 => {
            for n in [0, 2] {
                let mut g = game();
                let x = unit(&mut g, B, 1, 7);
                for _ in 0..n {
                    g.create_object_from_definition(d, A, GY);
                }
                cast(&mut g, d, A, 0, vec![O(x)]);
                assert_eq!(g.damage_on(x), 2 + n);
                assert_eq!(g.player(A).unwrap().graveyard.len(), 1 + n as usize);
            }
        }
        25784 => {
            for _ in 0..3 {
                g.force_next_coin_flip(ironsmith_core::CoinFace::Heads);
            }
            let e = spell(&mut g, d, A, vec![T(B)]);
            g.push_to_stack(e);
            let mut choose = Again(0);
            resolve_stack_entry_with(&mut g, &mut choose)
                .unwrap()
                .expect_complete();
            assert_eq!(g.turn_store.turn_history.completed_coin_flip_count(A), 3);
            assert_eq!((life(&g, A), life(&g, B)), (27, 13));
        }
        25796 => {
            let s = put(&mut g, d, A);
            g.turn.active_player = B;
            g.turn.priority_player = Some(A);
            fund(&mut g, "r");
            dm.to = Some(T(B));
            let x = play(&mut g, &named("Lightning Bolt", "lightning-bolt"), &mut dm);
            let key = g.object(x).unwrap().stable_id;
            assert_eq!(g.stack.last().unwrap().object_id, s);
            pop(&mut g, &mut dm);
            pop(&mut g, &mut dm);
            let y = g.find_object_by_stable_id(key).unwrap();
            assert!(g.exile.contains(&y));
            assert_eq!(g.counter_count(y, CounterType::Time), 3);
            assert_eq!(life(&g, B), 17);
            let (_, ev) = g
                .remove_counters(y, CounterType::Time, 3, None, None)
                .unwrap();
            let mut q = TriggerQueue::new();
            for tr in ironsmith::check_triggers(&g, &ev) {
                if tr.source == y {
                    q.add(tr);
                }
            }
            stack(&mut g, q, 1, None);
            dm.to = Some(T(A));
            pop(&mut g, &mut dm);
            assert_eq!(g.stack.last().unwrap().targets, vec![T(A)]);
            pop(&mut g, &mut dm);
            assert_eq!(life(&g, A), 17);
        }
        25819 => {
            for artifact in [false, true] {
                let mut g = game();
                put(&mut g, d, A);
                let s = put(&mut g, &named("Blood Artist", "blood-artist"), A);
                let x = put(&mut g, &plain(), A);
                if artifact {
                    change(&mut g, x, Modification::AddCardTypes(vec![Artifact]));
                }
                g.move_object_by_effect(x, GY).unwrap();
                assert_eq!(drain(&mut g, s).entries.len(), if artifact { 2 } else { 1 });
            }
        }
        25827 => {
            for twice in [false, true] {
                let mut g = game();
                if twice {
                    put(&mut g, &named("Furnace of Rath", "furnace-of-rath"), B);
                }
                let x = unit(&mut g, B, 1, 3);
                for _ in 0..5 {
                    g.create_object_from_definition(&card(Instant), A, GY);
                }
                cast(&mut g, d, A, 0, vec![O(x)]);
                assert_eq!(
                    (g.damage_on(x), life(&g, B)),
                    if twice { (6, 16) } else { (3, 18) }
                );
            }
        }
        25841 => {
            let x = typed(&mut g, A, Subtype::Wizard);
            let bear = named("Grizzly Bears", "grizzly-bears");
            for _ in 0..2 {
                g.create_object_from_definition(&bear, A, Zone::Library);
            }
            cast(&mut g, &c.faces[1], A, 0, vec![]);
            assert_eq!(g.exile.len(), 2);
            fund(&mut g, "2gg");
            let id = g.exile[0];
            let a = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
                .unwrap();
            action(&mut g, A, a, &mut dm).unwrap();
            gone(&mut g, x);
            pop(&mut g, &mut dm);
            assert_eq!(count(&g, A), 1);
            assert!(!castable(&g, g.exile[0]));
        }
        25872 => {
            for n in [1, 3] {
                let mut g = game();
                let s = put(&mut g, d, A);
                let p = g.current_power(s).unwrap();
                attack(&mut g, &[(s, B)]);
                let ds = (0..n)
                    .map(|_| ironsmith::decision::BlockerDeclaration {
                        blocker: unit(&mut g, B, 1, 1),
                        blocking: s,
                    })
                    .collect::<Vec<_>>();
                g.turn.step = Some(Step::DeclareBlockers);
                let mut cs = g.combat.take().unwrap();
                let mut q = TriggerQueue::new();
                refresh(&mut g);
                ironsmith::game_loop::apply_blocker_declarations(&mut g, &mut cs, &mut q, &ds, B)
                    .unwrap();
                g.combat = Some(cs);
                run_queue(&mut g, q, 1, None);
                assert_eq!(g.current_power(s), Some(p + 2 * n));
            }
        }
        25878 => {
            for before in [false, true] {
                let mut g = game();
                let s = put(&mut g, d, A);
                let swamp = named("Snow-Covered Swamp", "snow-covered-swamp");
                let land = if before {
                    Some(put(&mut g, &swamp, A))
                } else {
                    None
                };
                g.remove_summoning_sickness(s);
                activate(&mut g, s, &mut dm);
                if let Some(x) = land {
                    gone(&mut g, x);
                } else {
                    put(&mut g, &swamp, A);
                }
                pop(&mut g, &mut dm);
                assert_eq!(life(&g, B), if before { 19 } else { 18 });
            }
        }
        25881 => {
            let s = put(&mut g, d, A);
            g.add_counters(s, CounterType::Charge, 2).unwrap();
            let mut q = TriggerQueue::new();
            generate_and_queue_step_triggers(&mut g, &mut q);
            stack(&mut g, from(q, s), 1, None);
            g.add_counters(s, CounterType::Charge, 1).unwrap();
            gone(&mut g, s);
            pop(&mut g, &mut dm);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 3);
        }
        25913 => {
            for first in [true, false] {
                let mut g = game();
                let s = put(&mut g, d, A);
                let x = unit(&mut g, B, 7, 8);
                grant(
                    &mut g,
                    if first { s } else { x },
                    StaticAbility::first_strike(),
                );
                g.remove_summoning_sickness(s);
                dm.to = Some(O(x));
                activate(&mut g, s, &mut dm);
                pop(&mut g, &mut dm);
                assert_eq!((g.damage_on(x), g.damage_on(s)), (7, 7));
            }
        }
        25931 | 25938 => {
            let x = put(&mut g, &plain(), B);
            change(&mut g, x, Modification::ChangeController(A));
            let s = put(&mut g, d, A);
            refresh(&mut g);
            assert_eq!(g.current_power(x), Some(4));
            if c.id == 25931 {
                act(
                    &mut g,
                    A,
                    vec![Effect::sacrifice(ObjectFilter::creature(), 1)],
                );
                assert!(!g.battlefield.contains(&s));
            } else {
                let altar = put(&mut g, &named("Altar of Dementia", "altar-of-dementia"), A);
                dm.to = Some(T(B));
                dm.choice = Some(x);
                activate(&mut g, altar, &mut dm);
                assert!(!g.battlefield.contains(&s));
                assert!(dm.seen.iter().all(|ids| !ids.contains(&x)));
            }
            assert!(g.battlefield.contains(&x));
        }
        25941 => {
            let s = put(&mut g, d, A);
            let saga = put(
                &mut g,
                &named("The Birth of Meletis", "the-birth-of-meletis"),
                A,
            );
            g.add_counters(saga, CounterType::Lore, 2).unwrap();
            pending(&mut g);
            let q = from(attack(&mut g, &[(s, B)]), s);
            run_queue(&mut g, q, 1, None);
            assert_eq!(g.counter_count(saga, CounterType::Lore), 1);
            assert_eq!(g.counter_count(s, P), 1);
            assert!(drain(&mut g, saga).entries.is_empty());
            let mut q = TriggerQueue::new();
            ironsmith::game_loop::add_lore_counters_and_check_chapters(&mut g, saga, 1, &mut q)
                .unwrap();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            assert_eq!(from(q, saga).entries.len(), 1);
        }
        25943 => {
            for face in &c.faces {
                g.register_linked_face_definition(face);
            }
            let s = put(&mut g, &c.faces[0], A);
            loyalty(&mut g, s, 3);
            state(&mut g, 0);
            g.remove_counters(s, L, 1, None, None).unwrap();
            state(&mut g, 1);
            g.remove_counters(s, L, 1, None, None).unwrap();
            state(&mut g, 0);
            assert_eq!(g.stack.len(), 1);
            pop(&mut g, &mut dm);
            assert_eq!(
                g.current_name(s).unwrap().to_string(),
                "Garruk, the Veil-Cursed"
            );
        }
        25944 | 25945 => {
            let s = put(&mut g, &c.faces[1], A);
            let x = put(&mut g, &plain(), A);
            g.create_object_from_definition(&plain(), A, GY);
            g.push_to_stack(entry(&g, s, 2, vec![]));
            if c.id == 25945 {
                g.create_object_from_definition(&plain(), A, GY);
            }
            pop(&mut g, &mut dm);
            let y = put(&mut g, &plain(), A);
            g.create_object_from_definition(&plain(), A, GY);
            refresh(&mut g);
            assert_eq!(g.current_power(x), Some(if c.id == 25944 { 3 } else { 4 }));
            assert_eq!(g.current_power(y), Some(2));
            assert!(g.current_has_static_ability_id(x, K::Trample));
            assert!(!g.current_has_static_ability_id(y, K::Trample));
        }
        25946 => {
            let s = put(&mut g, &c.faces[1], A);
            let x = put(&mut g, &plain(), A);
            grant(&mut g, x, StaticAbility::shroud());
            g.create_object_from_definition(&plain(), A, Zone::Library);
            let e = entry(&g, s, 1, vec![]);
            resolve(&mut g, e);
            assert!(!g.battlefield.contains(&x));
            assert_eq!(hand(&g, A), 1);
        }
        25949 => {
            let s = put(&mut g, d, A);
            loyalty(&mut g, s, 3);
            let x = put(&mut g, &card(Land), A);
            let y = put(&mut g, &card(Land), B);
            dm.to = Some(O(x));
            dm.other = Some(O(y));
            activate(&mut g, s, &mut dm);
            assert_eq!(g.stack[0].targets, vec![O(x), O(y)]);
            g.tap(y);
            pop(&mut g, &mut dm);
            assert!(!g.is_tapped(y));
        }
        25952 => {
            let s = put(&mut g, d, A);
            let w = put(
                &mut g,
                &named("Garruk Wildspeaker", "garruk-wildspeaker"),
                B,
            );
            loyalty(&mut g, w, 1);
            stock(&mut g, 8);
            let mut t = combat(s);
            t.attackers[0].target = AttackTarget::Planeswalker(w);
            let q = from(damage_step(&mut g, t), s);
            stack(&mut g, q, 1, None);
            pop(&mut g, &mut dm);
            assert_eq!(dm.look, 4);
        }
        25968 => {
            for walker in [false, true] {
                let mut g = game();
                let s = put(&mut g, d, A);
                let w = put(
                    &mut g,
                    &named("Garruk Wildspeaker", "garruk-wildspeaker"),
                    B,
                );
                let x = put(&mut g, &plain(), A);
                let e = entry(&g, s, 3, vec![T(B)]);
                resolve(&mut g, e);
                g.remove_summoning_sickness(x);
                let (ok, q) = declare(
                    &mut g,
                    &[(
                        x,
                        if walker {
                            AttackTarget::Planeswalker(w)
                        } else {
                            AttackTarget::Player(B)
                        },
                    )],
                );
                assert!(ok);
                run_queue(&mut g, q, usize::from(!walker), None);
                assert_eq!(g.current_power(x), Some(if walker { 2 } else { 7 }));
            }
        }
        25969 => {
            let s = put(&mut g, d, A);
            let w = put(&mut g, d, B);
            loyalty(&mut g, s, 5);
            loyalty(&mut g, w, 5);
            dm.to = Some(O(w));
            activate(&mut g, s, &mut dm);
            pop(&mut g, &mut dm);
            assert!(g.battlefield.contains(&s) && !g.battlefield.contains(&w));
        }
        25970 => {
            let s = put(&mut g, d, A);
            let e = entry(&g, s, 2, vec![]);
            resolve(&mut g, e);
            g.create_object_from_definition(&plain(), A, Zone::Library);
            fund(&mut g, "1g");
            let x = play(&mut g, &named("Grizzly Bears", "grizzly-bears"), &mut dm);
            assert_eq!(g.stack.len(), 2);
            pop(&mut g, &mut dm);
            assert_eq!(g.stack.len(), 1);
            assert_eq!(g.stack[0].object_id, x);
            assert_eq!(count(&g, A), 2);
            assert!(pending(&mut g).entries.is_empty());
            pop(&mut g, &mut dm);
            assert_eq!(count(&g, A), 3);
        }
        25971 => {
            let s = put(&mut g, d, A);
            g.push_to_stack(entry(&g, s, 1, vec![]));
            let x = g.create_object_from_definition(
                &named("Grizzly Bears", "grizzly-bears"),
                A,
                Zone::Hand,
            );
            dm.choice = Some(x);
            pop(&mut g, &mut dm);
            assert_eq!(count(&g, A), 2);
            assert_eq!(hand(&g, A), 0);
        }
        25972 => {
            let s = put(&mut g, d, A);
            loyalty(&mut g, s, 1);
            let e = entry(&g, s, 0, vec![]);
            resolve(&mut g, e);
            let wolf = g.battlefield[1];
            assert!(g.current_has_subtype(wolf, Subtype::Wolf));
            let src = unit(&mut g, B, 2, 1);
            resolve(
                &mut g,
                StackEntry::ability(
                    src,
                    B,
                    vec![
                        Effect::deal_damage(2, ChooseSpec::SpecificObject(wolf)),
                        Effect::deal_damage(1, ChooseSpec::SpecificObject(s)),
                    ],
                ),
            );
            let q = sba(&mut g);
            assert!(!g.battlefield.contains(&s) && !g.battlefield.contains(&wolf));
            run_queue(&mut g, q, 1, None);
            assert!(!g.battlefield.contains(&s));
        }
        25975 => {
            let s = put(&mut g, d, A);
            put(&mut g, &card(Land), A);
            g.push_to_stack(entry(&g, s, 2, vec![]));
            put(&mut g, &card(Land), A);
            put(&mut g, &card(Land), B);
            pop(&mut g, &mut dm);
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&i| g.current_has_subtype(i, Subtype::Wurm))
                    .count(),
                2
            );
        }
        25977 | 25979 => {
            let s = put(&mut g, d, A);
            let x = unit(&mut g, A, 4, 4);
            let e = entry(&g, s, 2, vec![]);
            resolve(&mut g, e);
            let y = unit(&mut g, A, 4, 4);
            let b = unit(&mut g, B, 1, 8);
            for a in [x, y] {
                let t = blocked(a, b);
                g.combat = Some(t.clone());
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::CombatDamage);
                let opt =
                    ironsmith::game_loop::next_combat_damage_assignment_prompt(&g, &t, false, None);
                if a == y {
                    assert!(opt.is_none_or(|p| p.division.unblocked_alternative.is_none()));
                } else {
                    let prompt = opt.unwrap();
                    assert_eq!(prompt.division.unblocked_alternative, Some(T(B)));
                    if c.id == 25979 {
                        assert!(prompt.validate(&g, &[(O(b), 2), (T(B), 2)]).is_err());
                        for t in [T(B), O(b)] {
                            prompt.validate(&g, &[(t, 4)]).unwrap();
                        }
                    }
                }
            }
        }
        26005 => {
            for blocking in [true, false] {
                let mut g = game();
                let s = put(&mut g, d, A);
                let x = unit(&mut g, A, 3, 4);
                let b = unit(&mut g, B, 2, 7);
                attach(&mut g, s, if blocking { b } else { x });
                attack(&mut g, &[(x, B)]);
                block(&mut g, x, b);
                let t = g.combat.clone().unwrap();
                assert!(t.blocked_attackers.contains(&x));
                damage_step(&mut g, t);
                assert_eq!((g.damage_on(x), g.damage_on(b)), (0, 0));
            }
        }
        26065 => {
            let s = put(&mut g, d, A);
            let x = g.create_object_from_definition(&plain(), A, GY);
            gone(&mut g, x);
            let q = from(step(&mut g, false), s);
            stack(&mut g, q, 1, None);
            g.add_counters(s, P, 3).unwrap();
            let power = g.current_power(s).unwrap();
            gone(&mut g, s);
            pop(&mut g, &mut dm);
            assert_eq!(life(&g, B), 20 - power);
        }
        26072 => {
            stock(&mut g, 4);
            let cycling = named("Tranquil Thicket", "tranquil-thicket");
            let x = g.create_object_from_definition(&cycling, A, Zone::Hand);
            fund(&mut g, "g");
            activate(&mut g, x, &mut dm);
            pop(&mut g, &mut dm);
            put(&mut g, d, A);
            let y = g.create_object_from_definition(&cycling, A, Zone::Hand);
            refresh(&mut g);
            assert!(!offered(&g, y));
            fund(&mut g, "g");
            assert!(offered(&g, y));
        }
        26073 => {
            put(&mut g, d, A);
            stock(&mut g, 4);
            let x = g.create_object_from_definition(
                &named("Shark Typhoon", "shark-typhoon"),
                A,
                Zone::Hand,
            );
            activate(&mut g, x, &mut dm);
            assert_eq!(g.stack[0].x_value.unwrap_or(0), 0);
            assert_eq!(g.stack.len(), 2);
            pop(&mut g, &mut dm);
            assert_eq!(count(&g, A), 2);
            let shark = g.battlefield[1];
            assert_eq!(g.current_power(shark), Some(0));
            sba(&mut g);
            assert!(!g.battlefield.contains(&shark));
        }
        26122 => {
            for decline in [false, true] {
                let mut g = game();
                let x = unit(&mut g, B, 1, 6);
                grant(&mut g, x, StaticAbility::flying());
                let s = enter(&mut g, d);
                let q = drain(&mut g, s);
                stack(&mut g, q, 1, Some(O(x)));
                assert_eq!(g.stack[0].targets, vec![O(x)]);
                dm.decline = decline;
                pop(&mut g, &mut dm);
                assert_eq!(g.damage_on(x), if decline { 0 } else { 4 });
            }
        }
        26129 => {
            let s = put(&mut g, d, A);
            g.add_counters(s, CounterType::Charge, 3).unwrap();
            fund(&mut g, "1r");
            dm.to = Some(T(B));
            activate(&mut g, s, &mut dm);
            assert_eq!(g.counter_count(s, CounterType::Charge), 0);
            g.add_counters(s, CounterType::Charge, 2).unwrap();
            pop(&mut g, &mut dm);
            assert_eq!(life(&g, B), 17);
            assert_eq!(g.counter_count(s, CounterType::Charge), 2);
        }
        _ => unreachable!(),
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
struct Again(usize);
impl DecisionMaker for Again {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 += 1;
        self.0 <= 2 && c.can_accept
    }
}
