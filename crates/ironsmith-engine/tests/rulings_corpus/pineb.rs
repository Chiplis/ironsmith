//! Individual control and timing scenarios from Semester’s End through Severed Strands.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget as At, AttackerDeclaration, CombatState, DecisionMaker, StackEntry,
    StaticAbility as S, Step, Target, TriggerQueue, Until,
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
    decisions::context::{CountersContext, DistributeContext, SelectOptionsContext},
};
#[derive(Default)]
struct Picks {
    prefer: Option<ObjectId>,
    ts: Vec<Target>,
    to_c: bool,
    types: Vec<String>,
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
        c.can_accept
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
    fn decide_counters(&mut self, _: &GameState, _: &CountersContext) -> Vec<(CounterType, u32)> {
        vec![(CounterType::Stun, 1)]
    }
    fn decide_number(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::NumberContext,
    ) -> u32 {
        c.max
    }
    fn decide_distribute(&mut self, _: &GameState, c: &DistributeContext) -> Vec<(Target, u32)> {
        if self.ts.is_empty() {
            return c.targets.iter().map(|v| (v.target.clone(), 1)).collect();
        }
        self.ts.iter().cloned().zip([1, 2]).collect()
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
        if c.options
            .iter()
            .any(|o| o.description.eq_ignore_ascii_case("instant"))
        {
            self.types = c
                .options
                .iter()
                .filter(|o| o.legal)
                .map(|o| o.description.to_lowercase())
                .collect();
            return vec![
                c.options
                    .iter()
                    .find(|o| o.description.eq_ignore_ascii_case("instant"))
                    .unwrap()
                    .index,
            ];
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
fn token(g: &mut GameState, p: PlayerId) -> ObjectId {
    let mut d = unit();
    d.card.is_token = true;
    place(g, p, &d)
}
fn sengir(c: &Case) {
    let mut g = game();
    let mut dm = Picks::default();
    match c.id {
        57566 => {
            let a = place(&mut g, A, &named("Bonesplitter"));
            change(&mut g, a, Modification::AddCardTypes(vec![T::Creature]));
            set(&mut g, a, 2, 2);
            let x = body(&mut g, A);
            spell(
                &mut g,
                &c.def,
                A,
                vec![Target::Object(a), Target::Object(x)],
            );
            assert_eq!(g.exile.len(), 2);
            let q = step(&mut g, false);
            push(&mut g, q, &mut dm);
            resolve_all(&mut g);
            assert_eq!(g.battlefield.len(), 2);
            for &z in &g.battlefield {
                assert_eq!(
                    g.counter_count(z, PLUS),
                    u32::from(g.object(z).unwrap().name == "Witness")
                )
            }
        }
        57587 | 57588 => {
            let s = place(&mut g, A, &c.def);
            let mut x = s;
            if c.id == 57588 {
                dm.prefer = Some(s);
                cast(&mut g, &named("Clone"));
                execute(&mut g, &mut dm);
                x = *g.battlefield.last().unwrap();
                assert_ne!(x, s);
                assert_eq!(g.current_name(x).as_deref(), Some(c.name.as_str()))
            }
            fund(&mut g, "2bb");
            do_action(&mut g, x, &mut dm);
            resolve(&mut g, true);
            let bat = *g.battlefield.last().unwrap();
            assert!(g.current_has_subtype(bat, ironsmith::Subtype::Bat));
            if c.id == 57587 {
                let other = g.create_object_from_definition(&c.def, B, Zone::Exile);
                dm.prefer = Some(other)
            }
            do_action(&mut g, bat, &mut dm);
            execute(&mut g, &mut dm);
            assert_eq!(g.battlefield.len(), 1);
            if c.id == 57587 {
                assert_eq!(g.current_controller(g.battlefield[0]), Some(B))
            } else {
                assert_eq!(g.battlefield[0], s);
                assert!(
                    g.exile
                        .iter()
                        .any(|&i| g.object(i).unwrap().name == "Clone")
                )
            }
        }
        57589 => {
            let s = place(&mut g, A, &c.def);
            let x = body(&mut g, B);
            let q = deal(&mut g, s, ChooseSpec::SpecificObject(x), 1);
            assert_eq!(count(&q, s), 0);
            spell(&mut g, &named("Murder"), A, vec![Target::Object(x)]);
            let q = pending(&mut g);
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
            assert_eq!(g.counter_count(s, PLUS), 1)
        }
        57596 | 57599 => {
            for poison in [false, true] {
                let mut g = table();
                let s = place(&mut g, A, &c.def);
                if poison {
                    g.add_player_counters_with_source(B, CounterType::Poison, 10, None, None)
                        .unwrap();
                } else {
                    g.push_to_stack(StackEntry::ability(
                        s,
                        A,
                        vec![Effect::deal_damage(20, ChooseSpec::SpecificPlayer(B))],
                    ));
                    resolve(&mut g, true);
                    assert_eq!(life(&g, B), 0);
                }
                if c.id == 57596 {
                    g.player_mut(A).unwrap().life = 0
                }
                ironsmith::rules::state_based::apply_state_based_actions_with(&mut g, &mut First)
                    .unwrap();
                assert!(g.player(B).unwrap().has_lost);
                if c.id == 57596 {
                    assert!(g.player(A).unwrap().has_lost);
                    assert_eq!(life(&g, A), 0)
                } else {
                    let q = pending(&mut g);
                    trig(&mut g, q, s, None, 1);
                    resolve(&mut g, true);
                    assert_eq!(life(&g, A), 40)
                }
            }
        }
        57609 | 57610 => {
            let s = place(&mut g, A, &c.def);
            let x = body(&mut g, B);
            let y = body(&mut g, B);
            let z = body(&mut g, if c.id == 57610 { A } else { B });
            for o in [x, y, z] {
                g.add_counters(o, CounterType::Stun, 2).unwrap();
            }
            fill(&mut g, A, Zone::Library, 4);
            let q = start(&mut g, &[s]);
            trig(&mut g, q, s, Some(x), 1);
            execute(&mut g, &mut dm);
            assert_eq!(hand(&g, A), 3);
            assert_eq!(
                [x, y, z].map(|v| g.counter_count(v, CounterType::Stun)),
                [2, 1, 1]
            );
        }
        57611 => {
            let s = place(&mut g, A, &c.def);
            let x = body(&mut g, A);
            let b = body(&mut g, B);
            for _ in 0..2 {
                stage(&mut g, s, true, 0, vec![Target::Object(x)])
            }
            start(&mut g, &[x]);
            let q = block(&mut g, &[(b, x)]);
            trig(&mut g, q, x, None, 2);
            resolve_all(&mut g);
            assert_eq!(power(&g, x), 5)
        }
        _ => unreachable!(),
    }
}
fn sentinel(c: &Case) {
    let mut g = game();
    let mut dm = Picks::default();
    match c.id {
        57625 | 57630 => {
            let s = place(&mut g, A, &c.def);
            let x = body(&mut g, A);
            let y = body(&mut g, A);
            place(&mut g, A, &named("Bonesplitter"));
            let q = start(&mut g, &[s, x, y]);
            dm.ts = vec![Target::Player(B)];
            push(&mut g, q, &mut dm);
            assert_eq!(g.stack.len(), 1);
            if c.id == 57625 {
                for o in [s, x, y] {
                    leave(&mut g, o)
                }
            } else {
                place(&mut g, A, &named("Sol Ring"));
            }
            resolve(&mut g, true);
            assert_eq!(life(&g, B), if c.id == 57625 { 19 } else { 18 })
        }
        57633 => {
            place(&mut g, A, &c.def);
            fund(&mut g, "uu");
            fill(&mut g, A, Zone::Library, 5);
            for n in [19, 17] {
                let x = g.create_object_from_definition(&named("Opt"), A, Zone::Hand);
                dm.ts = vec![Target::Player(B)];
                do_action(&mut g, x, &mut dm);
                assert_eq!(g.stack.len(), 2);
                resolve_all(&mut g);
                assert_eq!(life(&g, B), n)
            }
        }
        57638 => {
            cast(&mut g, &c.def);
            execute(&mut g, &mut dm);
            let q = pending(&mut g);
            dm.mode = Some(2);
            dm.ts = vec![Target::Player(B)];
            push(&mut g, q, &mut dm);
            assert_eq!(g.stack.len(), 1);
            fill(&mut g, B, Zone::Graveyard, 1);
            resolve(&mut g, true);
            assert_eq!(g.exile.len(), 1)
        }
        57658 => {
            let x = body(&mut g, A);
            let a = g.create_object_from_definition(&c.def, A, Zone::Hand);
            g.move_object_by_effect(a, Zone::Battlefield).unwrap();
            let y = *g.battlefield.last().unwrap();
            attach(&mut g, y, x);
            assert_eq!(count(&pending(&mut g), y), 0);
            assert!(g.object_has_ability(x, &S::vigilance()));
            assert!(!g.object_has_ability(x, &S::lifelink()))
        }
        57673 => {
            let s = place(&mut g, A, &c.def);
            let q = at_combat(&mut g);
            assert_eq!(count(&q, s), 1);
            g.turn.active_player = B;
            assert_eq!(count(&at_combat(&mut g), s), 0)
        }
        57674..=57676 => {
            for late in [false, true] {
                let mut g = table();
                let x = place(&mut g, A, &named("Isamaru, Hound of Konda"));
                let s = g.create_object_from_definition(
                    &c.def,
                    A,
                    if late { Zone::Hand } else { Zone::Exile },
                );
                let witness = place(&mut g, A, &named("Beastmaster Ascension"));
                let q = start(&mut g, &[x]);
                assert_eq!(count(&q, witness), 1);
                let q = block(&mut g, &[]);
                if late {
                    leave(&mut g, s);
                    assert_eq!(count(&q, s), 0);
                    assert!(pending(&mut g).entries.is_empty());
                } else {
                    trig(&mut g, q, s, None, 1);
                    dm.to_c = true;
                    execute(&mut g, &mut dm);
                    let y = *g.battlefield.last().unwrap();
                    assert_eq!(g.object(y).unwrap().name.as_str(), c.name.as_str());
                    assert_eq!(count(&pending(&mut g), witness), 0);
                    let a = g
                        .combat
                        .as_ref()
                        .unwrap()
                        .attackers
                        .iter()
                        .find(|a| a.creature == y)
                        .unwrap();
                    if c.id == 57676 {
                        assert_eq!(a.target, At::Player(C))
                    }
                }
            }
        }
        57680 => {
            let mut ids = vec![];
            for _ in 0..4 {
                let x = place(&mut g, A, &named("Storm Crow"));
                g.set_summoning_sick(x);
                ids.push(x)
            }
            let s = g.create_object_from_definition(&c.def, A, Zone::Hand);
            fund(&mut g, "w");
            do_action(&mut g, s, &mut dm);
            assert!(ids.into_iter().all(|i| g.is_tapped(i)));
            assert_eq!(g.stack.len(), 1)
        }
        _ => unreachable!(),
    }
}
fn seraph(c: &Case) {
    let mut g = game();
    let mut dm = Picks::default();
    match c.id {
        57698 | 57699 => {
            let mut g = table();
            let x = g.create_object_from_definition(&named("Soul Warden"), B, Zone::Graveyard);
            let y = g.create_object_from_definition(&named("Soul Warden"), C, Zone::Graveyard);
            fill(&mut g, B, Zone::Graveyard, 1);
            cast(&mut g, &c.def);
            execute(&mut g, &mut dm);
            let q = pending(&mut g);
            dm.ts = vec![Target::Object(x), Target::Object(y)];
            push(&mut g, q, &mut dm);
            assert_eq!(g.stack[0].targets.len(), 2);
            resolve(&mut g, true);
            assert_eq!(g.battlefield.len(), 3);
            assert!(
                g.battlefield
                    .iter()
                    .all(|&i| g.current_controller(i) == Some(A))
            );
            let q = pending(&mut g);
            let witnesses = g
                .battlefield
                .iter()
                .copied()
                .filter(|&id| g.object(id).unwrap().name == "Soul Warden")
                .collect::<Vec<_>>();
            assert_eq!(witnesses.len(), 2);
            for x in witnesses {
                assert_eq!(
                    q.entries.iter().filter(|e| e.source == x).count(),
                    1,
                    "each returning Warden sees the other"
                );
            }
        }
        57700 => {
            let s = place(&mut g, A, &c.def);
            fill(&mut g, A, Zone::Library, 4);
            let x = g.create_object_from_definition(&named("Bonesplitter"), A, Zone::Library);
            let key = g.object(x).unwrap().stable_id;
            fund(&mut g, "4");
            let ac = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==s))
                .unwrap();
            act(&mut g, A, ac, &mut dm).unwrap();
            assert!(g.stack[0].targets.is_empty());
            execute(&mut g, &mut dm);
            assert_eq!(
                g.player(A).unwrap().library.last(),
                Some(&g.find_object_by_stable_id(key).unwrap())
            );
            assert_eq!(g.player(A).unwrap().graveyard.len(), 5)
        }
        57707 => {
            for n in 0..3 {
                let mut g = game();
                for f in &c.faces {
                    g.register_linked_face_definition(f);
                }
                let s = place(&mut g, A, &c.faces[0]);
                place(&mut g, A, &named("Isamaru, Hound of Konda"));
                let y = (n > 0).then(|| place(&mut g, A, &named("Ragavan, Nimble Pilferer")));
                let q = at_combat(&mut g);
                trig(&mut g, q, s, None, usize::from(n > 0));
                if n == 1 {
                    leave(&mut g, y.unwrap())
                }
                resolve_all(&mut g);
                assert_eq!(
                    g.object(s).unwrap().name,
                    c.faces[usize::from(n == 2)].card.name
                )
            }
        }
        57715 => {
            let s = place(&mut g, A, &c.def);
            let x = token(&mut g, B);
            let mut q = deal(&mut g, s, ChooseSpec::SpecificObject(x), 4);
            check_and_apply_sbas(&mut g, &mut q).unwrap();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
            let q = step(&mut g, false);
            push(&mut g, q, &mut dm);
            resolve_all(&mut g);
            assert_eq!(g.battlefield.len(), 1);
            assert!(g.player(B).unwrap().graveyard.is_empty())
        }
        57717 => {
            for respond in [false, true] {
                let mut g = game();
                let s = place(&mut g, A, &c.faces[1]);
                let x = body(&mut g, A);
                let p = power(&g, s);
                let t = g.current_toughness(s).unwrap();
                let q = start(&mut g, &[s]);
                trig(&mut g, q, s, None, 1);
                if respond {
                    leave(&mut g, x)
                }
                execute(&mut g, &mut dm);
                assert!(g.stack.is_empty());
                assert!(!g.battlefield.contains(&x));
                assert_eq!(
                    (power(&g, s), g.current_toughness(s).unwrap()),
                    if respond { (p, t) } else { (p + 2, t + 1) }
                )
            }
        }
        57739 | 57741 | 57742 => {
            for removed in 0..if c.id == 57741 { 3 } else { 1 } {
                let mut g = game();
                let x = creature(&mut g, "Attacker", 5, 5);
                g.remove_summoning_sickness(x);
                let s = place(&mut g, B, &c.def);
                if c.id == 57739 {
                    let a = place(&mut g, B, &named("Lightning Talons"));
                    attach(&mut g, a, s)
                }
                let p = power(&g, s);
                start(&mut g, &[x]);
                let q = block(&mut g, &[(s, x)]);
                trig(&mut g, q, s, Some(x), 1);
                if removed == 1 {
                    leave(&mut g, x)
                }
                if removed == 2 {
                    leave(&mut g, s)
                }
                resolve(&mut g, true);
                if removed != 1 {
                    assert_eq!(power(&g, x), if removed == 2 { 5 } else { p })
                }
                if removed != 2 {
                    assert_eq!(
                        power(&g, s),
                        if removed == 1 {
                            p
                        } else if c.id == 57739 {
                            8
                        } else {
                            5
                        }
                    )
                }
            }
        }
        57744 => {
            let x = g.create_object_from_definition(&unit(), A, Zone::Graveyard);
            let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.object_mut(s).unwrap().cast_alternative_method = Some(Box::new(
                ironsmith::alternative_cast::AlternativeCastingMethod::Flashback {
                    total_cost: ironsmith::cost::TotalCost::free(),
                    x_minimum: 0,
                },
            ));
            g.push_to_stack(
                StackEntry::new(s, A)
                    .with_casting_method(
                        ironsmith::alternative_cast::CastingMethod::GrantedFlashback,
                    )
                    .with_targets(vec![Target::Object(x)]),
            );
            resolve(&mut g, true);
            assert_eq!(g.exile.len(), 1);
            assert_eq!(g.object(g.exile[0]).unwrap().name.as_str(), c.name.as_str());
            assert_eq!(g.player(A).unwrap().library.len(), 1)
        }
        _ => unreachable!(),
    }
}
fn serra(c: &Case) {
    let mut g = game();
    let mut dm = Picks::default();
    match c.id {
        57754 => {
            let s = place(&mut g, A, &c.def);
            let x = body(&mut g, B);
            place(&mut g, B, &named("Bonesplitter"));
            let q = step(&mut g, true);
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
            assert_eq!(g.battlefield.len(), 1);
            assert!(g.battlefield.contains(&x))
        }
        57764 | 57765 => {
            let s = place(&mut g, A, &c.def);
            let x = place(&mut g, A, &named("Llanowar Elves"));
            let key = g.object(x).unwrap().stable_id;
            g.move_object_by_effect(x, Zone::Graveyard).unwrap();
            let q = pending(&mut g);
            trig(&mut g, q, s, None, 1);
            let y = g.find_object_by_stable_id(key).unwrap();
            if c.id == 57764 {
                leave(&mut g, y)
            }
            resolve(&mut g, true);
            let z = g.find_object_by_stable_id(key).unwrap();
            assert!(g.exile.contains(&z));
            fund(&mut g, "g");
            do_action(&mut g, s, &mut dm);
            resolve(&mut g, true);
            assert_eq!(action(&g, z).is_some(), c.id == 57765);
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Upkeep);
            assert!(action(&g, z).is_none())
        }
        57777 => {
            let s = g.create_object_from_definition(&c.def, A, Zone::Hand);
            fund(&mut g, "5rr");
            let x = body(&mut g, A);
            let y = body(&mut g, B);
            if let Some(a) = action(&g, s) {
                let mut h = g.clone();
                let mut bad = Picks {
                    ts: [x, y, x].map(Target::Object).to_vec(),
                    ..Default::default()
                };
                let r = act(&mut h, A, a, &mut bad);
                assert!(
                    r.is_err() || h.stack.is_empty(),
                    "cast completed with repeated target"
                );
            }
            let z = body(&mut g, B);
            dm.ts = [x, y, z].map(Target::Object).to_vec();
            do_action(&mut g, s, &mut dm);
            assert_eq!(g.stack.last().unwrap().targets.len(), 3)
        }
        57781 => {
            for before in [28, 29] {
                let mut g = game();
                g.player_mut(A).unwrap().life = before;
                let s = place(&mut g, A, &c.def);
                let x = body(&mut g, B);
                start(&mut g, &[s]);
                block(&mut g, &[(x, s)]);
                damage_step(&mut g, false);
                sba(&mut g);
                assert_eq!(life(&g, A), before + 1);
                assert_eq!(g.battlefield.contains(&s), before == 29)
            }
        }
        57786 => {
            fill(&mut g, A, Zone::Library, 12);
            fill(&mut g, B, Zone::Library, 12);
            g.turn_store.turns_taken.insert(A, 8);
            g.restart_game(A, &[]);
            assert!(g.turns_taken_by(A) < 4);
            let s = g.create_object_from_definition(&c.def, A, Zone::Hand);
            fund(&mut g, "ww");
            g.turn.phase = Phase::FirstMain;
            g.turn.step = None;
            g.turn.priority_player = Some(A);
            for n in 1..=4 {
                g.turn_store.turns_taken.insert(A, n);
                assert_eq!(action(&g, s).is_some(), n == 4)
            }
        }
        57789 => {
            let x = place(&mut g, A, &named("Llanowar Elves"));
            assert!(action(&g, x).is_some());
            let s = place(&mut g, B, &c.def);
            attach(&mut g, s, x);
            assert!(action(&g, x).is_none())
        }
        57802 | 57803 => {
            let x = body(&mut g, A);
            cast(&mut g, &c.def);
            execute(&mut g, &mut dm);
            assert!(g.stack.is_empty());
            assert!(pending(&mut g).entries.is_empty());
            if c.id == 57803 {
                // Other legitimate types include plane, scheme, conspiracy and dungeon.
                for name in [
                    "artifact",
                    "battle",
                    "creature",
                    "enchantment",
                    "instant",
                    "kindred",
                    "land",
                    "planeswalker",
                    "sorcery",
                ] {
                    assert!(dm.types.iter().any(|t| t == name));
                }
                for name in ["basic", "snow", "angel", "aura", "forest"] {
                    assert!(!dm.types.iter().any(|t| t == name));
                }
            }
            let s = *g.battlefield.last().unwrap();
            let src = g.create_object_from_definition(&named("Shock"), B, Zone::Stack);
            g.push_to_stack(StackEntry::new(src, B));
            let control = body(&mut g, B);
            assert!(ironsmith::targeting::can_target_object(&g, control, src, B).is_legal());
            for z in [x, s] {
                assert!(
                    !ironsmith::targeting::can_target_object(&g, z, src, B).is_legal(),
                    "instant cannot target protected creature"
                );
            }
        }
        57807 => {
            let s = place(&mut g, A, &c.def);
            g.add_counters(s, CounterType::Verse, 3).unwrap();
            let x = body(&mut g, A);
            let y = body(&mut g, A);
            let b = body(&mut g, B);
            dm.ts = vec![Target::Object(x), Target::Object(y)];
            do_action(&mut g, s, &mut dm);
            assert!(!g.battlefield.contains(&s));
            assert_eq!(g.stack[0].targets.len(), 2);
            execute(&mut g, &mut dm);
            for z in [x, y] {
                deal(&mut g, b, ChooseSpec::SpecificObject(z), 3);
            }
            assert_eq!((g.damage_on(x), g.damage_on(y)), (2, 1))
        }
        _ => unreachable!(),
    }
}
fn sever(c: &Case) {
    let mut g = game();
    let mut dm = Picks::default();
    match c.id {
        57841 => {
            let s = place(&mut g, A, &c.def);
            assert!(action(&g, s).is_none());
            spell(&mut g, &named("Disenchant"), A, vec![Target::Object(s)]);
            let q = pending(&mut g);
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
            assert!(g.current_has_subtype(g.battlefield[0], ironsmith::Subtype::Servo))
        }
        57876 | 57877 | 57879 | 57880 => {
            let short = matches!(c.id, 57876 | 57879);
            let x = body(&mut g, A);
            let y = token(&mut g, A);
            let z = place(&mut g, A, &named("Bonesplitter"));
            change(&mut g, z, Modification::AddCardTypes(vec![T::Creature]));
            set(&mut g, z, 2, 2);
            for _ in 0..if short { 1 } else { 4 } {
                g.create_object_from_definition(&named("Forest"), A, Zone::Library);
            }
            start(&mut g, &[x, y, z]);
            let s = g.create_object_from_definition(&c.def, B, Zone::Stack);
            g.push_to_stack(StackEntry::new(s, B).with_targets(vec![Target::Player(A)]));
            execute(&mut g, &mut dm);
            sba(&mut g);
            assert_eq!(g.battlefield.len(), if short { 1 } else { 3 });
            assert!(
                g.battlefield
                    .iter()
                    .all(|&i| g.object(i).unwrap().name == "Forest" && g.is_tapped(i))
            )
        }
        57892 => {
            let s = place(&mut g, A, &c.def);
            for n in [
                "Island", "Mountain", "Forest", "Plains", "Swamp", "Tundra", "Savannah",
            ] {
                place(&mut g, A, &named(n));
            }
            fund(&mut g, "6u");
            do_action(&mut g, s, &mut dm);
            resolve(&mut g, true);
            ironsmith::turn::execute_cleanup_step(&mut g);
            g.refresh_continuous_state().unwrap();
            assert_eq!((power(&g, s), g.current_toughness(s)), (7, Some(9)));
            set(&mut g, s, 4, 4);
            assert_eq!(power(&g, s), 4)
        }
        57893 | 57895 => {
            let fs = subject(
                &json!({"route":"village-ironsmith","faces":["Village Ironsmith","Ironfang"]}),
            );
            let x = place(&mut g, A, &fs[0]);
            let y = place(&mut g, B, &fs[0]);
            let z = place(&mut g, B, &fs[1]);
            let h = g.create_object_from_definition(&fs[0], A, Zone::Hand);
            let b = g.create_object_from_definition(&fs[0], B, Zone::Graveyard);
            spell(&mut g, &c.def, A, vec![Target::Object(x)]);
            assert_eq!(g.exile.len(), 2);
            assert!(!g.battlefield.contains(&x) && !g.battlefield.contains(&y));
            assert!(g.battlefield.contains(&z));
            assert!(
                g.player(A).unwrap().hand.contains(&h)
                    && g.player(B).unwrap().graveyard.contains(&b)
            )
        }
        57906 => {
            fill(&mut g, B, Zone::Hand, 1);
            cast(&mut g, &c.def);
            execute(&mut g, &mut dm);
            let s = g.battlefield[0];
            let q = pending(&mut g);
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, false);
            assert_eq!(hand(&g, B), 1);
            leave(&mut g, s);
            let q = pending(&mut g);
            push(&mut g, q, &mut dm);
            resolve_all(&mut g);
            assert!(g.battlefield.is_empty())
        }
        57907 => {
            let x = body(&mut g, A);
            let y = body(&mut g, B);
            grant(&mut g, y, S::indestructible());
            let s = g.create_object_from_definition(&c.def, A, Zone::Hand);
            fund(&mut g, "1b");
            dm.ts = vec![Target::Object(y)];
            dm.prefer = Some(x);
            do_action(&mut g, s, &mut dm);
            assert!(!g.battlefield.contains(&x));
            resolve(&mut g, true);
            assert_eq!(life(&g, A), 24);
            assert!(g.battlefield.contains(&y))
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "sengir" => sengir(c),
        "sentinel" => sentinel(c),
        "seraph" => seraph(c),
        "serra" => serra(c),
        "sever" => sever(c),
        _ => unreachable!(),
    }
}
