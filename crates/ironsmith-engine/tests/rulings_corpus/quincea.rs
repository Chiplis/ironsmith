//! Check individual printed rulings against the stack, current characteristics and zone changes.
use super::myriad::{act, fund};
use super::*;
use Target::{Object as O, Player as P};
use Zone::{Battlefield as BF, Exile, Graveyard as GY, Hand, Library as Lib};
use ironsmith::{
    AbilityKind, AttackTarget as At, AttackerDeclaration, ChooseSpec, ColorSet, CombatState,
    DecisionMaker, Effect, LegalAction, ManaCost, ObjectFilter, StackEntry, StaticAbility as SA,
    Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification, PtSublayer},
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
fn pw(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Walker")
        .card_types(vec![CardType::Planeswalker])
        .loyalty(8)
        .build();
    let x = place(g, p, &d);
    g.add_counters(x, CounterType::Loyalty, 8).unwrap();
    x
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
#[derive(Default)]
struct Pick {
    ts: Vec<Target>,
    skip: bool,
    x: u32,
    modes: bool,
    sonic: bool,
    seen: Vec<PlayerId>,
    select: Option<ObjectId>,
    reveal: bool,
    observed: Vec<ObjectId>,
}
impl Pick {
    fn aim(t: Target) -> Self {
        Self {
            ts: vec![t],
            ..Default::default()
        }
    }
    fn view(&mut self, g: &GameState) {
        if self.reveal {
            assert!(g.static_library_top_visible_during_announcements(A));
            assert!(g.battlefield.iter().any(|&id|g.current_controller(id)==Some(A)&&g.current_has_static_ability_id(id,ironsmith::static_abilities::StaticAbilityId::AllPlayersLookAtYourTopLibraryCard)));
            if let Some(x) = g.player(A).unwrap().library.last() {
                self.observed.push(*x);
            }
        }
    }
}
impl DecisionMaker for Pick {
    fn decide_order(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::OrderContext,
    ) -> Vec<ObjectId> {
        self.view(g);
        First.decide_order(g, c)
    }
    fn decide_boolean(&mut self, g: &GameState, c: &BooleanContext) -> bool {
        self.view(g);
        self.seen.push(c.player);
        !self.skip && c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.view(g);
        self.seen.push(c.player);
        assert!(self.seen.len() < 25);
        if let Some(x) = self.select {
            if c.candidates.iter().any(|o| o.legal && o.id == x) {
                self.select = None;
                return vec![x];
            }
        }
        let n = if self.skip {
            c.min
        } else {
            c.max.unwrap_or(c.candidates.len())
        };
        c.candidates
            .iter()
            .filter(|o| o.legal)
            .take(n)
            .map(|o| o.id)
            .collect()
    }
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        self.x.clamp(c.min, c.max)
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        self.view(g);
        if let Some(id) = self.select
            && let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && (o.object_id == Some(id) || o.description.contains("Witness")))
        {
            self.select = None;
            return vec![o.index];
        }
        if self.modes
            && c.options.len() == 2
            && c.options
                .iter()
                .any(|o| o.description.to_ascii_lowercase().contains("exile"))
        {
            assert_eq!(c.max, 2);
            self.modes = false;
            return vec![0, 1];
        }
        First.decide_options(g, c)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        self.view(g);
        if self.sonic {
            assert_eq!(g.player(A).unwrap().graveyard.len(), 0);
            assert_eq!(c.requirements.len(), 1);
            assert_eq!(c.requirements[0].max_targets, Some(1));
        }
        if self.ts.is_empty() {
            return First.decide_targets(g, c);
        }
        let mut out = vec![];
        for req in &c.requirements {
            let t = self.ts.remove(0);
            assert!(req.legal_targets.contains(&t));
            out.push(t)
        }
        out
    }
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
fn animate(g: &mut GameState, x: ObjectId) {
    change(g, x, Modification::AddCardTypes(vec![CardType::Creature]));
    change(
        g,
        x,
        Modification::SetPowerToughness {
            power: 3.into(),
            toughness: 3.into(),
            sublayer: PtSublayer::Setting,
        },
    );
    assert!(g.object_has_card_type(x, CardType::Creature));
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
fn hit(g: &mut GameState, x: ObjectId, p: PlayerId, n: i32) {
    extra(g, x, Effect::deal_damage(n, ChooseSpec::SpecificPlayer(p)))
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
fn record(g: &mut GameState, p: PlayerId, d: &CardDefinition) -> TriggerQueue {
    let x = g.create_object_from_definition(d, p, Zone::Stack);
    g.push_to_stack(StackEntry::new(x, p));
    let ev = ironsmith::TriggerEvent::new_with_provenance(
        ironsmith::events::SpellCastEvent::from_completed_cast(x, p, Hand, g),
        Default::default(),
    );
    let mut q = TriggerQueue::new();
    q.entries.extend(ironsmith::check_triggers(g, &ev));
    q
}
fn song(c: &Case) {
    match c.id {
        60707 => {
            for chapter in 1..=3 {
                let mut g = game();
                let s = place(&mut g, A, &c.def);
                let x = body(&mut g, A);
                if chapter > 1 {
                    g.add_counters(s, CounterType::Lore, chapter - 1).unwrap();
                    drain(&mut g);
                }
                let mut q = TriggerQueue::new();
                ironsmith::game_loop::add_lore_counters_and_check_chapters(&mut g, s, 1, &mut q)
                    .unwrap();
                try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                check(&mut g, q, s, 1);
                resolve(&mut g, true);
                let y = body(&mut g, A);
                refresh(&mut g);
                for (id, expected) in [(x, true), (y, false)] {
                    if chapter < 3 {
                        assert_eq!(ironsmith::compute_legal_actions(&g,A).unwrap().iter().any(|a|matches!(a,LegalAction::ActivateManaAbility{source,..}if *source==id)),expected);
                    } else {
                        assert_eq!(
                            g.counter_count(id, CounterType::PlusOnePlusOne),
                            u32::from(expected)
                        );
                        for k in [SA::vigilance(), SA::trample(), SA::indestructible()] {
                            assert_eq!(g.object_has_ability(id, &k), expected)
                        }
                    }
                }
            }
        }
        60752 => {
            for tax in [false, true] {
                let mut g = game();
                let id = g.create_object_from_definition(&named("Divination"), A, GY);
                let key = g.object(id).unwrap().stable_id;
                let s = place(&mut g, A, &c.def);
                stage(&mut g, s, false, 0, vec![O(id)]);
                if tax {
                    place(&mut g, B, &named("Thalia, Guardian of Thraben"));
                }
                let x = body(&mut g, A);
                g.tap(s);
                fund(&mut g, "u");
                let mut d = Pick {
                    select: Some(x),
                    ..Default::default()
                };
                play(&mut g, A, id, &mut d);
                assert!(g.is_tapped(x));
                assert_eq!(
                    g.stack[0].object_id,
                    g.find_object_by_stable_id(key).unwrap()
                );
                assert_eq!(
                    g.object(g.stack[0].object_id)
                        .unwrap()
                        .mana_cost_owned()
                        .unwrap()
                        .mana_value(),
                    3
                );
                assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
            }
        }
        60762 | 60763 => {
            let mut g = game();
            let x = card(&mut g, A, Hand);
            let y = resource(&mut g, A, Hand, 2);
            let mut d = Pick {
                sonic: true,
                ..Pick::aim(P(B))
            };
            announce(&mut g, &c.def, "1r", &mut d);
            assert_eq!(g.stack[0].targets, [P(B)]);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            assert!(
                g.player(A).unwrap().hand.contains(&x) ^ g.player(A).unwrap().hand.contains(&y)
            );
            resolve(&mut g, true);
            assert_eq!(life(&g, B), 16);
        }
        60765 => {
            for p in [A, B, C] {
                for yes in [false, true] {
                    let mut g = multi();
                    let s = place(&mut g, A, &c.def);
                    let q = record(&mut g, p, &named(if yes { "Opt" } else { "Dark Ritual" }));
                    check(&mut g, q, s, usize::from(yes));
                    if yes {
                        resolve(&mut g, true);
                    }
                    for seat in [A, B, C] {
                        assert_eq!(life(&g, seat), 20 - i32::from(yes && seat == p));
                    }
                }
            }
        }
        60796 | 60797 | 60800 => {
            let mut g = game();
            let s = place(&mut g, A, &c.def);
            let x = body(&mut g, A);
            fund(&mut g, "6");
            assert!(at(&g, A, s).is_none());
            let both = c.id == 60796;
            let e = StackEntry::ability(
                x,
                A,
                vec![Effect::sacrifice(
                    ObjectFilter::permanent(),
                    if both { 2 } else { 1 },
                )],
            );
            g.push_to_stack(e);
            pop(
                &mut g,
                &mut Pick {
                    select: if both { None } else { Some(x) },
                    ..Default::default()
                },
            );
            assert!(!g.battlefield.contains(&x));
            assert_eq!(g.battlefield.contains(&s), !both);
            let q = drain(&mut g);
            assert_eq!(q.entries.len(), 1);
            check(&mut g, q, s, 1);
            resolve(&mut g, true);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 3);
            assert_eq!(g.battlefield.len(), if both { 1 } else { 2 });
        }
        60801 | 60802 => {
            use ironsmith_core::CoinFace::{Heads, Tails};
            for win in [false, true] {
                let mut g = game();
                let s = place(&mut g, A, &c.def);
                fill(&mut g, 3);
                let e = entry(&g, s, true, 0, vec![]);
                g.push_to_stack(e);
                if c.id == 60802 {
                    change(&mut g, s, Modification::ChangeController(B));
                    assert_eq!(g.current_controller(s), Some(B));
                }
                g.force_next_coin_flip(if win { Heads } else { Tails });
                resolve(&mut g, true);
                assert_eq!(hand(&g, A), if win { 3 } else { 0 });
                assert_eq!(g.battlefield.contains(&s), !win || c.id == 60802);
            }
        }
        _ => unreachable!(),
    }
}
fn sorin(c: &Case) {
    for flag in [false, true] {
        let mut g = multi();
        let s = place(&mut g, A, &c.def);
        g.add_counters(s, CounterType::Loyalty, 9).unwrap();
        match c.id {
            60862 => {
                let v = typed(&mut g, A, Subtype::Vampire);
                let t = body(&mut g, B);
                stage(&mut g, s, true, 1, vec![]);
                assert!(!g.battlefield.contains(&v));
                let q = drain(&mut g);
                if g.stack.is_empty() {
                    watch(&mut g, q, s, 1, &mut Pick::aim(O(t)));
                }
                assert_eq!(g.stack[0].targets, [O(t)]);
                if !flag {
                    kill(&mut g, t);
                }
                resolve(&mut g, true);
                assert_eq!(life(&g, A), if flag { 23 } else { 20 });
                if flag {
                    assert_eq!(g.damage_on(t), 3);
                }
            }
            60863 => {
                let t = body(&mut g, A);
                for _ in 0..if flag { 2 } else { 1 } {
                    stage(&mut g, s, true, 0, vec![O(t)]);
                }
                for a in [SA::lifelink(), SA::deathtouch()] {
                    assert!(g.object_has_ability(t, &a));
                }
                let victim = body(&mut g, B);
                extra(
                    &mut g,
                    t,
                    Effect::deal_damage(1, ChooseSpec::SpecificObject(victim)),
                );
                ironsmith::apply_state_based_actions(&mut g).unwrap();
                assert!(!g.battlefield.contains(&victim));
                assert_eq!(life(&g, A), 21);
            }
            60865 => {
                animate(&mut g, s);
                let key = g.object(s).unwrap().stable_id;
                let e = entry(&g, s, true, 2, vec![O(s)]);
                g.push_to_stack(e);
                if !flag {
                    kill(&mut g, s);
                }
                resolve(&mut g, true);
                let new = g.find_object_by_stable_id(key).unwrap();
                assert_ne!(new, s);
                assert_eq!(g.battlefield.contains(&new), flag);
                if flag {
                    assert_eq!(g.current_controller(new), Some(A));
                }
            }
            60867 => {
                let x = body(&mut g, A);
                let y = body(&mut g, B);
                let n = if flag { 2 } else { 1 };
                for _ in 0..n {
                    stage(&mut g, s, true, 1, vec![])
                }
                assert_eq!(g.command_zone.len(), n);
                assert_eq!(g.current_power(x), Some(3 + n as i32));
                assert_eq!(g.current_power(y), Some(3));
            }
            60870 => {
                stage(&mut g, s, true, 2, vec![]);
                let emblem = g.command_zone[0];
                let t = body(&mut g, B);
                let a = body(&mut g, C);
                let q = step(&mut g, B, Step::Upkeep);
                check(&mut g, q, emblem, 1);
                if !flag {
                    g.move_object_by_effect(t, Exile).unwrap();
                }
                resolve(&mut g, true);
                assert_eq!(g.player(B).unwrap().graveyard.len(), usize::from(flag));
                assert!(g.battlefield.contains(&a));
            }
            60872 => {
                let v = typed(&mut g, A, Subtype::Vampire);
                let x = body(&mut g, B);
                stage(&mut g, s, true, 2, vec![]);
                stage(&mut g, v, true, 0, vec![O(x)]);
                assert_eq!(g.current_controller(x), Some(A));
                if flag {
                    kill(&mut g, s);
                    kill(&mut g, v);
                }
                g.turn.phase = Phase::Ending;
                g.turn.step = Some(Step::Cleanup);
                ironsmith::turn::execute_cleanup_step(&mut g);
                refresh(&mut g);
                assert_eq!(g.current_controller(x), Some(A));
                assert!(g.leave_game(A).unwrap());
                refresh(&mut g);
                assert_eq!(g.current_controller(x), Some(B));
            }
            _ => unreachable!(),
        }
    }
}
fn echo(c: &Case) {
    for flag in [false, true] {
        let mut g = multi();
        match c.id {
            60883 => {
                let s = place(&mut g, A, &c.def);
                let x = body(&mut g, A);
                let y = body(&mut g, A);
                body(&mut g, B);
                body(&mut g, B);
                let src = g.new_object_id();
                g.push_to_stack(StackEntry::ability(
                    src,
                    A,
                    vec![Effect::sacrifice(
                        ObjectFilter::permanent(),
                        if flag { 3 } else { 2 },
                    )],
                ));
                resolve(&mut g, true);
                assert!(!g.battlefield.contains(&s));
                let n = if flag { 2 } else { 1 };
                assert_eq!(
                    [x, y]
                        .iter()
                        .filter(|id| !g.battlefield.contains(id))
                        .count(),
                    n
                );
                let q = drain(&mut g);
                check(&mut g, q, s, n);
                for _ in 0..n {
                    resolve(&mut g, true)
                }
                assert_eq!(g.exile.len(), n);
            }
            60886 => {
                let mut d = Pick {
                    x: 3,
                    ..Pick::aim(P(B))
                };
                announce(&mut g, &c.def, if flag { "2bbbb" } else { "2bbrr" }, &mut d);
                assert_eq!(g.stack[0].x_value, Some(3));
                resolve(&mut g, true);
                assert_eq!(life(&g, B), 17);
                assert_eq!(life(&g, A), if flag { 23 } else { 21 });
            }
            60887 => {
                let s = place(&mut g, A, &c.def);
                let x = body(&mut g, B);
                extra(
                    &mut g,
                    s,
                    Effect::deal_damage(1, ChooseSpec::SpecificObject(x)),
                );
                assert_eq!(g.damage_on(x), 1);
                if !flag {
                    assert!(g.set_face_down(s));
                    refresh(&mut g);
                }
                let key = g.object(x).unwrap().stable_id;
                kill(&mut g, x);
                let q = drain(&mut g);
                check(&mut g, q, s, usize::from(flag));
                if flag {
                    resolve(&mut g, true);
                    let y = g.find_object_by_stable_id(key).unwrap();
                    assert!(g.battlefield.contains(&y));
                    assert_eq!(g.current_controller(y), Some(A));
                }
            }
            _ => {
                let s = place(&mut g, A, &c.def);
                g.add_counters(s, CounterType::Echo, 3).unwrap();
                let dmg = body(&mut g, C);
                let second = if c.id == 60893 {
                    let y = place(&mut g, A, &c.def);
                    g.add_counters(y, CounterType::Echo, 3).unwrap();
                    Some(y)
                } else {
                    None
                };
                let p = if flag { C } else { B };
                let mut q = step(&mut g, A, Step::Upkeep);
                let mut d = Pick {
                    ts: vec![P(p); 1 + usize::from(second.is_some())],
                    ..Default::default()
                };
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut d).unwrap();
                assert_eq!(g.stack.len(), 1 + usize::from(second.is_some()));
                if c.id == 60894 {
                    hit(&mut g, dmg, A, 1);
                    assert_eq!(life(&g, A), 19);
                    assert_eq!(g.counter_count(s, CounterType::Echo), 3);
                }
                for _ in 0..g.stack.len() {
                    assert_eq!(g.stack.last().unwrap().targets, [P(p)]);
                    d.skip = !flag && second.is_some() && g.stack.len() == 2;
                    pop(&mut g, &mut d);
                }
                assert!(d.seen.contains(&p));
                let before = life(&g, A);
                hit(&mut g, dmg, A, 2);
                assert_eq!(life(&g, A), before);
                if let Some(y) = second {
                    let mut counters = [s, y].map(|z| g.counter_count(z, CounterType::Echo));
                    counters.sort();
                    assert_eq!(counters, [1, 3]);
                } else {
                    assert_eq!(g.counter_count(s, CounterType::Echo), 1);
                    hit(&mut g, dmg, A, 1);
                    assert_eq!(g.counter_count(s, CounterType::Echo), 0);
                    hit(&mut g, dmg, A, 4);
                    assert_eq!(life(&g, A), before);
                }
            }
        }
    }
}
fn soul(c: &Case) {
    for flag in [false, true] {
        let mut g = multi();
        match c.id {
            60897 | 60898 => {
                let x = typed(
                    &mut g,
                    A,
                    if flag {
                        Subtype::Thrull
                    } else {
                        Subtype::Knight
                    },
                );
                let y = body(&mut g, A);
                let mut d = unit();
                d.abilities
                    .push(ironsmith::Ability::static_ability(SA::protection(
                        ironsmith::ability::ProtectionFrom::Color(ColorSet::BLACK),
                    )));
                let t = g.create_object_from_definition(&d, A, GY);
                let key = g.object(t).unwrap().stable_id;
                announce(
                    &mut g,
                    &c.def,
                    "bb",
                    &mut Pick {
                        select: Some(x),
                        ..Pick::aim(O(t))
                    },
                );
                assert_eq!(g.exile.len(), 1);
                assert!(g.battlefield.contains(&y));
                resolve(&mut g, true);
                let z = g.find_object_by_stable_id(key).unwrap();
                assert!(g.battlefield.contains(&z));
                assert_eq!(
                    g.counter_count(z, CounterType::PlusTwoPlusTwo),
                    u32::from(flag)
                );
            }
            60899 => {
                let x = g.create_object_from_definition(&named("Kavu Titan"), A, Hand);
                let s = enter(&mut g, A, &c.def);
                let q = drain(&mut g);
                check(&mut g, q, s, 1);
                pop(
                    &mut g,
                    &mut Pick {
                        select: Some(x),
                        ..Default::default()
                    },
                );
                assert_eq!(g.exile.len(), 1);
                fund(&mut g, if flag { "4g" } else { "2" });
                play(&mut g, A, s, &mut Pick::default());
                resolve(&mut g, true);
                let t = *g.battlefield.iter().find(|&&x| x != s).unwrap();
                assert!(!g.object(t).unwrap().optional_costs_paid.was_kicked());
                assert_eq!(g.current_power(t), Some(2));
                assert_eq!(
                    g.player(A).unwrap().mana_pool.total(),
                    if flag { 3 } else { 0 }
                );
            }
            60909 | 60915 | 60916 => {
                let x = body(&mut g, B);
                let s = place(&mut g, A, &c.def);
                assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
                refresh(&mut g);
                if c.id == 60909 {
                    let y = if flag { x } else { body(&mut g, B) };
                    extra(
                        &mut g,
                        x,
                        Effect::deal_damage(1, ChooseSpec::SpecificObject(y)),
                    );
                    let q = drain(&mut g);
                    let n = if flag { 2 } else { 1 };
                    check(&mut g, q, s, n);
                    for _ in 0..n {
                        resolve(&mut g, true)
                    }
                    assert_eq!(life(&g, A), 20 + n as i32);
                } else {
                    assert_eq!(g.current_controller(x), Some(A));
                    fill(&mut g, 2);
                    let p = if flag { B } else { C };
                    for _ in 0..2 {
                        card(&mut g, p, Hand);
                        card(&mut g, A, Hand);
                    }
                    assert!(at(&g, A, s).is_none());
                    play(&mut g, p, s, &mut Pick::default());
                    assert_eq!(hand(&g, p), 0);
                    if c.id == 60916 {
                        g.move_object_by_effect(s, Exile).unwrap();
                    }
                    resolve(&mut g, true);
                    assert_eq!(hand(&g, A), 4);
                    assert!(!g.battlefield.contains(&s));
                    assert_eq!(g.current_controller(x), Some(B));
                }
            }
            60912 => {
                let s = place(&mut g, A, &c.def);
                if flag {
                    animate(&mut g, s);
                }
                fund(&mut g, "1");
                kill(&mut g, s);
                let q = drain(&mut g);
                check(&mut g, q, s, usize::from(flag));
                if flag {
                    resolve(&mut g, true);
                }
                assert_eq!(life(&g, A), 20 + i32::from(flag));
            }
            60919 => {
                let x = body(&mut g, B);
                announce(&mut g, &c.def, "1b", &mut Pick::aim(O(x)));
                if flag {
                    announce(&mut g, &named("Dark Ritual"), "b", &mut Pick::default());
                    resolve(&mut g, true);
                }
                resolve(&mut g, true);
                assert!(!g.battlefield.contains(&x));
                assert_eq!(life(&g, B), if flag { 17 } else { 20 });
            }
            60922 => {
                let s = place(&mut g, A, &c.def);
                let x = body(&mut g, B);
                stage(&mut g, s, true, 0, vec![O(x)]);
                assert!(g.object_has_card_type(x, CardType::Enchantment));
                let d = named(if flag { "Ornithopter" } else { "Dark Ritual" });
                announce(
                    &mut g,
                    &d,
                    if flag { "" } else { "b" },
                    &mut Pick::default(),
                );
                for _ in 0..3 {
                    if g.stack.len() < 2 {
                        break;
                    }
                    resolve(&mut g, true)
                }
                assert_eq!(g.object_has_card_type(x, CardType::Creature), flag);
            }
            60923 => {
                let x = if flag { pw(&mut g, B) } else { body(&mut g, B) };
                let n = g.counter_count(x, CounterType::Loyalty);
                assert!(!g.object_has_ability(x, &SA::indestructible()));
                announce(&mut g, &c.def, "2r", &mut Pick::aim(O(x)));
                resolve(&mut g, true);
                if flag {
                    assert_eq!(g.counter_count(x, CounterType::Loyalty), n - 5);
                } else {
                    assert_eq!(g.damage_on(x), 5);
                }
            }
            _ => unreachable!(),
        }
    }
}
fn spirit(c: &Case) {
    for flag in [false, true] {
        let mut g = multi();
        match c.id {
            60933 => {
                let cards = subject(
                    &json!({"route":"delver-of-secrets-insectile-aberration","faces":["Delver of Secrets","Insectile Aberration"]}),
                );
                for d in &cards {
                    g.register_linked_face_definition(d);
                }
                let x = g.create_object_from_definition(&cards[0], A, GY);
                let s = place(&mut g, A, &c.def);
                fund(&mut g, "5");
                play(&mut g, A, s, &mut Pick::aim(O(x)));
                resolve(&mut g, true);
                let find = |t: Subtype| {
                    *g.battlefield
                        .iter()
                        .find(|&&x| g.current_has_subtype(x, t))
                        .unwrap()
                };
                let z = find(Subtype::Zombie);
                let t = find(Subtype::Spirit);
                assert_ne!(t, z);
                if flag {
                    assert!(g.transform_permanent(t).unwrap());
                    assert!(!g.transform_permanent(z).unwrap());
                    refresh(&mut g);
                    assert!(g.current_has_subtype(t, Subtype::Insect));
                }
                assert!(g.current_has_subtype(t, Subtype::Spirit));
                assert!(g.object_has_ability(t, &SA::flying()));
                assert_eq!(
                    (g.current_power(t), g.current_toughness(t)),
                    (Some(1), Some(1))
                );
            }
            60938 => {
                let s = place(&mut g, A, &c.def);
                let w = pw(&mut g, A);
                let x = body(&mut g, B);
                g.turn.active_player = B;
                g.turn.priority_player = Some(B);
                attack(&mut g, &[(x, At::Planeswalker(w))]).unwrap();
                fund(&mut g, "w");
                play(&mut g, A, s, &mut Pick::aim(O(x)));
                if !flag {
                    kill(&mut g, w);
                }
                resolve(&mut g, true);
                assert_eq!(g.battlefield.contains(&x), !flag);
                assert_eq!(g.exile.len(), usize::from(flag));
            }
            60940 => {
                let x = body(&mut g, B);
                let s = enter(&mut g, A, &c.def);
                let q = drain(&mut g);
                check(&mut g, q, s, 1);
                if !flag {
                    kill(&mut g, x);
                }
                resolve(&mut g, true);
                assert_eq!(g.counter_count(s, CounterType::MinusOneMinusOne), 1);
                if flag {
                    assert_eq!(g.counter_count(x, CounterType::MinusOneMinusOne), 1);
                }
            }
            60947 => {
                let a = card(&mut g, A, GY);
                let b = card(&mut g, A, GY);
                let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.push_to_stack(
                    StackEntry::new(id, A)
                        .with_x(2)
                        .with_targets(vec![O(a), O(b)]),
                );
                for p in [A, B, C] {
                    g.player_mut(p).unwrap().mana_pool.colorless = 2;
                }
                struct PayLast(bool, Vec<PlayerId>);
                impl DecisionMaker for PayLast {
                    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                        self.1.push(c.player);
                        self.0 && c.player == C && c.can_accept
                    }
                }
                let mut d = PayLast(flag, vec![]);
                resolve_stack_entry_with(&mut g, &mut d)
                    .unwrap()
                    .expect_complete();
                assert_eq!(d.1, [A, B, C]);
                assert_eq!(hand(&g, A), if flag { 0 } else { 2 });
                assert_eq!(
                    g.player(C).unwrap().mana_pool.total(),
                    if flag { 0 } else { 2 }
                );
            }
            60967 => {
                let mut d = unit();
                if flag {
                    d.card.mana_cost = Some(ManaCost::from_generic(3));
                }
                let x = g.create_token_object_from_definition(&d, B, BF);
                let s = place(&mut g, A, &c.def);
                assert!(g.attach_object_to_target(s, AttachmentTarget::Object(x)));
                g.player_mut(B).unwrap().mana_pool.colorless = 3;
                let q = step(&mut g, B, Step::Upkeep);
                check(&mut g, q, s, 1);
                resolve(&mut g, true);
                assert!(g.battlefield.contains(&x));
                assert_eq!(
                    g.player(B).unwrap().mana_pool.total(),
                    if flag { 0 } else { 3 }
                );
            }
            60968 | 60969 => {
                let types = if flag {
                    vec![CardType::Artifact, CardType::Enchantment]
                } else {
                    vec![CardType::Artifact]
                };
                let d = CardDefinitionBuilder::new(CardId::new(), "Relic")
                    .card_types(types)
                    .build();
                let a = place(&mut g, A, &d);
                if !flag {
                    place(&mut g, A, &named("Glorious Anthem"));
                }
                let x = body(&mut g, B);
                let y = card(&mut g, A, GY);
                let mut dm = Pick {
                    modes: true,
                    ts: vec![O(x), O(y)],
                    ..Default::default()
                };
                announce(&mut g, &c.def, "1bb", &mut dm);
                assert_eq!(
                    g.stack[0].chosen_modes.as_deref(),
                    Some([0usize, 1].as_slice())
                );
                kill(&mut g, a);
                resolve(&mut g, true);
                assert!(!g.battlefield.contains(&x));
                assert_eq!(g.exile.len(), 1);
                assert_eq!(hand(&g, A), 1);
            }
            60971 | 60972 => {
                let x = body(&mut g, B);
                let y = body(&mut g, C);
                let s = place(&mut g, A, &c.def);
                let mut e = entry(&g, s, false, 0, vec![O(x), O(y)]);
                let p = g
                    .current_abilities(s)
                    .unwrap()
                    .into_iter()
                    .find_map(|a| {
                        if let AbilityKind::Triggered(t) = a.kind {
                            Some(t.effects)
                        } else {
                            None
                        }
                    })
                    .unwrap();
                let reqs =
                    ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                        &g,
                        &p,
                        A,
                        Some(s),
                        None,
                    );
                e.target_assignments =
                    ironsmith::game_loop::build_target_assignments(&reqs, &e.targets, 0)
                        .expect("two nonland targets");
                g.push_to_stack(e);
                if flag {
                    g.add_counters(x, CounterType::Shield, 1).unwrap();
                } else {
                    kill(&mut g, x);
                }
                resolve(&mut g, true);
                assert_eq!(g.battlefield.contains(&x), flag);
                assert_eq!(count(&g, B, Subtype::Angel), usize::from(flag));
                assert!(!g.battlefield.contains(&y));
                assert_eq!(count(&g, C, Subtype::Angel), 1);
            }
            60995 => {
                let boar = place(&mut g, A, &named("Ilharg, the Raze-Boar"));
                let x = g.create_object_from_definition(&c.def, A, Hand);
                let key = g.object(x).unwrap().stable_id;
                g.create_object_from_definition(&named("Forest"), B, GY);
                let q = attack(&mut g, &[(boar, At::Player(B))]).unwrap();
                check(&mut g, q, boar, 1);
                pop(
                    &mut g,
                    &mut Pick {
                        select: Some(x),
                        ..Default::default()
                    },
                );
                let y = g.find_object_by_stable_id(key).unwrap();
                assert!(ironsmith::combat_state::is_attacking(
                    g.combat.as_ref().unwrap(),
                    y
                ));
                let q = drain(&mut g);
                check(&mut g, q, y, 1);
                resolve(&mut g, flag);
                assert_eq!(count(&g, A, Subtype::Forest), usize::from(flag));
            }
            _ => unreachable!(),
        }
    }
}
fn battle(c: &Case) {
    for flag in [false, true] {
        let mut g = multi();
        match c.id {
            61020 | 61022 => {
                let s = place(&mut g, A, &c.def);
                let x = body(&mut g, B);
                let before = flag;
                if before {
                    g.add_counters(x, CounterType::PlusOnePlusOne, 1).unwrap();
                }
                g.turn.active_player = B;
                g.turn.priority_player = Some(B);
                let q = attack(&mut g, &[(x, At::Player(C))]).unwrap();
                if !before {
                    g.add_counters(x, CounterType::PlusOnePlusOne, 1).unwrap();
                }
                check(&mut g, q, s, usize::from(before));
                if before {
                    resolve(&mut g, true);
                }
                assert_eq!(g.object_has_ability(x, &SA::deathtouch()), before);
            }
            61023 => {
                let s = place(&mut g, A, &c.def);
                let x = body(&mut g, A);
                let q = record(
                    &mut g,
                    A,
                    &named(if flag { "Sol Ring" } else { "Ornithopter" }),
                );
                check(&mut g, q, s, usize::from(flag));
                if flag {
                    resolve(&mut g, true);
                }
                assert_eq!(g.current_power(x), Some(3 + i32::from(flag)));
            }
            61039 => {
                let s = place(&mut g, A, &c.def);
                let t = body(&mut g, A);
                for i in 1..=6 {
                    let target = if flag && i == 1 { body(&mut g, A) } else { t };
                    let e = entry(&g, s, true, 0, vec![O(target)]);
                    g.push_to_stack(e);
                    if target != t {
                        kill(&mut g, target);
                    }
                    resolve(&mut g, true);
                    assert_eq!(
                        g.player(A).unwrap().mana_pool.red,
                        if i >= 3 + i32::from(flag) { 4 } else { 0 }
                    );
                }
            }
            61042 => {
                for face in &c.faces {
                    g.register_linked_face_definition(face);
                }
                let s = place(&mut g, A, &c.def);
                g.add_counters(s, CounterType::Omen, 3).unwrap();
                let x = if flag {
                    g.create_token_object_from_definition(&unit(), A, BF)
                } else {
                    body(&mut g, A)
                };
                kill(&mut g, x);
                let q = drain(&mut g);
                check(&mut g, q, s, usize::from(!flag));
                if !flag {
                    resolve(&mut g, true);
                }
                assert_eq!(
                    g.counter_count(s, CounterType::Omen),
                    if flag { 3 } else { 2 }
                );
            }
            61049 => {
                if flag {
                    place(&mut g, A, &named("Courser of Kruphix"));
                }
                let x = body(&mut g, C);
                for n in [1, 2, 3] {
                    resource(&mut g, A, Lib, n);
                }
                let second = g
                    .player(A)
                    .unwrap()
                    .library
                    .iter()
                    .rev()
                    .nth(1)
                    .copied()
                    .unwrap();
                cast(&mut g, &c.def, vec![P(B), P(C), O(x)]);
                let mut d = Pick {
                    reveal: flag,
                    ..Default::default()
                };
                pop(&mut g, &mut d);
                assert_eq!(g.exile.len(), 3);
                assert_eq!(life(&g, B), 17);
                assert_eq!(20 - life(&g, C) + g.damage_on(x) as i32, 3);
                if flag {
                    assert!(
                        d.observed.contains(&second),
                        "next library card visible before choosing between remaining targets"
                    );
                }
            }
            61053 | 61054 => {
                let s = place(&mut g, A, &c.def);
                stage(&mut g, s, true, 0, vec![]);
                fill(&mut g, 4);
                let (name, mana) = if flag && c.id == 61053 {
                    ("Temporal Trespass", "8uuu")
                } else {
                    ("Opt", "u")
                };
                let id = announce(&mut g, &named(name), mana, &mut Pick::default());
                let key = g.object(id).unwrap().stable_id;
                if flag && c.id == 61054 {
                    let x = body(&mut g, B);
                    extra(&mut g, x, Effect::counter(ChooseSpec::SpecificObject(id)));
                } else {
                    resolve(&mut g, true);
                }
                let y = g.find_object_by_stable_id(key).unwrap();
                assert_eq!(
                    g.object(y).unwrap().zone,
                    if !flag {
                        Hand
                    } else if c.id == 61053 {
                        Exile
                    } else {
                        GY
                    }
                );
                let next = announce(&mut g, &named("Opt"), "u", &mut Pick::default());
                let next_key = g.object(next).unwrap().stable_id;
                resolve(&mut g, true);
                assert_eq!(
                    g.object(g.find_object_by_stable_id(next_key).unwrap())
                        .unwrap()
                        .zone,
                    GY
                );
            }
            _ => unreachable!(),
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "song" => song(c),
        "sorin" => sorin(c),
        "echo" => echo(c),
        "soul" => soul(c),
        "spirit" => spirit(c),
        "battle" => battle(c),
        _ => unreachable!(),
    }
}
