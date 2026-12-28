//! Individual control and timing scenarios from Sigarda through Skullsnatcher.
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
    let route = name
        .to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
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
use ironsmith::{LegalAction, decisions::context::SelectOptionsContext};
#[derive(Default)]
struct Picks {
    choose_none: bool,
    ts: Vec<Target>,
    ids: Vec<ObjectId>,
    modes: Vec<usize>,
    views: Vec<(PlayerId, ObjectId)>,
    num: Option<u32>,
    revealed: Vec<String>,
}
impl DecisionMaker for Picks {
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.choose_none {
            assert!(c.requirements.iter().all(|r| r.min_targets == 0));
            return vec![];
        }
        if self.ts.is_empty() {
            First.decide_targets(g, c)
        } else {
            self.ts.clone()
        }
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut v = c
            .candidates
            .iter()
            .filter(|v| v.legal && (self.ids.is_empty() || self.ids.contains(&v.id)))
            .map(|v| v.id)
            .collect::<Vec<_>>();
        v.truncate(c.max.unwrap_or(v.len()));
        v
    }
    fn decide_number(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::NumberContext,
    ) -> u32 {
        self.num.unwrap_or(c.max).clamp(c.min, c.max)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_text(
        &mut self,
        _: &GameState,
        _: &ironsmith::decisions::context::TextInputContext,
    ) -> String {
        "Grizzly Bears".into()
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if !self.modes.is_empty() {
            return self.modes.clone();
        }
        First.decide_options(g, c)
    }
    fn view_cards(
        &mut self,
        g: &GameState,
        p: PlayerId,
        ids: &[ObjectId],
        c: &ironsmith::decisions::context::ViewCardsContext,
    ) {
        if c.public {
            for &id in ids {
                self.views.push((p, id));
                self.revealed.push(g.object(id).unwrap().name.to_string());
            }
        }
    }
    fn decide_distribute(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::DistributeContext,
    ) -> Vec<(Target, u32)> {
        c.targets
            .iter()
            .map(|v| (v.target.clone(), c.total / c.targets.len() as u32))
            .collect()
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
    CastingMethod, ColorSet, EffectContext, ManaCost, ManaSymbol, compute_legal_actions,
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
fn counter(g: &mut GameState, victim: ObjectId) {
    let source = g.new_object_id();
    let mut ctx = EffectContext::new_default(source, B);
    ironsmith::effects::execute_effect(
        g,
        &Effect::counter(ChooseSpec::SpecificObject(victim)),
        &mut ctx,
    )
    .unwrap();
    assert!(!g.stack.iter().any(|e| e.target_id() == victim));
}

fn mobile(g: &mut GameState, p: PlayerId, types: Vec<Subtype>) -> ObjectId {
    let mut d = unit();
    d.card.subtypes = types;
    place(g, p, &d)
}
fn sigil(c: &Case) {
    let mut g = game();
    let mut dm = Picks::default();
    match c.id {
        59013 => {
            fill(&mut g, A, Zone::Library, 3);
            spell(&mut g, &c.def, A, vec![]);
            let s = g.battlefield[0];
            for (v, n) in [(15, 0), (15, 1), (16, 2)] {
                g.player_mut(A).unwrap().life = v;
                let q = step(&mut g, true);
                trig(&mut g, q, s, None, 1);
                resolve(&mut g, true);
                assert_eq!(hand(&g, A), n)
            }
        }
        59015 | 59016 | 59028 | 59029 => {
            let single = matches!(c.id, 59016 | 59029);
            let v = c.id <= 59016;
            let s = place(&mut g, A, &c.def);
            let q = if v {
                start(&mut g, &[s])
            } else {
                at_combat(&mut g)
            };
            trig(&mut g, q, s, None, 1);
            assert!(g.stack[0].targets.is_empty());
            let xs = (1..=3)
                .map(|p| creature(&mut g, "Guest", p, 1))
                .collect::<Vec<_>>();
            let same = creature(&mut g, "Duplicate", 2, 1);
            for &x in &xs {
                grant(&mut g, x, S::shroud())
            }
            dm.ids = if single { vec![xs[0]] } else { xs.clone() };
            let n = power(&g, s);
            execute(&mut g, &mut dm);
            let ability = if v {
                S::double_strike()
            } else {
                S::vigilance()
            };
            for (i, &x) in xs.iter().enumerate() {
                let chosen = i == 0 || !single;
                assert_eq!(g.object_has_ability(x, &ability), chosen);
                assert_eq!(
                    power(&g, x),
                    i as i32 + 1 + if chosen && !v { n } else { 0 }
                )
            }
            assert!(!g.object_has_ability(same, &ability))
        }
        59027 => {
            let s = place(&mut g, A, &c.def);
            let x = mobile(&mut g, B, vec![Subtype::Human, Subtype::Werewolf]);
            fund(&mut g, "1");
            let y = body(&mut g, B);
            struct Aim(ObjectId, ObjectId);
            impl DecisionMaker for Aim {
                fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
                    let ts = &c.requirements[0].legal_targets;
                    assert!(!ts.contains(&Target::Object(self.0)));
                    assert!(ts.contains(&Target::Object(self.1)));
                    vec![Target::Object(self.1)]
                }
            }
            let a = action(&g, s).unwrap();
            act(&mut g, A, a, &mut Aim(x, y)).unwrap();
            resolve(&mut g, true);
            assert!(g.is_tapped(y))
        }
        59059 => {
            place(&mut g, B, &named("Night of Souls' Betrayal"));
            let curse = place(&mut g, B, &named("Curse of Death's Hold"));
            assert!(g.attach_object_to_target(curse, AttachmentTarget::Player(A)));
            spell(&mut g, &c.def, A, vec![]);
            let s = *g.battlefield.last().unwrap();
            assert_eq!(power(&g, s), 1);
            let q = pending(&mut g);
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
            assert_eq!(g.counter_count(s, PLUS), 2)
        }
        59072 => {
            fund(&mut g, "4www");
            let x = g.create_object_from_definition(&c.def, A, Zone::Hand);
            do_action(&mut g, x, &mut dm);
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g, true);
            assert_eq!(g.battlefield.len(), 1);
            let y = g.create_object_from_definition(&named("Glorious Anthem"), A, Zone::Hand);
            fund(&mut g, "1ww");
            do_action(&mut g, y, &mut dm);
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g, true);
            assert_eq!(g.battlefield.len(), 2)
        }
        59089 => {
            for n in ["Grizzly Bears", "Elvish Visionary", "Walking Corpse"] {
                g.create_object_from_definition(&named(n), A, Zone::Library);
            }
            cast(&mut g, &c.def);
            execute(&mut g, &mut dm);
            assert_eq!(hand(&g, A), 1);
            let x = g.player(A).unwrap().hand[0];
            let name = g.object(x).unwrap().name.as_str();
            assert!(dm.revealed.iter().any(|s| s == name));
            assert!(dm.views.iter().any(|v| v.0 == B))
        }
        59104 => {
            for n in [2, 3] {
                let mut g = game();
                let s = place(&mut g, A, &c.def);
                let y = place(&mut g, A, &named("The Eldest Reborn"));
                g.add_counters(y, CounterType::Lore, n).unwrap();
                pending(&mut g);
                let e = entry(&g, s, true, 0, vec![Target::Object(y)]);
                g.push_to_stack(e);
                dm.modes = vec![0];
                execute(&mut g, &mut dm);
                assert_eq!(g.counter_count(y, CounterType::Lore), n + 1);
                assert_eq!(count(&pending(&mut g), y), usize::from(n == 2))
            }
        }
        _ => unreachable!(),
    }
}
fn silent(c: &Case) {
    let mut g = game();
    let mut dm = Picks::default();
    match c.id {
        59118 => {
            let s = place(&mut g, A, &c.def);
            assert!(attack(&mut g.clone(), &[(s, At::Player(B))]).is_err());
            let x = g.create_object_from_definition(&named("Opt"), A, Zone::Hand);
            fund(&mut g, "u");
            do_action(&mut g, x, &mut dm);
            let id = g.stack[0].object_id;
            counter(&mut g, id);
            start(&mut g, &[s]);
        }
        59125 => {
            let x = body(&mut g, A);
            let a = g.create_object_from_definition(&named("Hopeful Eidolon"), A, Zone::Hand);
            fund(&mut g, "3w");
            dm.ts = vec![Target::Object(x)];
            let ac=compute_legal_actions(&g,A).unwrap().into_iter().find(|a0|matches!(a0,LegalAction::CastSpell{spell_id,casting_method:CastingMethod::Alternative(_),..}if *spell_id==a)).unwrap();
            act(&mut g, A, ac, &mut dm).unwrap();
            resolve(&mut g, true);
            let y = *g.battlefield.last().unwrap();
            assert_eq!(
                g.object(y).unwrap().attached_to,
                Some(AttachmentTarget::Object(x))
            );
            spell(&mut g, &c.def, B, vec![Target::Object(x)]);
            assert!(g.battlefield.is_empty());
            assert_eq!(g.exile.len(), 2)
        }
        59135 | 59136 => {
            fill(&mut g, A, Zone::Graveyard, 1);
            fill(&mut g, B, Zone::Graveyard, 1);
            fill(&mut g, A, Zone::Library, 1);
            let z = g.create_object_from_definition(&named("Raise Dead"), A, Zone::Hand);
            fund(&mut g, "4b");
            assert!(action(&g, z).is_some());
            let s = place(&mut g, A, &c.def);
            assert!(action(&g, z).is_none());
            do_action(&mut g, s, &mut dm);
            assert!(g.battlefield.contains(&s));
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g, true);
            assert_eq!(g.exile.len(), 3);
            assert_eq!(hand(&g, A), 2)
        }
        59152 | 59153 => {
            for (name, perm, ok) in [
                ("Grizzly Bears", true, true),
                ("Divination", false, true),
                ("Festival", false, false),
            ] {
                let mut g = game();
                let s = place(&mut g, A, &c.def);
                fill(&mut g, A, Zone::Library, 4);
                let y = g.create_object_from_definition(&named(name), B, Zone::Hand);
                let key = g.object(y).unwrap().stable_id;
                let q = hit(&mut g, s);
                trig(&mut g, q, s, None, 1);
                execute(&mut g, &mut dm);
                assert_eq!(!g.stack.is_empty(), ok);
                if ok {
                    assert_eq!(g.stack.last().unwrap().controller, A);
                    resolve_all(&mut g);
                    let i = g.find_object_by_stable_id(key).unwrap();
                    if perm {
                        assert_eq!(g.current_controller(i), Some(A));
                        assert!(g.battlefield.contains(&i))
                    } else {
                        assert!(g.player(B).unwrap().graveyard.contains(&i))
                    }
                }
            }
        }
        59156 => {
            let x = body(&mut g, A);
            spell(&mut g, &c.def, A, vec![Target::Object(x)]);
            assert_eq!(power(&g, x), 4);
            assert!(g.object_has_ability(x, &S::reach()));
            ironsmith::turn::execute_cleanup_step(&mut g);
            g.refresh_continuous_state().unwrap();
            assert_eq!(power(&g, x), 3);
            assert!(!g.object_has_ability(x, &S::reach()))
        }
        59261 => {
            let s = place(&mut g, A, &c.def);
            let x = mobile(&mut g, A, vec![Subtype::Merfolk, Subtype::Faerie]);
            stage(&mut g, s, true, 0, vec![Target::Object(x)]);
            assert_eq!(power(&g, x), 1)
        }
        59274 => {
            let x = body(&mut g, A);
            let y = g.create_object_from_definition(&c.def, A, Zone::Stack);
            fill(&mut g, B, Zone::Library, 1);
            let mut e = StackEntry::new(y, A)
                .with_chosen_modes(Some(vec![0, 2]))
                .with_targets(vec![Target::Object(x), Target::Player(B)]);
            let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                &g,
                c.def.spell_effect.as_ref().unwrap(),
                A,
                Some(y),
                Some(&[0, 2]),
            );
            e.target_assignments =
                ironsmith::game_loop::build_target_assignments(&req, &e.targets, 0).unwrap();
            g.push_to_stack(e);
            let mut h = g.clone();
            let before = power(&h, x);
            resolve(&mut h, true);
            assert_eq!(power(&h, x), before + 3);
            assert_eq!((hand(&h, B), life(&h, B)), (1, 19));
            // The second mode must not inherit the first mode's target,
            // and neither of its player instructions may use the illegal slot.
            let mut protected = g.clone();
            place(&mut protected, B, &named("Leyline of Sanctity"));
            protected.refresh_continuous_state().unwrap();
            resolve(&mut protected, true);
            assert_eq!(power(&protected, x), before + 3);
            assert_eq!((hand(&protected, B), life(&protected, B)), (0, 20));
            assert_eq!((hand(&protected, A), life(&protected, A)), (0, 20));
            leave(&mut g, x);
            resolve(&mut g, true);
            assert_eq!((hand(&g, B), life(&g, B)), (1, 19))
        }
        59287 => {
            fill(&mut g, A, Zone::Library, 1);
            let x = g.create_object_from_definition(&named("Grizzly Bears"), B, Zone::Hand);
            cast(&mut g, &c.def);
            execute(&mut g, &mut dm);
            g.turn.priority_player = Some(B);
            g.turn.active_player = B;
            g.player_mut(B).unwrap().mana_pool.add(ManaSymbol::Green, 2);
            let a = compute_legal_actions(&g, B)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x))
                .unwrap();
            act(&mut g, B, a, &mut dm).unwrap();
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g, true);
            assert_eq!(g.stack.len(), 1);
            assert_eq!((life(&g, B), hand(&g, A)), (17, 1))
        }
        59299 => {
            g.turn.active_player = B;
            g.turn.phase = Phase::Ending;
            g.turn.step = Some(Step::End);
            let x = g.create_object_from_definition(&c.def, A, Zone::Hand);
            fund(&mut g, "2g");
            do_action(&mut g, x, &mut dm);
            assert_eq!(
                g.current_card_types(g.stack[0].object_id).unwrap(),
                vec![T::Creature]
            );
            resolve(&mut g, true);
            assert_eq!(g.battlefield.len(), 1)
        }
        _ => unreachable!(),
    }
}
fn simic(c: &Case) {
    let mut g = game();
    let mut dm = Picks::default();
    match c.id {
        59316 => {
            let x = place(&mut g, A, &c.def);
            let mut d = CardDefinitionBuilder::new(CardId::new(), "Red return")
                .card_types(vec![T::Sorcery])
                .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Red]))
                .build();
            d.additional_cost = ironsmith::TotalCost::from_cost(
                ironsmith::costs::Cost::return_to_hand(ironsmith::ObjectFilter::creature()),
            );
            let s = g.create_object_from_definition(&d, A, Zone::Hand);
            assert!(action(&g, s).is_none());
            fund(&mut g, "r");
            do_action(&mut g, s, &mut dm);
            assert!(!g.battlefield.contains(&x));
            assert_eq!(hand(&g, A), 1);
            assert!(g.exile.is_empty());
            assert_eq!(g.stack.len(), 1)
        }
        59333 | 59334 => {
            for normal in [true, false] {
                let mut g = game();
                let s = place(&mut g, A, &c.def);
                let x = body(&mut g, A);
                let y = body(&mut g, A);
                let has = normal || c.id == 59333;
                if has {
                    g.add_counters(x, PLUS, 1).unwrap();
                }
                fund(&mut g, "1g");
                dm.ts = vec![Target::Object(x), Target::Object(y)];
                do_action(&mut g, s, &mut dm);
                if !normal && has {
                    g.set_current_controller(y, B).unwrap()
                }
                resolve(&mut g, true);
                assert_eq!(
                    (g.counter_count(x, PLUS), g.counter_count(y, PLUS)),
                    (u32::from(!normal && has), u32::from(normal))
                )
            }
        }
        59338 => {
            for boosted in [false, true] {
                let mut g = game();
                let s = place(&mut g, A, &c.def);
                let x = body(&mut g, B);
                g.add_counters(s, PLUS, 3).unwrap();
                dm.ts = vec![Target::Object(x)];
                dm.num = Some(3);
                do_action(&mut g, s, &mut dm);
                assert_eq!(g.counter_count(s, PLUS), 0);
                if boosted {
                    g.add_counters(x, PLUS, 1).unwrap();
                }
                resolve(&mut g, true);
                assert_eq!(g.current_controller(x), Some(if boosted { B } else { A }))
            }
        }
        59349 => {
            let s = place(&mut g, A, &c.def);
            spell(&mut g, &named("Darksteel Ingot"), A, vec![]);
            let x = *g.battlefield.last().unwrap();
            let q = pending(&mut g);
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
            let y = *g.battlefield.last().unwrap();
            assert_eq!(power(&g, y), 3);
            leave(&mut g, x);
            leave(&mut g, s);
            sba(&mut g);
            assert_eq!((power(&g, y), g.current_toughness(y)), (1, Some(1)))
        }
        59352 => {
            let s = place(&mut g, A, &c.def);
            g.create_object_from_definition(&named("Elvish Visionary"), A, Zone::Graveyard);
            fill(&mut g, A, Zone::Library, 3);
            let q = start(&mut g, &[s]);
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
            let y = *g.battlefield.last().unwrap();
            assert_ne!(y, s);
            let q = pending(&mut g);
            trig(&mut g, q, y, None, 1);
            resolve(&mut g, true);
            assert_eq!(hand(&g, A), 1)
        }
        59373 => {
            let s = place(&mut g, A, &c.def);
            let x = body(&mut g, A);
            start(&mut g, &[x]);
            stage(&mut g, s, true, 0, vec![Target::Object(x)]);
            assert_eq!(power(&g, x), 0);
            spell(&mut g, &named("Giant Growth"), A, vec![Target::Object(x)]);
            assert_eq!(power(&g, x), 3)
        }
        59390 => {
            let s = place(&mut g, A, &c.def);
            let x = body(&mut g, B);
            fill(&mut g, A, Zone::Library, 2);
            fill(&mut g, A, Zone::Hand, 1);
            fund(&mut g, "b");
            dm.ts = vec![Target::Object(x)];
            do_action(&mut g, s, &mut dm);
            assert_eq!(
                (
                    life(&g, A),
                    hand(&g, A),
                    g.player(A).unwrap().library.len(),
                    g.player(A).unwrap().graveyard.len()
                ),
                (19, 0, 1, 3)
            );
            assert_eq!(g.stack.len(), 1);
            assert!(g.battlefield.contains(&x));
            let target = g.stack[0].target_id();
            counter(&mut g, target);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 3)
        }
        59391 => {
            let s = place(&mut g, A, &c.def);
            let q = at_combat(&mut g);
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
            assert_eq!((life(&g, A), life(&g, B)), (21, 19))
        }
        59409 => {
            let x = g.create_object_from_definition(&named("Divination"), A, Zone::Graveyard);
            let key = g.object(x).unwrap().stable_id;
            spell(&mut g, &c.def, A, vec![Target::Object(x)]);
            do_action(&mut g, x, &mut dm);
            let target = g.stack[0].object_id;
            counter(&mut g, target);
            let y = g.find_object_by_stable_id(key).unwrap();
            assert!(g.exile.contains(&y));
            assert!(action(&g, y).is_none())
        }
        _ => unreachable!(),
    }
}
fn siren(c: &Case) {
    let mut g = game();
    let mut dm = Picks::default();
    match c.id {
        59461..=59463 => {
            let x = body(&mut g, A);
            if c.id == 59461 {
                g.set_summoning_sick(x);
                grant(&mut g, x, S::haste())
            }
            if c.id == 59462 {
                grant(&mut g, x, S::defender())
            }
            if c.id == 59463 {
                g.tap(x);
            }
            spell(&mut g, &c.def, B, vec![]);
            if c.id == 59461 {
                assert!(attack(&mut g.clone(), &[]).is_err());
                g.tap(x)
            }
            start(&mut g, &[]);
            g.combat = None;
            let q = step(&mut g, false);
            push(&mut g, q, &mut dm);
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g, true);
            assert_eq!(g.battlefield.contains(&x), c.id == 59461)
        }
        59467 => {
            for targeted in [false, true] {
                let mut g = game();
                let x = body(&mut g, A);
                let key = g.object(x).unwrap().stable_id;
                let spell_id = g.create_object_from_definition(
                    &named(if targeted { "Murder" } else { "Wrath of God" }),
                    B,
                    Zone::Stack,
                );
                g.push_to_stack(StackEntry::new(spell_id, B).with_targets(if targeted {
                    vec![Target::Object(x)]
                } else {
                    vec![]
                }));
                spell(&mut g, &c.def, A, vec![Target::Object(x)]);
                let y = g.find_object_by_stable_id(key).unwrap();
                assert_ne!(x, y);
                resolve(&mut g, true);
                assert_eq!(g.battlefield.contains(&y), targeted)
            }
        }
        59470 => {
            for n in [2, 3] {
                let mut g = game();
                let s = place(&mut g, A, &c.def);
                set(&mut g, s, n, n);
                let d = CardDefinitionBuilder::new(CardId::new(), "Legend")
                    .supertypes(vec![ironsmith::Supertype::Legendary])
                    .card_types(vec![T::Creature])
                    .mana_cost(ManaCost::from_generic(2))
                    .power_toughness(PowerToughness::fixed(1, 1))
                    .build();
                g.create_object_from_definition(&d, A, Zone::Library);
                fund(&mut g, "wubrg");
                do_action(&mut g, s, &mut dm);
                leave(&mut g, s);
                execute(&mut g, &mut dm);
                assert_eq!(g.battlefield.len(), usize::from(n == 3))
            }
        }
        59488 => {
            let s = place(&mut g, A, &c.def);
            let x = body(&mut g, B);
            let key = g.object(x).unwrap().stable_id;
            start(&mut g, &[s]);
            block(&mut g, &[(x, s)]);
            stage(&mut g, s, true, 1, vec![Target::Object(x)]);
            assert_eq!(g.exile.len(), 1);
            g.next_turn();
            g.next_turn();
            stage(&mut g, s, true, 2, vec![]);
            let y = g.find_object_by_stable_id(key).unwrap();
            assert!(g.battlefield.contains(&y));
            assert_eq!(g.current_controller(y), Some(A))
        }
        59513 => {
            let x = body(&mut g, B);
            let s = g.create_object_from_definition(&c.def, A, Zone::Hand);
            fund(&mut g, "2b");
            dm.ts = vec![Target::Object(x)];
            do_action(&mut g, s, &mut dm);
            assert_eq!(g.stack[0].targets, dm.ts);
            for roll in [2, 6] {
                let mut h = g.clone();
                h.force_next_die_roll(roll);
                resolve(&mut h, true);
                assert!(h.stack.is_empty());
                if roll == 2 {
                    assert_eq!(h.counter_count(x, CounterType::MinusOneMinusOne), 2)
                } else {
                    assert_eq!(h.exile.len(), 1)
                }
            }
        }
        59514 | 59515 => {
            let x = body(&mut g, A);
            let y = body(&mut g, B);
            start(&mut g, &[x]);
            block(&mut g, &[(y, x)]);
            if c.id == 59515 {
                g.combat = None;
                g.turn.phase = Phase::NextMain;
                g.turn.step = None;
            }
            let s = g.create_object_from_definition(&c.def, A, Zone::Hand);
            fund(&mut g, "1r");
            dm.ts = vec![Target::Object(y)];
            do_action(&mut g, s, &mut dm);
            resolve(&mut g, true);
            sba(&mut g);
            assert!(!g.battlefield.contains(&y));
            if c.id == 59514 {
                damage_step(&mut g, false);
                assert_eq!(life(&g, B), 20)
            }
        }
        _ => unreachable!(),
    }
}
fn skill(c: &Case) {
    let mut g = game();
    let mut dm = Picks::default();
    match c.id {
        59536 => {
            let s = g.create_object_from_definition(&c.def, A, Zone::Graveyard);
            let b = body(&mut g, B);
            fund(&mut g, "rrr");
            assert!(action(&g, s).is_none());
            spell(&mut g, &named("Lightning Bolt"), B, vec![Target::Player(B)]);
            assert_eq!(life(&g, B), 17);
            assert_eq!(g.current_controller(b), Some(B));
            do_action(&mut g, s, &mut dm);
            resolve(&mut g, true);
            assert_eq!(hand(&g, A), 1)
        }
        59537 | 59540 => {
            for gone in [false, true] {
                let mut g = game();
                let s = place(&mut g, A, &c.def);
                g.add_counters(s, PLUS, 1).unwrap();
                let x = body(&mut g, B);
                let y = body(&mut g, B);
                fund(&mut g, "3r");
                dm.ts = vec![Target::Object(x), Target::Object(y)];
                do_action(&mut g, s, &mut dm);
                if c.id == 59537 {
                    leave(&mut g, x)
                } else if gone {
                    leave(&mut g, s)
                } else {
                    g.remove_counters(s, PLUS, 1, None, None).unwrap();
                }
                resolve(&mut g, true);
                assert_eq!(g.damage_on(y), 1);
                if c.id == 59540 {
                    assert_eq!(g.damage_on(x), 1)
                }
            }
        }
        59549 => {
            let s = g.create_object_from_definition(&c.def, A, Zone::Graveyard);
            fund(&mut g, "5b");
            do_action(&mut g, s, &mut dm);
            resolve(&mut g, true);
            assert_eq!(g.battlefield.len(), 1);
            let x = g.battlefield[0];
            assert!(g.is_tapped(x));
            assert_eq!(count(&pending(&mut g), x), 0);
            let y = g.create_object_from_definition(&unit(), A, Zone::Graveyard);
            leave(&mut g, y);
            assert_eq!(count(&pending(&mut g), x), 1)
        }
        59553 => {
            for p in [A, B] {
                let mut g = game();
                let x = body(&mut g, p);
                set(&mut g, x, 3, 3);
                spell(&mut g, &c.def, A, vec![Target::Object(x)]);
                let mut q = TriggerQueue::new();
                check_and_apply_sbas(&mut g, &mut q).unwrap();
                try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                push(&mut g, q, &mut dm);
                assert_eq!(g.stack.len(), 1);
                resolve(&mut g, true);
                let y = g.battlefield[0];
                assert_eq!(g.current_controller(y), Some(A));
                assert!(g.current_has_subtype(y, Subtype::Skeleton))
            }
        }
        59556 => {
            for i in 0..=1 {
                let mut g = game();
                spell(&mut g, &c.def, A, vec![]);
                dm.modes = vec![i];
                pend(&mut g, &mut dm);
                assert_eq!(g.stack[0].chosen_modes.as_deref(), Some(&[i][..]));
                dm.modes = vec![1 - i];
                execute(&mut g, &mut dm);
                assert_eq!(
                    (life(&g, A), life(&g, B)),
                    if i == 0 { (20, 19) } else { (21, 20) }
                )
            }
        }
        59565 => {
            let s = place(&mut g, A, &c.def);
            let mut old = vec![];
            for n in ["Forest", "Llanowar Elves", "Prodigal Sorcerer"] {
                let id = g.create_object_from_definition(&named(n), A, Zone::Library);
                g.refresh_continuous_state().unwrap();
                old.push((id, g.object(id).unwrap().stable_id));
            }
            assert!(action(&g, s).is_some());
            cast(&mut g, &named("Divination"));
            execute(&mut g, &mut dm);
            assert_eq!(hand(&g, A), 2);
            assert!(action(&g, s).is_none());
            for (id, key) in &old[..2] {
                assert_ne!(g.find_object_by_stable_id(*key).unwrap(), *id)
            }
            assert_eq!(
                g.object(g.player(A).unwrap().library[0]).unwrap().name,
                "Forest"
            );
            assert!(g.stack.is_empty())
        }
        59566 => {
            let s = place(&mut g, A, &c.def);
            let x = body(&mut g, B);
            g.create_object_from_definition(&named("Prodigal Sorcerer"), A, Zone::Library);
            g.refresh_continuous_state().unwrap();
            dm.ts = vec![Target::Object(x)];
            do_action(&mut g, s, &mut dm);
            g.draw_cards(A, 1);
            g.refresh_continuous_state().unwrap();
            assert!(
                !g.current_abilities(s)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(&a.kind, AbilityKind::Activated(_)))
            );
            resolve(&mut g, true);
            assert_eq!(g.damage_on(x), 1)
        }
        59567 => {
            let s = place(&mut g, A, &c.def);
            g.create_object_from_definition(&named("Street Wraith"), A, Zone::Library);
            g.refresh_continuous_state().unwrap();
            assert!(
                g.current_abilities(s)
                    .unwrap()
                    .iter()
                    .any(|a| matches!(&a.kind, AbilityKind::Activated(_)))
            );
            assert!(action(&g, s).is_none())
        }
        59578 => {
            spell(&mut g, &c.def, A, vec![]);
            let s = g.battlefield[0];
            let mut q = pending(&mut g);
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            assert_eq!(g.stack[0].targets, [Target::Object(s)]);
            resolve(&mut g, false);
            assert_eq!(g.counter_count(s, CounterType::MinusOneMinusOne), 3)
        }
        _ => unreachable!(),
    }
}
fn skull(c: &Case) {
    let mut g = game();
    let mut dm = Picks::default();
    match c.id {
        59591 => {
            let s = place(&mut g, A, &c.def);
            let x = body(&mut g, A);
            assert!(g.set_face_down(x));
            let q = step(&mut g, false);
            assert!(q.entries.is_empty());
            dm.ts = vec![Target::Object(x)];
            do_action(&mut g, s, &mut dm);
            resolve(&mut g, true);
            assert!(g.battlefield.contains(&x));
            assert!(!g.is_face_down(x));
            g.next_turn();
            let q = step(&mut g, false);
            push(&mut g, q, &mut dm);
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g, true);
            assert!(!g.battlefield.contains(&x))
        }
        59597 => {
            let s = place(&mut g, A, &c.def);
            let x = body(&mut g, A);
            let y = body(&mut g, A);
            g.set_summoning_sick(x);
            g.set_summoning_sick(y);
            assert!(action(&g, s).is_none());
            let b = body(&mut g, B);
            g.move_object_by_effect(b, Zone::Graveyard).unwrap();
            dm.ids = vec![x, y];
            do_action(&mut g, s, &mut dm);
            assert!([s, x, y].iter().all(|&i| g.is_tapped(i)));
            resolve(&mut g, true);
            let d = *g.battlefield.last().unwrap();
            assert!(g.current_has_subtype(d, Subtype::Demon));
            assert_eq!(power(&g, d), 5)
        }
        59598 => {
            let s = place(&mut g, A, &c.def);
            for p in [A, B] {
                g.player_mut(p).unwrap().life = 2
            }
            fill(&mut g, A, Zone::Hand, 1);
            fund(&mut g, "b");
            do_action(&mut g, s, &mut dm);
            resolve(&mut g, true);
            assert_eq!((life(&g, A), life(&g, B)), (0, 0));
            use ironsmith::decision::{GameProgress, GameResult};
            assert!(matches!(
                ironsmith::game_loop::advance_priority(&mut g, &mut TriggerQueue::new()).unwrap(),
                GameProgress::GameOver(GameResult::Draw)
            ))
        }
        59619 => {
            for alt in [false, true] {
                let mut g = game();
                let s = g.create_object_from_definition(&c.def, A, Zone::Hand);
                fund(&mut g, if alt { "3rr" } else { "9" });
                let a=compute_legal_actions(&g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::CastSpell{spell_id, casting_method,..}if *spell_id==s&&matches!(casting_method,CastingMethod::Alternative(_))==alt)).unwrap();
                act(&mut g, A, a, &mut dm).unwrap();
                resolve(&mut g, true);
                pend(&mut g, &mut dm);
                resolve_all(&mut g);
                assert_eq!(g.battlefield.len(), 3);
                for &x in &g.battlefield {
                    let p = if alt { 2 } else { 4 };
                    assert_eq!((power(&g, x), g.current_toughness(x)), (p, Some(p)));
                    assert_eq!(
                        g.current_colors(x),
                        Some(if alt {
                            ColorSet::RED
                        } else {
                            ColorSet::COLORLESS
                        })
                    );
                    assert_eq!(
                        ironsmith::UnifiedObjectSnapshot::from_object_id(&g, x)
                            .unwrap()
                            .mana_value(),
                        if alt { 5 } else { 9 }
                    )
                }
            }
        }
        59654 => {
            for which in 0..3 {
                let mut g = game();
                let s = place(&mut g, A, &c.def);
                let l = place(&mut g, A, &named("Labyrinth of Skophos"));
                let x = body(&mut g, A);
                start(&mut g, &[x]);
                fund(&mut g, "4");
                let a = compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==l))
                    .unwrap();
                dm.ts = vec![Target::Object(x)];
                act(&mut g, A, a, &mut dm).unwrap();
                assert_eq!(g.stack.len(), 2);
                if which == 1 {
                    leave(&mut g, s)
                }
                if which == 2 {
                    leave(&mut g, x)
                }
                resolve(&mut g, true);
                assert_eq!(
                    g.damage_on(if which == 2 { s } else { x }),
                    if which == 0 { power(&g, s) as u32 } else { 0 }
                )
            }
        }
        59685 => {
            let s = g.create_object_from_definition(&c.def, A, Zone::Hand);
            fund(&mut g, "b");
            let x = body(&mut g, A);
            assert!(action(&g, s).is_none());
            let y = body(&mut g, B);
            dm.ts = vec![Target::Object(x), Target::Object(y)];
            do_action(&mut g, s, &mut dm);
            assert_eq!(g.stack[0].targets.len(), 2);
            resolve(&mut g, true);
            assert_eq!((power(&g, x), power(&g, y)), (4, 2))
        }
        59700 => {
            let mut g = table();
            let s = g.create_object_from_definition(&c.def, A, Zone::Hand);
            fund(&mut g, "3br");
            for p in [B, C] {
                fill(&mut g, p, Zone::Hand, 3)
            }
            do_action(&mut g, s, &mut dm);
            assert!(g.stack[0].targets.is_empty());
            resolve(&mut g, true);
            for p in [B, C] {
                assert_eq!((life(&g, p), hand(&g, p)), (18, 1))
            }
        }
        59704 => {
            let cmd = g.create_object_from_definition(
                &named("Isamaru, Hound of Konda"),
                A,
                Zone::Command,
            );
            g.set_as_commander(cmd, A);
            for _ in 0..2 {
                g.record_commander_cast_from_command_zone_by(cmd, A);
            }
            let s = g.create_object_from_definition(&c.def, A, Zone::Hand);
            g.player_mut(B).unwrap().life = 30;
            fund(&mut g, "7bb");
            do_action(&mut g, s, &mut dm);
            assert_eq!(g.stack.len(), 2);
            resolve(&mut g, true);
            assert_eq!(g.stack.len(), 3);
            for n in [15, 7, 3] {
                resolve(&mut g, true);
                assert_eq!(life(&g, B), n)
            }
        }
        59707 => {
            for name in ["Holy Strength", "Glorious Anthem", "Courser of Kruphix"] {
                let mut g = game();
                let s = place(&mut g, A, &c.def);
                let x = g.create_object_from_definition(&named(name), A, Zone::Graveyard);
                fund(&mut g, "5");
                dm.ts = vec![Target::Object(x)];
                do_action(&mut g, s, &mut dm);
                resolve(&mut g, true);
                assert_eq!(hand(&g, A), 1)
            }
        }
        59710 => {
            let s = place(&mut g, A, &c.def);
            let x = place(&mut g, A, &named("Aven Mimeomancer"));
            stage(&mut g, x, false, 0, vec![Target::Object(s)]);
            assert_eq!(g.counter_count(s, CounterType::Feather), 1);
            assert_eq!(power(&g, s), 3);
            assert!(g.object_has_ability(s, &S::flying()));
            let y = g.move_object_by_effect(s, Zone::Exile).unwrap();
            let z = g.move_object_by_effect(y, Zone::Battlefield).unwrap();
            g.refresh_continuous_state().unwrap();
            assert_eq!(g.counter_count(z, CounterType::Feather), 1);
            assert!(!g.object_has_ability(z, &S::flying()));
            assert_eq!(power(&g, z), 1)
        }
        59717 => {
            for n in 0..=6 {
                let mut g = game();
                let s = place(&mut g, A, &c.def);
                g.turn.active_player = B;
                let q = step(&mut g, true);
                trig(&mut g, q, s, None, 1);
                fill(&mut g, B, Zone::Hand, n);
                resolve(&mut g, true);
                assert_eq!(life(&g, B), if n == 3 || n == 4 { 20 } else { 18 })
            }
        }
        59726 => {
            for n in 0..=2 {
                let mut g = game();
                let s = place(&mut g, A, &c.def);
                fill(&mut g, B, Zone::Graveyard, 3);
                dm.choose_none = n == 0;
                let q = hit(&mut g, s);
                dm.ts = g
                    .player(B)
                    .unwrap()
                    .graveyard
                    .iter()
                    .take(n)
                    .copied()
                    .map(Target::Object)
                    .collect();
                push(&mut g, q, &mut dm);
                assert_eq!(g.stack[0].targets.len(), n);
                resolve(&mut g, true);
                assert_eq!(g.exile.len(), n)
            }
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "sigil" => sigil(c),
        "silent" => silent(c),
        "simic" => simic(c),
        "siren" => siren(c),
        "skill" => skill(c),
        "skull" => skull(c),
        _ => unreachable!(),
    }
}
