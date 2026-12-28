//! Individual control and timing scenarios from Sevinne’s Reclamation through Shaun.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget as At, AttackerDeclaration, CombatState, DecisionMaker, StackEntry,
    StaticAbility as S, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::{BlockerDeclaration, SelectFirstDecisionMaker as First},
    decisions::context::{BooleanContext, TargetsContext},
    game_loop::{
        apply_attacker_declarations_with_dm, apply_multiplayer_blocker_declarations,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with,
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
fn grant(g: &mut GameState, x: ObjectId, s: S) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(
            src,
            A,
            EffectTarget::Specific(x),
            Modification::AddAbility(s),
        )
        .until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
struct Choose(bool, Option<ObjectId>);
impl DecisionMaker for Choose {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.0 && c.can_accept
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(t) = self.1 {
            assert!(c.requirements[0].legal_targets.contains(&Target::Object(t)));
            vec![Target::Object(t)]
        } else {
            First.decide_targets(g, c)
        }
    }
}
fn resolve(g: &mut GameState, yes: bool) {
    resolve_stack_entry_with(g, &mut Choose(yes, None))
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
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
fn spell(g: &mut GameState, d: &CardDefinition, p: PlayerId, ts: Vec<Target>) {
    let s = g.create_object_from_definition(d, p, Zone::Stack);
    g.push_to_stack(StackEntry::new(s, p).with_targets(ts));
    resolve(g, true)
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
    apply_attacker_declarations_with_dm(g, &mut co, &mut q, &ds, &mut Choose(true, None))
        .map_err(|e| format!("{e:?}"))?;
    g.combat = Some(co);
    g.refresh_continuous_state().unwrap();
    Ok(q)
}
fn start(g: &mut GameState, xs: &[ObjectId]) -> TriggerQueue {
    attack(
        g,
        &xs.iter().map(|&x| (x, At::Player(B))).collect::<Vec<_>>(),
    )
    .unwrap()
}
fn trig(g: &mut GameState, mut q: TriggerQueue, s: ObjectId, t: Option<ObjectId>, n: usize) {
    q.entries.retain(|e| e.source == s);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(g, &mut q, &mut Choose(true, t)).unwrap();
    assert_eq!(g.stack.len(), n);
}
use ironsmith::{
    CardType as T, ChooseSpec, Effect,
    continuous::PtSublayer,
    decisions::context::SelectObjectsContext,
    game_loop::{check_and_apply_sbas, try_drain_pending_trigger_events},
};
const PLUS: CounterType = CounterType::PlusOnePlusOne;
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn set(g: &mut GameState, x: ObjectId, p: i32, t: i32) {
    change(
        g,
        x,
        Modification::SetPowerToughness {
            power: p.into(),
            toughness: t.into(),
            sublayer: PtSublayer::Setting,
        },
    )
}
fn power(g: &GameState, x: ObjectId) -> i32 {
    g.current_power(x).unwrap()
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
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
fn damage_step(g: &mut GameState, first: bool) -> TriggerQueue {
    g.turn.step = Some(Step::CombatDamage);
    let co = g.combat.clone().unwrap();
    let es = ironsmith::execute_combat_damage_step(g, &co, first);
    let mut q = TriggerQueue::new();
    ironsmith::queue_combat_damage_triggers(g, &es, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn attach(g: &mut GameState, s: ObjectId, x: ObjectId) {
    assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
    g.refresh_continuous_state().unwrap();
}
fn leave(g: &mut GameState, x: ObjectId) {
    g.move_object_by_effect(x, Zone::Exile).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn sba(g: &mut GameState) {
    check_and_apply_sbas(g, &mut TriggerQueue::new()).unwrap();
}
fn resolve_all(g: &mut GameState) {
    while !g.stack.is_empty() {
        resolve(g, true)
    }
}
fn table() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 3;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn deal(g: &mut GameState, x: ObjectId, t: ChooseSpec, n: i32) -> TriggerQueue {
    let p = g.current_controller(x).unwrap();
    g.push_to_stack(StackEntry::ability(x, p, vec![Effect::deal_damage(n, t)]));
    resolve(g, true);
    pending(g)
}
fn fill(g: &mut GameState, p: PlayerId, z: Zone, n: usize) {
    for _ in 0..n {
        g.create_object_from_definition(&unit(), p, z);
    }
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn count(q: &TriggerQueue, x: ObjectId) -> usize {
    q.entries.iter().filter(|e| e.source == x).count()
}
use super::myriad::{act, fund};
use ironsmith::{
    LegalAction,
    decisions::context::{DistributeContext, SelectOptionsContext},
};
#[derive(Default)]
struct Picks {
    prefer: Option<ObjectId>,
    ts: Vec<Target>,
    to_c: bool,
    modes: Option<Vec<usize>>,
    declined: bool,
    numbers: Vec<PlayerId>,
    num: Option<u32>,
    mode: Option<usize>,
}
impl DecisionMaker for Picks {
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.ts.is_empty() {
            First.decide_targets(g, c)
        } else {
            self.ts.clone()
        }
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.declined && c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut ids = c
            .candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .collect::<Vec<_>>();
        ids.sort_by_key(|&i| Some(i) != self.prefer);
        ids.truncate(c.max.unwrap_or(ids.len()));
        ids
    }
    fn decide_number(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::NumberContext,
    ) -> u32 {
        self.numbers.push(c.player);
        self.num.unwrap_or(c.max).clamp(c.min, c.max)
    }
    fn decide_distribute(&mut self, _: &GameState, c: &DistributeContext) -> Vec<(Target, u32)> {
        if self.ts.is_empty() {
            return c.targets.iter().map(|v| (v.target.clone(), 1)).collect();
        }
        self.ts.iter().cloned().zip([3]).collect()
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(x) = self.prefer {
            if let Some(o) = c.options.iter().find(|o| o.legal && o.object_id == Some(x)) {
                return vec![o.index];
            }
        }
        if self.to_c {
            return vec![c.options.iter().rev().find(|o| o.legal).unwrap().index];
        }
        if let Some(i) = self.mode {
            return vec![i];
        }
        if let Some(m) = &self.modes {
            return m.clone();
        }
        First.decide_options(g, c)
    }
}
fn execute(g: &mut GameState, dm: &mut Picks) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn cast(g: &mut GameState, d: &CardDefinition) {
    let x = g.create_object_from_definition(d, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(x, A));
}
fn action(g: &GameState, x: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| match a {
            LegalAction::ActivateAbility { source, .. }
            | LegalAction::ActivateManaAbility { source, .. } => *source == x,
            LegalAction::CastSpell { spell_id, .. } => *spell_id == x,
            LegalAction::PlayLand { land_id } => *land_id == x,
            _ => false,
        })
}
fn step(g: &mut GameState, up: bool) -> TriggerQueue {
    g.turn.phase = if up { Phase::Beginning } else { Phase::Ending };
    g.turn.step = Some(if up { Step::Upkeep } else { Step::End });
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
fn do_action(g: &mut GameState, x: ObjectId, dm: &mut Picks) {
    let a = action(g, x).unwrap();
    act(g, A, a, dm).unwrap()
}
fn push(g: &mut GameState, mut q: TriggerQueue, dm: &mut Picks) {
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
}
fn at_combat(g: &mut GameState) -> TriggerQueue {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::BeginCombat);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    q
}
use ironsmith::{
    ColorSet, ManaCost, ManaSymbol, TurnRunner, TurnRunnerState, compute_legal_actions,
};
fn hit(g: &mut GameState, x: ObjectId) -> TriggerQueue {
    start(g, &[x]);
    block(g, &[]);
    damage_step(g, false)
}
fn pend(g: &mut GameState, dm: &mut Picks) {
    let q = pending(g);
    push(g, q, dm);
}
fn shackles(c: &Case) {
    let mut g = game();
    let mut dm = Picks::default();
    match c.id {
        57912..=57914 => {
            let w = place(&mut g, A, &named("Young Pyromancer"));
            let x = g.create_object_from_definition(&named("Elvish Visionary"), A, Zone::Graveyard);
            let y = g.create_object_from_definition(&named("Grizzly Bears"), A, Zone::Graveyard);
            let s = g.create_object_from_definition(&c.def, A, Zone::Graveyard);
            fill(&mut g, A, Zone::Library, 3);
            fund(&mut g, "4w");
            dm.ts = vec![Target::Object(x)];
            do_action(&mut g, s, &mut dm);
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g, true);
            if c.id == 57912 {
                leave(&mut g, x)
            }
            dm.ts = vec![Target::Object(y)];
            execute(&mut g, &mut dm);
            if c.id == 57912 {
                assert!(g.stack.is_empty());
                assert!(g.player(A).unwrap().graveyard.contains(&y))
            } else {
                assert_eq!(g.stack.len(), 1);
                let q = pending(&mut g);
                assert_eq!(count(&q, w), 0);
                assert_eq!(q.entries.len(), 1);
                push(&mut g, q, &mut dm);
                assert_eq!(g.stack.len(), 2);
                resolve(&mut g, true);
                assert_eq!(hand(&g, A), 1);
                assert!(g.player(A).unwrap().graveyard.contains(&y));
                resolve(&mut g, true);
                assert!(g.stack.is_empty());
                assert!(!g.player(A).unwrap().graveyard.contains(&y));
                assert_eq!(count(&pending(&mut g), w), 0)
            }
        }
        57938 | 57939 => {
            for role in 0..3 {
                let mut g = game();
                let a = body(&mut g, A);
                let b = body(&mut g, B);
                let idle = body(&mut g, B);
                start(&mut g, &[a]);
                if role == 2 {
                    block(&mut g, &[(b, a)]);
                }
                spell(&mut g, &c.def, A, vec![Target::Object([idle, a, b][role])]);
                if role < 2 {
                    let mut h = g.clone();
                    h.turn.step = Some(Step::DeclareBlockers);
                    let mut combat = h.combat.take().unwrap();
                    let mut q = TriggerQueue::new();
                    assert_eq!(
                        apply_multiplayer_blocker_declarations(
                            &mut h,
                            &mut combat,
                            &mut q,
                            &[BlockerDeclaration {
                                blocker: b,
                                blocking: a
                            }]
                        )
                        .is_ok(),
                        role == 0
                    );
                    if role == 0 {
                        block(&mut g, &[(b, a)]);
                        damage_step(&mut g, false);
                        assert_eq!((g.damage_on(a), g.damage_on(b)), (3, 3))
                    }
                } else {
                    damage_step(&mut g, false);
                    assert_eq!((g.damage_on(a), g.damage_on(b)), (0, 0))
                }
            }
        }
        57941 => {
            let s = place(&mut g, A, &c.def);
            fill(&mut g, A, Zone::Library, 1);
            g.push_to_stack(StackEntry::ability(s, A, vec![Effect::draw(1)]));
            resolve(&mut g, true);
            assert_eq!(hand(&g, A), 1);
            let q = pending(&mut g);
            trig(&mut g, q, s, None, 1);
            leave(&mut g, s);
            resolve(&mut g, true);
            assert_eq!(life(&g, A), 21)
        }
        57943 => {
            let x = body(&mut g, A);
            spell(&mut g, &c.def, B, vec![Target::Object(x)]);
            assert_eq!(g.battlefield.len(), 2);
            assert!(!g.is_tapped(x));
            g.tap(x);
            ironsmith::turn::execute_untap_step(&mut g);
            assert!(g.is_tapped(x))
        }
        57945 | 57947 => {
            for p in [A, B] {
                let mut g = game();
                let x = body(&mut g, B);
                let a = place(&mut g, p, &named("Bonesplitter"));
                attach(&mut g, a, x);
                let y = body(&mut g, B);
                spell(&mut g, &c.def, A, vec![Target::Object(x)]);
                let q = deal(&mut g, x, ChooseSpec::SpecificObject(y), 1);
                trig(&mut g, q, x, Some(a), 1);
                let mut h = g.clone();
                assert!(h.detach_object_from_current_target(a));
                resolve(&mut h, true);
                assert!(h.battlefield.contains(&a));
                resolve(&mut g, false);
                assert!(!g.battlefield.contains(&a));
            }
        }
        57963 => {
            let s = place(&mut g, A, &c.def);
            spell(&mut g, &named("Walking Corpse"), A, vec![]);
            let x = *g.battlefield.last().unwrap();
            let q = pending(&mut g);
            trig(&mut g, q, s, Some(x), 1);
            resolve(&mut g, true);
            assert!(g.object_has_ability(x, &S::intimidate()));
            assert!(attack(&mut g.clone(), &[(x, At::Player(B))]).is_err());
            grant(&mut g, x, S::haste());
            start(&mut g, &[x]);
        }
        _ => unreachable!(),
    }
}
fn shadow(c: &Case) {
    let mut g = game();
    let mut dm = Picks::default();
    match c.id {
        57966..=57969 => {
            let s = place(&mut g, A, &c.def);
            let x = place(&mut g, A, &named("Ornithopter"));
            grant(&mut g, x, S::vigilance());
            if c.id == 57966 {
                g.add_counters(x, PLUS, 1).unwrap();
            }
            let q = start(&mut g, &[x]);
            trig(&mut g, q, s, None, 1);
            if c.id == 57967 {
                change(&mut g, x, Modification::RemoveAllAbilities)
            }
            if c.id == 57968 {
                change(&mut g, x, Modification::RemoveCardTypes(vec![T::Creature]))
            }
            resolve(&mut g, true);
            assert_eq!(g.current_colors(x), Some(ColorSet::RED));
            assert_eq!(
                g.current_subtypes(x).unwrap().contains(&Subtype::Dragon),
                c.id != 57968
            );
            if c.id == 57968 {
                assert!(g.current_power(x).is_none())
            } else {
                if c.id == 57966 {
                    g.add_counters(x, PLUS, 1).unwrap();
                }
                let n = if c.id == 57966 { 6 } else { 4 };
                assert_eq!((power(&g, x), g.current_toughness(x)), (n, Some(n)));
                assert_eq!(g.object_has_ability(x, &S::flying()), c.id != 57967);
                assert_eq!(g.object_has_ability(x, &S::vigilance()), c.id != 57967)
            }
        }
        58000 | 58001 => {
            for pip in [
                ManaSymbol::White,
                ManaSymbol::Blue,
                ManaSymbol::Black,
                ManaSymbol::Red,
                ManaSymbol::Green,
                ManaSymbol::Colorless,
                ManaSymbol::Snow,
            ] {
                let mut g = game();
                let mut d = unit();
                d.card.mana_cost = Some(ManaCost::from_symbols(vec![pip]));
                g.create_object_from_definition(&d, B, Zone::Graveyard);
                spell(&mut g, &c.def, A, vec![Target::Player(B)]);
                let x = g.exile[0];
                fund(&mut g, if pip == ManaSymbol::Green { "r" } else { "g" });
                if pip == ManaSymbol::Snow {
                    assert!(action(&g, x).is_none())
                } else {
                    do_action(&mut g, x, &mut dm);
                    assert_eq!(g.stack.len(), 1);
                    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0)
                }
            }
        }
        58005 => {
            let s = place(&mut g, A, &c.def);
            assert!(g.attach_object_to_target(s, AttachmentTarget::Player(A)));
            fill(&mut g, A, Zone::Library, 3);
            g.turn.phase = Phase::NextMain;
            g.turn.step = None;
            g.mark_main_phase_started();
            stage(&mut g, s, false, 0, vec![]);
            let mut runner = TurnRunner::from_state_for_sync(TurnRunnerState::NextMainPriority);
            let mut q = TriggerQueue::new();
            runner.advance(&mut g, &mut q).unwrap();
            assert!(matches!(runner.state(), TurnRunnerState::Untap));
            for _ in 0..16 {
                runner.advance(&mut g, &mut q).unwrap();
                if matches!(runner.state(), TurnRunnerState::EndStep) {
                    break;
                }
            }
            assert!(matches!(runner.state(), TurnRunnerState::EndStep));
            assert_eq!(hand(&g, A), 1);
        }
        58012 => {
            let mut g = table();
            let s = place(&mut g, A, &c.def);
            let x = place(&mut g, A, &named("Grizzly Bears"));
            fill(&mut g, A, Zone::Library, 3);
            let q = hit(&mut g, s);
            trig(&mut g, q, s, None, 1);
            let n = life(&g, B);
            dm.prefer = Some(x);
            execute(&mut g, &mut dm);
            assert!(!g.battlefield.contains(&x));
            assert_eq!((life(&g, B), life(&g, C), hand(&g, A)), (n - 2, 18, 2))
        }
        58013 => {
            let b = place(&mut g, B, &named("Walking Corpse"));
            let x = body(&mut g, A);
            let y = body(&mut g, B);
            cast(&mut g, &c.def);
            dm.prefer = Some(b);
            execute(&mut g, &mut dm);
            deal(&mut g, b, ChooseSpec::SpecificObject(y), 2);
            assert_eq!(g.damage_on(y), 2);
            deal(&mut g, b, ChooseSpec::SpecificObject(x), 2);
            assert_eq!(g.damage_on(x), 0);
            assert_eq!(life(&g, A), 22)
        }
        58025 => {
            for n in [4, 5, 6] {
                let mut g = game();
                let s = place(&mut g, A, &c.def);
                fill(&mut g, A, Zone::Graveyard, n);
                let q = step(&mut g, true);
                trig(&mut g, q, s, None, usize::from(n < 6));
                fill(&mut g, A, Zone::Graveyard, 1);
                resolve_all(&mut g);
                assert_eq!(g.battlefield.contains(&s), n >= 5)
            }
        }
        58041 => {
            let s = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            g.set_summoning_sick(s);
            let mut horse = unit();
            horse.card.subtypes = vec![Subtype::Horse];
            let x = g.create_object_from_definition(&horse, A, Zone::Battlefield);
            g.set_summoning_sick(x);
            start(&mut g, &[s, x]);
        }
        _ => unreachable!(),
    }
}
fn shaman(c: &Case) {
    let mut g = game();
    let mut dm = Picks::default();
    match c.id {
        58070 => {
            for equipped in [false, true] {
                let mut g = game();
                let s = place(&mut g, A, &c.def);
                if equipped {
                    let x = body(&mut g, A);
                    attach(&mut g, s, x)
                }
                let b = body(&mut g, B);
                grant(&mut g, b, S::indestructible());
                fund(&mut g, "1");
                do_action(&mut g, s, &mut dm);
                resolve(&mut g, true);
                assert!(!g.object_has_ability(b, &S::indestructible()))
            }
        }
        58075 | 58076 => {
            for choose in [false, true] {
                let mut g = game();
                let s = place(&mut g, A, &c.def);
                let q = at_combat(&mut g);
                assert_eq!(count(&q, s), 1);
                dm.declined = !choose;
                dm.modes = Some(if choose { vec![0, 2] } else { vec![] });
                dm.ts = if choose {
                    vec![Target::Player(A), Target::Player(B)]
                } else {
                    vec![]
                };
                push(&mut g, q, &mut dm);
                if choose {
                    assert_eq!(g.stack.len(), 1);
                    assert_eq!(g.stack[0].targets.len(), 2);
                    assert_eq!(g.stack[0].chosen_modes.as_deref(), Some(&[0usize, 2][..]));
                } else {
                    assert!(g.stack.iter().all(|e| e.targets.is_empty()))
                }
                resolve_all(&mut g);
                assert_eq!(g.battlefield.len(), if choose { 2 } else { 1 });
            }
        }
        58107 | 58108 | 58109 => {
            let mut g = table();
            if c.id == 58108 {
                place(&mut g, A, &named("Thick-Skinned Goblin"));
            }
            spell(&mut g, &c.def, A, vec![]);
            let s = *g.battlefield.last().unwrap();
            for p in [B, C] {
                fill(&mut g, p, Zone::Library, 4)
            }
            g.mark_upkeep_began(A);
            let q = step(&mut g, true);
            trig(&mut g, q, s, None, 1);
            if c.id == 58109 {
                let mut h = g.clone();
                resolve(&mut h, false);
                assert!(!h.battlefield.contains(&s));
                assert_eq!(count(&pending(&mut h), s), 0)
            }
            resolve(&mut g, true);
            assert!(g.battlefield.contains(&s));
            let q = pending(&mut g);
            trig(&mut g, q, s, None, 1);
            execute(&mut g, &mut dm);
            assert_eq!((hand(&g, B), hand(&g, C)), (3, 3));
            if c.id == 58107 {
                assert_eq!(dm.numbers, vec![B, C])
            }
        }
        58110 => {
            let s = place(&mut g, A, &c.faces[0]);
            spell(&mut g, &unit(), A, vec![]);
            let x = *g.battlefield.last().unwrap();
            do_action(&mut g, s, &mut dm);
            g.set_current_controller(x, B).unwrap();
            resolve(&mut g, true);
            assert_eq!(g.current_controller(x), Some(B));
            assert_eq!(g.counter_count(x, PLUS), 1)
        }
        58133 | 58134 => {
            let x = g.create_object_from_definition(&named("Think Twice"), B, Zone::Graveyard);
            let y = g.create_object_from_definition(
                &named("Reassembling Skeleton"),
                B,
                Zone::Graveyard,
            );
            let own = g.create_object_from_definition(
                &named("Reassembling Skeleton"),
                A,
                Zone::Graveyard,
            );
            fund(&mut g, "3bu");
            fill(&mut g, A, Zone::Library, 2);
            assert!(action(&g, x).is_none());
            spell(&mut g, &c.def, A, vec![]);
            assert!(action(&g, own).is_some());
            if c.id == 58133 {
                assert!(!matches!(
                    action(&g, y),
                    Some(LegalAction::ActivateAbility { .. })
                ));
            }
            do_action(&mut g, x, &mut dm);
            resolve(&mut g, true);
            assert_eq!(hand(&g, A), 1);
            assert_eq!(g.exile.len(), 1)
        }
        58135 => {
            let s = place(&mut g, A, &named("Psychosis Crawler"));
            fill(&mut g, A, Zone::Hand, 3);
            fill(&mut g, A, Zone::Library, 2);
            g.refresh_continuous_state().unwrap();
            assert_eq!(power(&g, s), 3);
            spell(&mut g, &c.def, A, vec![]);
            assert_eq!((hand(&g, A), life(&g, A), life(&g, B)), (4, 24, 20));
            let q = pending(&mut g);
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
            assert_eq!(life(&g, B), 19)
        }
        _ => unreachable!(),
    }
}
fn shape(c: &Case) {
    let mut g = game();
    let mut dm = Picks::default();
    match c.id {
        58156 => {
            let s = place(&mut g, A, &c.def);
            let x = creature(&mut g, "Witness", 7, 7);
            g.move_object_by_effect(s, Zone::Graveyard).unwrap();
            let q = pending(&mut g);
            dm.ts = vec![Target::Object(x)];
            push(&mut g, q, &mut dm);
            execute(&mut g, &mut dm);
            let m = CounterType::MinusOneMinusOne;
            assert_eq!(g.counter_count(x, m), 3);
            g.remove_counters(x, m, 3, None, None).unwrap();
            g.add_counters(x, m, 2).unwrap();
            let q = step(&mut g, false);
            push(&mut g, q, &mut dm);
            resolve_all(&mut g);
            assert_eq!(g.counter_count(x, m), 0)
        }
        58177 => {
            let s = place(&mut g, A, &c.def);
            fill(&mut g, A, Zone::Library, 4);
            g.push_to_stack(StackEntry::ability(s, A, vec![Effect::gain_life(3)]));
            resolve(&mut g, true);
            let q = step(&mut g, false);
            trig(&mut g, q, s, None, 1);
            assert!(g.stack[0].x_value.is_none());
            fund(&mut g, "2");
            dm.num = Some(2);
            execute(&mut g, &mut dm);
            assert_eq!(hand(&g, A), 2);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0)
        }
        58181 => {
            let x = place(&mut g, B, &c.def);
            let s = g.create_object_from_definition(&named("Murder"), A, Zone::Hand);
            fund(&mut g, "1bb");
            dm.ts = vec![Target::Object(x)];
            do_action(&mut g, s, &mut dm);
            resolve(&mut g, true);
            assert!(!g.battlefield.contains(&x))
        }
        58193 => {
            let x = body(&mut g, A);
            spell(&mut g, &c.def, A, vec![Target::Object(x)]);
            let s = *g.battlefield.last().unwrap();
            let q = pending(&mut g);
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
            leave(&mut g, s);
            assert_eq!(g.counter_count(x, PLUS), 6);
            assert_eq!(power(&g, x), 9)
        }
        58194 => {
            let s = place(&mut g, A, &c.def);
            let x = body(&mut g, A);
            let e = entry(&g, s, false, 0, vec![Target::Object(x)]);
            g.push_to_stack(e);
            for i in [0, 1] {
                let mut h = g.clone();
                dm.mode = Some(i);
                execute(&mut h, &mut dm);
                assert_eq!(
                    (power(&h, x), h.current_toughness(x)),
                    if i == 0 { (5, Some(2)) } else { (1, Some(6)) }
                )
            }
        }
        58201 => {
            let s = place(&mut g, A, &c.def);
            let x = body(&mut g, B);
            // Both creatures qualify for the donor slot. Announce both
            // targets through the normal activation and preserve their roles.
            struct CopyPair(ObjectId, ObjectId);
            impl DecisionMaker for CopyPair {
                fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
                    assert_eq!(c.requirements.len(), 2);
                    let pair = vec![Target::Object(self.0), Target::Object(self.1)];
                    for (slot, target) in c.requirements.iter().zip(&pair) {
                        assert!(slot.legal_targets.contains(target));
                    }
                    pair
                }
            }
            super::myriad::fund(&mut g, "2u");
            let action = ironsmith::compute_legal_actions(&g, A).unwrap().into_iter()
                .find(|a| matches!(a, ironsmith::LegalAction::ActivateAbility { source, .. } if *source == s))
                .unwrap();
            super::myriad::act(&mut g, A, action, &mut CopyPair(s, x)).unwrap();
            assert_eq!(g.stack.last().unwrap().targets, [Target::Object(s), Target::Object(x)]);
            resolve(&mut g, true);
            assert_eq!(power(&g, s), 3, "copy before next turn");
            for p in [B, A] {
                g.next_turn();
                g.refresh_continuous_state().unwrap();
                assert_eq!(g.turn.active_player, p);
                assert_eq!(power(&g, s), if p == B { 3 } else { 1 })
            }
        }
        58206 => {
            dm.num = Some(3);
            cast(&mut g, &c.def);
            execute(&mut g, &mut dm);
            let s = g.battlefield[0];
            assert_eq!(power(&g, s), 3);
            set(&mut g, s, 6, 6);
            g.add_counters(s, PLUS, 1).unwrap();
            assert_eq!((power(&g, s), g.current_toughness(s)), (7, Some(7)))
        }
        58210 => {
            let s = place(&mut g, A, &c.def);
            let b = body(&mut g, B);
            let t = place(&mut g, A, &named("Tangle Wire"));
            g.add_counters(t, CounterType::Fade, 1).unwrap();
            g.turn.active_player = B;
            let q = step(&mut g, true);
            trig(&mut g, q, t, None, 1);
            execute(&mut g, &mut dm);
            assert!(g.is_tapped(b));
            assert_eq!(count(&pending(&mut g), s), 0);
            let x = body(&mut g, B);
            stage(&mut g, s, false, 0, vec![Target::Object(x)]);
            assert!(g.is_tapped(x));
            assert_eq!(count(&pending(&mut g), s), 1)
        }
        _ => unreachable!(),
    }
}
fn next_priority(g: &mut GameState, r: &mut TurnRunner, until: TurnRunnerState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    for _ in 0..7 {
        if r.state().sync_name() == until.sync_name() {
            return q;
        }
        r.advance(g, &mut q).unwrap();
    }
    panic!(
        "expected {}, got {}",
        until.sync_name(),
        r.state().sync_name()
    )
}
fn early(g: &mut GameState) -> (TurnRunner, TriggerQueue) {
    let mut r = TurnRunner::from_state_for_sync(TurnRunnerState::DeclareBlockersPriority);
    let q = next_priority(g, &mut r, TurnRunnerState::CombatDamageFirstStrikePriority);
    (r, q)
}
fn normal(g: &mut GameState, r: &mut TurnRunner) -> TriggerQueue {
    next_priority(g, r, TurnRunnerState::CombatDamageRegularPriority)
}
fn shark(c: &Case) {
    let mut g = game();
    let mut dm = Picks::default();
    match c.id {
        58240 | 58242 => {
            for (n, amount) in [("Youthful Knight", 2), ("Fencing Ace", 1)] {
                let mut g = game();
                let s = place(&mut g, A, &c.def);
                let late = c.id == 58242;
                if late {
                    grant(&mut g, s, S::double_strike())
                }
                let x = g.create_object_from_definition(&named(n), B, Zone::Graveyard);
                start(&mut g, &[s]);
                block(&mut g, &[]);
                let (mut runner, q) = early(&mut g);
                let q = if late {
                    let mut q = q;
                    q.entries.retain(|e| e.source == s);
                    assert_eq!(q.entries.len(), 1);
                    struct Skip;
                    impl DecisionMaker for Skip {
                        fn decide_targets(
                            &mut self,
                            _: &GameState,
                            _: &TargetsContext,
                        ) -> Vec<Target> {
                            vec![]
                        }
                    }
                    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Skip).unwrap();
                    resolve_all(&mut g);
                    assert!(g.player(B).unwrap().graveyard.contains(&x));
                    normal(&mut g, &mut runner)
                } else {
                    q
                };
                trig(&mut g, q, s, Some(x), 1);
                let before = life(&g, B);
                resolve(&mut g, true);
                assert_eq!(g.battlefield.len(), 2);
                let y = *g.battlefield.last().unwrap();
                assert!(g.is_tapped(y));
                assert!(
                    g.combat
                        .as_ref()
                        .unwrap()
                        .attackers
                        .iter()
                        .any(|a| a.creature == y)
                );
                if late {
                    let mut runner = TurnRunner::from_state_for_sync(
                        TurnRunnerState::CombatDamageRegularPriority,
                    );
                    runner.advance(&mut g, &mut TriggerQueue::new()).unwrap();
                    assert!(matches!(runner.state(), TurnRunnerState::EndCombat));
                    assert_eq!(life(&g, B), before)
                } else {
                    normal(&mut g, &mut runner);
                    assert_eq!(life(&g, B), before - amount)
                }
            }
        }
        58248 => {
            let x = g.create_object_from_definition(&c.def, A, Zone::Hand);
            fill(&mut g, A, Zone::Library, 2);
            fund(&mut g, "1u");
            dm.num = Some(0);
            let a = compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
                .unwrap();
            act(&mut g, A, a, &mut dm).unwrap();
            pend(&mut g, &mut dm);
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g, true);
            let y = g.battlefield[0];
            assert_eq!(power(&g, y), 0);
            assert!(g.object_has_ability(y, &S::flying()));
            sba(&mut g);
            assert!(g.battlefield.is_empty());
            resolve(&mut g, true);
            assert_eq!(hand(&g, A), 1)
        }
        58254 | 58255 => {
            for pip in [
                ManaSymbol::White,
                ManaSymbol::Blue,
                ManaSymbol::Black,
                ManaSymbol::Red,
                ManaSymbol::Green,
                ManaSymbol::Colorless,
                ManaSymbol::Snow,
            ] {
                let mut g = game();
                let d = CardDefinitionBuilder::new(CardId::new(), "Witness Land")
                    .card_types(vec![T::Land])
                    .with_ability(ironsmith::Ability::activated(
                        ironsmith::cost::TotalCost::mana(ManaCost::from_symbols(vec![pip])),
                        vec![Effect::gain_life(1)],
                    ))
                    .build();
                place(&mut g, B, &d);
                let s = place(&mut g, A, &c.def);
                fund(&mut g, if pip == ManaSymbol::Green { "r" } else { "g" });
                if (pip == ManaSymbol::Snow) != (c.id == 58255) {
                    continue;
                }
                if pip == ManaSymbol::Snow {
                    assert!(action(&g, s).is_none())
                } else {
                    do_action(&mut g, s, &mut dm);
                    resolve(&mut g, true);
                    assert_eq!(life(&g, A), 21);
                    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0)
                }
            }
        }
        58284 => {
            body(&mut g, A);
            body(&mut g, B);
            for p in [A, B] {
                fill(&mut g, p, Zone::Library, 1)
            }
            spell(&mut g, &c.def, A, vec![]);
            assert!(g.battlefield.is_empty());
            assert_eq!((hand(&g, A), hand(&g, B)), (0, 0))
        }
        _ => unreachable!(),
    }
}
fn shaun(c: &Case) {
    let mut g = game();
    let mut dm = Picks::default();
    match c.id {
        58291 | 58293 => {
            let s = place(&mut g, A, &c.def);
            let x = body(&mut g, B);
            let key = g.object(x).unwrap().stable_id;
            attach(&mut g, s, x);
            fill(&mut g, B, Zone::Library, 4);
            fund(&mut g, "3uu");
            do_action(&mut g, s, &mut dm);
            if c.id == 58293 {
                leave(&mut g, s)
            }
            resolve(&mut g, true);
            let z = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(g.player(B).unwrap().library[2], z);
            if c.id == 58291 {
                assert!(g.battlefield.contains(&s));
                sba(&mut g);
                assert_eq!(g.player(A).unwrap().graveyard.len(), 1)
            }
        }
        58300 => {
            let x = place(&mut g, A, &named("Forest"));
            let s = g.create_object_from_definition(&c.def, A, Zone::Hand);
            fund(&mut g, "2");
            dm.ts = vec![Target::Object(x)];
            do_action(&mut g, s, &mut dm);
            resolve(&mut g, true);
            let z = g.exile[0];
            g.move_object_by_effect(z, Zone::Hand).unwrap();
            let mana = compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .filter(|a| matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==x))
                .collect::<Vec<_>>();
            assert_eq!(mana.len(), 2);
            let LegalAction::ActivateManaAbility { ability_index, .. } = mana[1].clone() else {
                unreachable!()
            };
            ironsmith::special_actions::perform_activate_mana_ability(
                &mut g,
                A,
                x,
                ability_index,
                &mut First,
            )
            .unwrap();
            let pool = &g.player(A).unwrap().mana_pool;
            assert_eq!(pool.white + pool.blue + pool.black, 1)
        }
        58328 => {
            let s = place(&mut g, A, &c.def);
            fill(&mut g, A, Zone::Library, 4);
            let x = g.create_object_from_definition(&named("Sol Ring"), A, Zone::Hand);
            do_action(&mut g, x, &mut dm);
            assert!(g.is_tapped(s));
            assert_eq!(g.player(A).unwrap().library.len(), 4);
            pend(&mut g, &mut dm);
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 2);
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g, true);
            assert_eq!(g.battlefield.len(), 2)
        }
        58329 | 58335 | 58336 => {
            let mut g = table();
            let s = place(&mut g, A, &c.def);
            let x = place(&mut g, A, &named("Isamaru, Hound of Konda"));
            let w = place(&mut g, A, &named("Beastmaster Ascension"));
            let q = start(&mut g, &[x]);
            assert_eq!(count(&q, w), 1);
            trig(&mut g, q, s, Some(x), 1);
            dm.to_c = true;
            execute(&mut g, &mut dm);
            let y = *g.battlefield.last().unwrap();
            assert_ne!(y, w);
            assert!(g.is_tapped(y));
            assert!(g.current_subtypes(y).unwrap().contains(&Subtype::Synth));
            let a = g
                .combat
                .as_ref()
                .unwrap()
                .attackers
                .iter()
                .find(|a| a.creature == y)
                .unwrap();
            if c.id == 58336 {
                assert_eq!(a.target, At::Player(C))
            }
            assert_eq!(count(&pending(&mut g), w), 0);
            if c.id == 58335 {
                let mut d = unit();
                d.card.is_token = true;
                d.card.subtypes = vec![Subtype::Synth];
                let other = place(&mut g, A, &d);
                let b = place(&mut g, B, &d);
                leave(&mut g, s);
                let q = pending(&mut g);
                trig(&mut g, q, s, None, 1);
                resolve(&mut g, true);
                assert!(!g.battlefield.contains(&other) && !g.battlefield.contains(&y));
                assert!(g.battlefield.contains(&b))
            }
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "shackles" => shackles(c),
        "shadow" => shadow(c),
        "shaman" => shaman(c),
        "shape" => shape(c),
        "shark" => shark(c),
        "shaun" => shaun(c),
        _ => unreachable!(),
    }
}
