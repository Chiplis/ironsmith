//! Individual control and timing scenarios from Shelkin Brownie through Siege of Towers.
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
use ironsmith::{LegalAction, decisions::context::SelectOptionsContext};
#[derive(Default)]
struct Picks {
    prefer: Option<ObjectId>,
    ts: Vec<Target>,
    to_c: bool,
    watch: Vec<(PlayerId, char)>,
    scry: usize,
    picks: Vec<ObjectId>,
    first_only: bool,
    decline_a: bool,
    land: Option<&'static str>,
    declined: bool,
    numbers: Vec<PlayerId>,
    num: Option<u32>,
    mode: Option<usize>,
}
impl DecisionMaker for Picks {
    fn decide_text(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::TextInputContext,
    ) -> String {
        self.watch.push((c.player, 'o'));
        First.decide_text(g, c)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if self.ts.is_empty() {
            First.decide_targets(g, c)
        } else {
            self.ts.clone()
        }
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.watch.push((c.player, 'b'));
        if self.first_only {
            return self.watch.len() == 1 && c.can_accept;
        }
        !self.declined && (!self.decline_a || c.player != A) && c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.watch.push((c.player, 'c'));
        if self.declined && c.min == 0 {
            return vec![];
        }
        if let Some(x) = self.picks.first().copied() {
            if c.candidates.iter().any(|o| o.id == x && o.legal) {
                self.picks.remove(0);
                return vec![x];
            }
        }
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
    fn decide_partition(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::PartitionContext,
    ) -> Vec<ObjectId> {
        self.scry += c.cards.len();
        vec![]
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        self.watch.push((c.player, 'o'));
        if let Some(x) = self.picks.first().copied()
            && let Some(o) = c.options.iter().find(|o| o.legal && o.object_id == Some(x))
        {
            self.picks.remove(0);
            return vec![o.index];
        }
        if let Some(n) = self.land {
            if let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.description.eq_ignore_ascii_case(n))
            {
                return vec![o.index];
            }
        }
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
use ironsmith::ColorSet;
fn hit(g: &mut GameState, x: ObjectId) -> TriggerQueue {
    start(g, &[x]);
    block(g, &[]);
    damage_step(g, false)
}
use ironsmith::effects::{ApplyContinuousEffect, RuntimeModification};
fn copy_as(g: &mut GameState, id: ObjectId, other: ObjectId) {
    let e = Effect::new(ApplyContinuousEffect::new_runtime(
        EffectTarget::Specific(id),
        RuntimeModification::CopyOf {
            source: ChooseSpec::SpecificObject(other),
            preserve_source_abilities: false,
            name_override: None,
            name_override_surface: None,
            add_supertypes: vec![],
            copy_exception_surface: None,
        },
        Until::EndOfTurn,
    ));
    g.push_to_stack(StackEntry::ability(id, A, vec![e]));
    resolve(g, true);
    assert_eq!(g.current_name(id), g.current_name(other));
}
fn faces(g: &mut GameState, c: &Case) {
    for d in &c.faces {
        g.register_linked_face_definition(d);
    }
}
fn shelob(c: &Case) {
    let mut g = game();
    let mut dm = Picks::default();
    match c.id {
        58351 => {
            let s = place(&mut g, A, &c.def);
            let x = body(&mut g, A);
            let bands = S::bands_with_other(
                ironsmith::ObjectFilter::creature(),
                "Bands with other creatures",
            );
            grant(&mut g, x, S::banding());
            grant(&mut g, x, bands.clone());
            assert!(g.object_has_ability(x, &bands));
            stage(&mut g, s, true, 0, vec![Target::Object(x)]);
            assert!(!g.object_has_ability(x, &bands));
            assert!(g.object_has_ability(x, &S::banding()))
        }
        58372 | 58376 | 58377 => {
            let s = place(&mut g, A, &c.def);
            let x = body(&mut g, B);
            let v = place(&mut g, B, &named("Llanowar Elves"));
            copy_as(&mut g, x, v);
            g.tap(x);
            g.add_counters(x, PLUS, 2).unwrap();
            grant(&mut g, x, S::flying());
            let key = g.object(x).unwrap().stable_id;
            let mut q = deal(&mut g, s, ChooseSpec::SpecificObject(x), 1);
            check_and_apply_sbas(&mut g, &mut q).unwrap();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
            let now = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(g.object(now).unwrap().name, "Witness");
            assert_eq!(g.object(now).unwrap().zone, Zone::Graveyard);
            let y = *g.battlefield.last().unwrap();
            assert_ne!(y, v);
            assert_eq!(g.current_name(y), g.current_name(v));
            assert_eq!(g.current_card_types(y).unwrap(), vec![T::Artifact]);
            assert_eq!(g.current_subtypes(y).unwrap(), vec![Subtype::Food]);
            assert_eq!(g.counter_count(y, PLUS), 0);
            assert!(!g.is_tapped(y) && !g.object_has_ability(y, &S::flying()));
            g.remove_summoning_sickness(y);
            assert!(attack(&mut g.clone(), &[(y, At::Player(B))]).is_err());
            change(&mut g, y, Modification::AddCardTypes(vec![T::Creature]));
            set(&mut g, y, 1, 1);
            start(&mut g, &[y]);
        }
        58381 => {
            let s = place(&mut g, A, &c.def);
            let x = body(&mut g, B);
            let key = g.object(x).unwrap().stable_id;
            g.move_object_by_effect(x, Zone::Graveyard).unwrap();
            let q = pending(&mut g);
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
            let old = g.find_object_by_stable_id(key).unwrap();
            assert!(g.exile.contains(&old));
            place(&mut g, A, &named("Leyline of the Void"));
            fund(&mut g, "4bb");
            fill(&mut g, A, Zone::Library, 2);
            do_action(&mut g, s, &mut dm);
            execute(&mut g, &mut dm);
            let now = g.find_object_by_stable_id(key).unwrap();
            assert_ne!(now, old);
            assert!(g.exile.contains(&now));
            assert_eq!(g.counter_count(s, PLUS), 2);
            assert!(
                !g.get_exiled_with_source_links(s).contains(&now),
                "new exile object must not be linked"
            );
            // Some action menus defer checking costs until selection. Neither
            // ability may be successfully activated with the replaced object.
            for a in ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==s))
            {
                let mut h = g.clone();
                let r = act(&mut h, A, a, &mut Picks::default());
                assert!(
                    r.is_err() || h.stack.is_empty(),
                    "reused the replacement exile"
                );
            }
        }
        58392 => {
            for split in [true, false] {
                let mut g = table();
                let s = place(&mut g, A, &c.def);
                let x = body(&mut g, B);
                let y = body(&mut g, C);
                g.add_counters(s, CounterType::Age, 1).unwrap();
                let q = step(&mut g, true);
                trig(&mut g, q, s, None, 1);
                dm.picks = vec![x, if split { y } else { x }];
                execute(&mut g, &mut dm);
                assert!(g.battlefield.contains(&s));
                assert_eq!(
                    (g.counter_count(x, PLUS), g.counter_count(y, PLUS)),
                    if split { (1, 1) } else { (2, 0) }
                )
            }
        }
        58402 => {
            faces(&mut g, c);
            let s = place(&mut g, A, &c.faces[0]);
            let key = g.object(s).unwrap().stable_id;
            fill(&mut g, B, Zone::Graveyard, 8);
            fund(&mut g, "4b");
            do_action(&mut g, s, &mut dm);
            for x in g.player(B).unwrap().graveyard.clone() {
                leave(&mut g, x)
            }
            resolve(&mut g, true);
            let z = g.find_object_by_stable_id(key).unwrap();
            assert!(g.battlefield.contains(&z));
            assert_eq!(g.current_name(z).unwrap().as_str(), "The True Scriptures")
        }
        58404 => {
            let mut g = table();
            faces(&mut g, c);
            let s = place(&mut g, A, &c.faces[1]);
            for p in [B, C] {
                fill(&mut g, p, Zone::Hand, 4);
                fill(&mut g, p, Zone::Library, 4)
            }
            let e = entry(&g, s, false, 1, vec![]);
            g.push_to_stack(e);
            execute(&mut g, &mut dm);
            for p in [B, C] {
                assert_eq!(hand(&g, p), 1);
                assert_eq!(g.player(p).unwrap().graveyard.len(), 6)
            }
            let seq = dm
                .watch
                .iter()
                .filter(|v| v.1 == 'c')
                .map(|v| v.0)
                .collect::<Vec<_>>();
            assert_eq!(seq, vec![B, C]);
        }
        _ => unreachable!(),
    }
}
fn shield(c: &Case) {
    let mut g = game();
    let mut dm = Picks::default();
    match c.id {
        58467 => {
            let s = place(&mut g, B, &c.def);
            let x = body(&mut g, A);
            set(&mut g, x, 2, 8);
            grant(&mut g, x, S::vigilance());
            for i in 1..=2 {
                start(&mut g, &[x]);
                block(&mut g, &[(s, x)]);
                if i == 1 {
                    for _ in 0..2 {
                        stage(&mut g, s, true, 0, vec![Target::Object(x)])
                    }
                }
                let before = g.damage_on(x);
                damage_step(&mut g, false);
                assert_eq!(g.damage_on(s), 0);
                assert_eq!(g.damage_on(x) - before, 2 + power(&g, s) as u32);
                g.combat = None;
            }
        }
        58468 | 58474 => {
            let mut ds = vec![];
            for last in [false, true] {
                let mut g = game();
                let a = place(&mut g, A, &c.def);
                let x = creature(&mut g, "Guard", 2, 10);
                body(&mut g, A);
                attach(&mut g, a, x);
                place(&mut g, B, &named("Dictate of the Twin Gods"));
                let b = body(&mut g, B);
                g.push_to_stack(StackEntry::ability(
                    b,
                    B,
                    vec![Effect::deal_damage(3, ChooseSpec::SpecificObject(x))],
                ));
                dm.to_c = last;
                dm.watch.clear();
                execute(&mut g, &mut dm);
                assert!(dm.watch.contains(&(A, 'o')));
                ds.push(g.damage_on(x))
            }
            ds.sort();
            assert_eq!(ds, [2, 4]);
        }
        58470 | 58472 => {
            let x = place(&mut g, A, &named("Grizzly Bears"));
            let s = place(&mut g, A, &c.def);
            attach(&mut g, s, x);
            assert!(g.object_has_ability(x, &S::indestructible()));
            if c.id == 58470 {
                spell(&mut g, &named("Planar Cleansing"), B, vec![]);
                assert!(!g.battlefield.contains(&s));
                assert!(g.battlefield.contains(&x))
            } else {
                let y = body(&mut g, B);
                deal(&mut g, y, ChooseSpec::SpecificObject(x), 3);
                sba(&mut g);
                assert!(g.battlefield.contains(&x));
                assert_eq!(g.damage_on(x), 3);
                leave(&mut g, s);
                sba(&mut g);
                assert!(!g.battlefield.contains(&x))
            }
        }
        58494 => {
            let s = place(&mut g, A, &c.def);
            let x = g.create_object_from_definition(&unit(), B, Zone::Stack);
            let key = g.object(x).unwrap().stable_id;
            g.push_to_stack(StackEntry::new(x, B));
            stage(&mut g, s, true, 1, vec![Target::Object(x)]);
            resolve(&mut g, true);
            let z = g.find_object_by_stable_id(key).unwrap();
            deal(&mut g, z, ChooseSpec::SpecificObject(s), 2);
            assert_eq!(g.damage_on(s), 0)
        }
        58505 => {
            let s = place(&mut g, A, &c.def);
            g.set_summoning_sick(s);
            for i in 0..3 {
                for _ in 0..2 {
                    let e = entry(&g, s, true, 0, vec![]);
                    g.push_to_stack(e);
                    dm.mode = Some(i);
                    execute(&mut g, &mut dm)
                }
            }
            for ab in [S::reach(), S::trample(), S::haste()] {
                assert!(g.object_has_ability(s, &ab))
            }
            start(&mut g, &[s]);
        }
        58525 => {
            let mut g = table();
            let a = body(&mut g, A);
            let b = body(&mut g, B);
            let other = body(&mut g, C);
            let u = place(&mut g, A, &named("Forest"));
            let v = place(&mut g, B, &named("Forest"));
            let x = g.create_object_from_definition(&c.def, A, Zone::Hand);
            fund(&mut g, "5u");
            dm.ts = vec![Target::Object(a), Target::Object(b)];
            do_action(&mut g, x, &mut dm);
            for pair in [[a, other], [u, v], [a, v]] {
                let mut h = g.clone();
                let t = h.create_object_from_definition(&named("Redirect"), A, Zone::Stack);
                h.push_to_stack(
                    StackEntry::new(t, A).with_targets(vec![Target::Object(h.stack[0].object_id)]),
                );
                dm.ts = pair.map(Target::Object).to_vec();
                let r = resolve_stack_entry_with(&mut h, &mut dm);
                if pair == [a, v] {
                    assert!(r.is_err() || h.stack[0].targets != dm.ts)
                } else {
                    r.unwrap().expect_complete();
                    assert_eq!(h.stack[0].targets, dm.ts)
                }
            }
        }
        58542 => {
            let s = place(&mut g, A, &c.def);
            fill(&mut g, A, Zone::Hand, 1);
            fund(&mut g, "3u");
            do_action(&mut g, s, &mut dm);
            dm.declined = true;
            execute(&mut g, &mut dm);
            assert!(g.battlefield.is_empty());
            assert_eq!(hand(&g, A), 1)
        }
        58546 => {
            place(&mut g, A, &c.def);
            let x = body(&mut g, A);
            fund(&mut g, "1w");
            let t = g.create_object_from_definition(&named("Sol Ring"), A, Zone::Hand);
            do_action(&mut g, t, &mut dm);
            resolve(&mut g, true);
            let a = g.create_object_from_definition(&named("Holy Strength"), A, Zone::Hand);
            dm.ts = vec![Target::Object(x)];
            do_action(&mut g, a, &mut dm);
            assert_eq!(g.stack.len(), 2);
            execute(&mut g, &mut dm);
            assert_eq!(g.stack.len(), 2);
            resolve_all(&mut g);
            assert_eq!(power(&g, x), 5)
        }
        _ => unreachable!(),
    }
}
fn shimmer(c: &Case) {
    let mut g = game();
    let mut dm = Picks::default();
    match c.id {
        58570 => {
            let old = body(&mut g, A);
            g.create_object_from_definition(&c.def, A, Zone::Graveyard);
            g.create_object_from_definition(&named("Grizzly Bears"), A, Zone::Graveyard);
            cast(&mut g, &named("Living Death"));
            execute(&mut g, &mut dm);
            assert!(!g.battlefield.contains(&old));
            assert_eq!(g.battlefield.len(), 2);
            let s = *g
                .battlefield
                .iter()
                .find(|&&i| g.object(i).unwrap().name.as_str() == c.name.as_str())
                .unwrap();
            assert_eq!(g.counter_count(s, PLUS), 0)
        }
        58572 | 58573 => {
            let s = place(&mut g, A, &c.def);
            let d = if c.id == 58572 {
                named("Forest")
            } else {
                unit()
            };
            g.create_object_from_definition(&d, B, Zone::Hand);
            g.create_object_from_definition(&d, B, Zone::Graveyard);
            g.create_object_from_definition(&d, B, Zone::Library);
            fill(&mut g, B, Zone::Library, 1);
            let q = hit(&mut g, s);
            trig(&mut g, q, s, None, 1);
            dm.declined = true;
            execute(&mut g, &mut dm);
            if c.id == 58572 {
                assert!(g.turn_store.turn_history.event_records.iter().any(|e| {
                    e.event
                        .downcast::<ironsmith::events::other::ShuffleLibraryEvent>()
                        .is_some_and(|x| x.player == B)
                }))
            } else {
                assert!(g.player(B).unwrap().graveyard.is_empty());
                assert_eq!(g.player(B).unwrap().library.len(), 2)
            }
        }
        58574 => {
            for (ty, name) in [("Forest", "Forest"), ("Gate", "Azorius Guildgate")] {
                let mut g = game();
                let x = place(&mut g, A, &named(name));
                let y = place(&mut g, A, &named("Swamp"));
                dm.land = Some(ty);
                cast(&mut g, &c.def);
                execute(&mut g, &mut dm);
                assert!(g.object_has_ability(x, &S::phasing()));
                assert!(!g.object_has_ability(y, &S::phasing()))
            }
        }
        58576 => {
            place(&mut g, A, &c.def);
            let x = g.create_object_from_definition(&named("Darksteel Citadel"), A, Zone::Hand);
            let y = g.create_object_from_definition(&named("Ornithopter"), A, Zone::Hand);
            assert!(matches!(action(&g, x), Some(LegalAction::PlayLand { .. })));
            g.turn.phase = Phase::Beginning;
            g.turn.step = Some(Step::Upkeep);
            assert!(action(&g, x).is_none());
            assert!(matches!(action(&g, y), Some(LegalAction::CastSpell { .. })))
        }
        58590 => {
            let s = place(&mut g, A, &c.def);
            let p = power(&g, s);
            let x = place(&mut g, A, &named("Bonesplitter"));
            change(&mut g, x, Modification::AddCardTypes(vec![T::Enchantment]));
            assert_eq!(power(&g, s), p + 2)
        }
        58629 => {
            for early in [true, false] {
                let mut g = game();
                let s = place(&mut g, A, &c.def);
                let x = body(&mut g, A);
                if !early {
                    start(&mut g, &[x]);
                }
                stage(&mut g, s, true, 1, vec![]);
                if early {
                    start(&mut g, &[x]);
                }
                assert_eq!(power(&g, x), if early { 3 } else { 2 })
            }
        }
        58630 => {
            for gone in [false, true] {
                let mut g = game();
                let token = g.create_token_object_from_definition(&unit(), A, Zone::Battlefield);
                let x = body(&mut g, B);
                spell(&mut g, &c.def, A, vec![]);
                let s = *g.battlefield.last().unwrap();
                let q = pending(&mut g);
                trig(&mut g, q, s, None, 1);
                if gone {
                    leave(&mut g, s)
                }
                execute(&mut g, &mut dm);
                assert!(!g.battlefield.contains(&token));
                let mut q = pending(&mut g);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Choose(true, Some(x))).unwrap();
                assert_eq!(g.stack.len(), 1);
                resolve(&mut g, true);
                assert_eq!(g.battlefield.contains(&x), gone)
            }
        }
        58656 => {
            let s = place(&mut g, A, &c.def);
            assert_eq!(g.current_colors(s), Some(ColorSet::COLORLESS));
            stage(&mut g, s, true, 1, vec![]);
            assert_eq!(life(&g, B), 19)
        }
        58687 => {
            for any in [false, true] {
                let mut g = table();
                for p in [A, B, C] {
                    place(&mut g, p, &named("Forest"));
                }
                let s = place(&mut g, A, &c.def);
                let e = entry(&g, s, false, 0, vec![]);
                g.push_to_stack(e);
                dm.watch.clear();
                dm.decline_a = true;
                dm.declined = !any;
                execute(&mut g, &mut dm);
                let mut seq = dm.watch.iter().map(|v| v.0).collect::<Vec<_>>();
                seq.dedup();
                assert_eq!(seq, vec![A, B, C]);
                assert_eq!(g.battlefield.contains(&s), !any);
                assert_eq!(g.battlefield.len(), if any { 1 } else { 4 });
            }
        }
        _ => unreachable!(),
    }
}
fn show(c: &Case) {
    let mut g = game();
    let mut dm = Picks::default();
    match c.id {
        58700 | 58703 => {
            let s = place(&mut g, A, &c.def);
            let x = place(&mut g, A, &named("Elvish Visionary"));
            let t = if c.id == 58703 {
                let y = body(&mut g, A);
                copy_as(&mut g, y, x);
                y
            } else {
                x
            };
            stage(&mut g, s, true, 1, vec![Target::Object(t)]);
            assert_eq!(g.current_name(s), g.current_name(x));
            assert!(g.current_subtypes(s).unwrap().contains(&Subtype::Robot));
            assert_eq!(count(&pending(&mut g), s), 0)
        }
        58706 => {
            let s = place(&mut g, A, &c.def);
            let key = g.object(s).unwrap().stable_id;
            grant(&mut g, s, S::flying());
            g.add_counters(s, PLUS, 2).unwrap();
            let aura = place(&mut g, A, &named("Holy Strength"));
            attach(&mut g, aura, s);
            start(&mut g, &[s]);
            stage(&mut g, s, true, 0, vec![]);
            sba(&mut g);
            let x = g.find_object_by_stable_id(key).unwrap();
            assert_ne!(s, x);
            assert!(g.is_face_down(x));
            assert_eq!(g.counter_count(x, PLUS), 0);
            assert!(!g.object_has_ability(x, &S::flying()));
            assert!(!g.battlefield.contains(&aura));
            assert!(
                !g.combat
                    .as_ref()
                    .unwrap()
                    .attackers
                    .iter()
                    .any(|a| a.creature == x)
            )
        }
        58710 => {
            let s = place(&mut g, A, &c.def);
            let p = power(&g, s);
            let e = entry(&g, s, true, 1, vec![]);
            g.push_to_stack(e);
            for i in [0, 1] {
                let mut h = g.clone();
                dm.mode = Some(i);
                execute(&mut h, &mut dm);
                assert_eq!(power(&h, s), p + if i == 0 { 1 } else { -1 })
            }
        }
        58737 => {
            for p in [A, B] {
                // A single legal card is selected automatically after the
                // may prompt. Give each player a genuine hand choice.
                let needle = g.create_object_from_definition(&named("Pithing Needle"), p, Zone::Hand);
                g.create_object_from_definition(&named("Forest"), p, Zone::Hand);
                dm.picks.push(needle);
            }
            cast(&mut g, &c.def);
            execute(&mut g, &mut dm);
            assert_eq!(g.battlefield.len(), 2);
            assert!(dm.picks.is_empty());
            assert!(g.battlefield.iter().all(|&id| g.chosen_named_option(id).is_some()));
            let seq = dm
                .watch
                .iter()
                .filter(|v| v.1 == 'c' || v.1 == 'o')
                .map(|v| v.0)
                .collect::<Vec<_>>();
            assert_eq!(seq, vec![A, B, A, B]);
        }
        58740..=58742 => {
            let x = body(&mut g, A);
            let y = body(&mut g, B);
            let w = place(&mut g, A, &named("Clever Lumimancer"));
            fill(&mut g, A, Zone::Library, 6);
            fund(&mut g, "1wuu");
            let opt = |g: &mut GameState| {
                let id = g.create_object_from_definition(&named("Opt"), A, Zone::Hand);
                do_action(g, id, &mut Picks::default());
                while g.stack.last().is_some_and(|e| e.is_ability) {
                    resolve(g, true)
                }
                resolve(g, true)
            };
            opt(&mut g);
            let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
            dm.ts = vec![Target::Object(x)];
            do_action(&mut g, id, &mut dm);
            if c.id == 58742 {
                opt(&mut g);
            }
            if c.id == 58740 {
                leave(&mut g, x)
            }
            let spells = if c.id == 58742 { 3 } else { 2 };
            let before = power(&g, w);
            while g.stack.last().is_some_and(|e| e.is_ability) {
                resolve(&mut g, false)
            }
            assert_eq!(g.stack.iter().filter(|e| !e.is_ability).count(), spells);
            let q = pending(&mut g);
            let triggers = count(&q, w)
                + g.stack
                    .iter()
                    .filter(|e| e.is_ability && e.object_id == w)
                    .count();
            if c.id == 58741 {
                assert_eq!(triggers, 1);
                assert!(power(&g, w) >= before);
            }
            push(&mut g, q, &mut dm);
            resolve_all(&mut g);
            assert_eq!(g.counter_count(y, PLUS), 0);
            if c.id != 58740 {
                assert_eq!(g.counter_count(x, PLUS), spells as u32)
            }
        }
        58754 => {
            let x = body(&mut g, B);
            let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(
                StackEntry::new(s, A).with_targets(vec![Target::Object(x), Target::Player(B)]),
            );
            leave(&mut g, x);
            resolve(&mut g, true);
            assert_eq!(life(&g, B), 19)
        }
        _ => unreachable!(),
    }
}
fn shredder(c: &Case) {
    let mut g = game();
    let mut dm = Picks::default();
    match c.id {
        58765..=58768 => {
            let mut g = table();
            let s = place(&mut g, A, &c.def);
            let v = body(&mut g, A);
            let n = power(&g, s);
            g.add_counters(s, PLUS, 2).unwrap();
            grant(&mut g, s, S::flying());
            let q = start(&mut g, &[s]);
            trig(&mut g, q, s, None, 1);
            if c.id == 58765 {
                leave(&mut g, s)
            } else if c.id == 58766 {
                copy_as(&mut g, s, v)
            }
            resolve(&mut g, true);
            let y = *g.battlefield.last().unwrap();
            assert_ne!(y, v);
            assert!(g.is_tapped(y));
            assert_eq!(g.counter_count(y, PLUS), 0);
            assert!(!g.object_has_ability(y, &S::flying()));
            assert!(
                g.combat
                    .as_ref()
                    .unwrap()
                    .attackers
                    .iter()
                    .any(|a| a.creature == y && a.target == At::Player(C))
            );
            if c.id == 58766 {
                assert_eq!(power(&g, y), 3);
                assert_eq!(g.current_name(y), g.current_name(v))
            } else {
                assert_eq!(power(&g, y), n);
                assert_eq!(g.current_name(y).unwrap(), c.name);
                if c.id == 58767 {
                    block(&mut g, &[]);
                    let q = damage_step(&mut g, false);
                    let life_c = life(&g, C);
                    trig(&mut g, q, y, None, 1);
                    resolve(&mut g, true);
                    assert_eq!(life(&g, C), life_c / 2)
                }
            }
        }
        58774 => {
            let x = g.create_object_from_definition(&named("Opt"), A, Zone::Graveyard);
            let y = g.create_object_from_definition(&named("Ponder"), A, Zone::Graveyard);
            spell(
                &mut g,
                &c.def,
                A,
                vec![Target::Object(x), Target::Object(y)],
            );
            assert_eq!(hand(&g, A), 1);
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            assert_eq!(g.exile.len(), 1)
        }
        58785 => {
            let s = place(&mut g, A, &c.def);
            let x = place(&mut g, A, &named("Kaalia of the Vast"));
            g.create_object_from_definition(&named("Shivan Dragon"), A, Zone::Hand);
            for _ in 0..6 {
                let l = place(&mut g, A, &named("Forest"));
                g.tap(l)
            }
            let q = start(&mut g, &[x]);
            trig(&mut g, q.clone(), x, None, 1);
            execute(&mut g, &mut dm);
            assert_eq!(g.combat.as_ref().unwrap().attackers.len(), 2);
            trig(&mut g, q, s, None, 1);
            execute(&mut g, &mut dm);
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&i| g.object(i).unwrap().name == "Forest" && !g.is_tapped(i))
                    .count(),
                2
            )
        }
        58799 => {
            let x = g.create_object_from_definition(&named("Forest"), A, Zone::Graveyard);
            let key = g.object(x).unwrap().stable_id;
            fill(&mut g, A, Zone::Graveyard, 1);
            fund(&mut g, "b");
            for pay in [true, false] {
                dm.declined = !pay;
                dm.prefer = Some(x);
                let s = g.create_object_from_definition(&c.def, A, Zone::Stack);
                g.push_to_stack(StackEntry::new(s, A).with_targets(vec![Target::Player(B)]));
                execute(&mut g, &mut dm);
                assert_eq!(
                    g.player(A)
                        .unwrap()
                        .hand
                        .contains(&g.find_object_by_stable_id(key).unwrap()),
                    !pay
                )
            }
        }
        58856 => {
            let s = place(&mut g, A, &c.def);
            let y = body(&mut g, A);
            fill(&mut g, A, Zone::Library, 5);
            let q = start(&mut g, &[s, y]);
            trig(&mut g, q, s, None, 1);
            grant(&mut g, y, S::flying());
            execute(&mut g, &mut dm);
            assert_eq!(dm.scry, 2)
        }
        58858 => {
            let s = place(&mut g, A, &c.def);
            fill(&mut g, B, Zone::Library, 2);
            let q = start(&mut g, &[s]);
            trig(&mut g, q, s, None, 1);
            for yes in [false, true] {
                let mut h = g.clone();
                resolve(&mut h, yes);
                assert_eq!(hand(&h, B), usize::from(yes))
            }
        }
        58897 => {
            for p in [2, 3] {
                let mut g = table();
                place(&mut g, C, &c.def);
                let x = creature(&mut g, "Guest", p, 3);
                g.remove_summoning_sickness(x);
                let b = body(&mut g, B);
                start(&mut g, &[x]);
                g.turn.step = Some(Step::DeclareBlockers);
                assert_eq!(
                    ironsmith::combat_state::declare_blockers(
                        &g,
                        &mut g.combat.clone().unwrap(),
                        vec![(b, x)]
                    )
                    .is_ok(),
                    p == 3
                )
            }
        }
        _ => unreachable!(),
    }
}
fn quest(c: &Case) {
    for n in 0..3 {
        let mut g = game();
        faces(&mut g, c);
        let s = place(&mut g, A, &c.faces[0]);
        let mut dm = Picks::default();
        let mut x = None;
        match c.id {
            58906 => {
                fill(&mut g, A, Zone::Graveyard, if n == 0 { 7 } else { 8 });
                x = Some(g.player(A).unwrap().graveyard[0])
            }
            58915 => {
                let d = if n == 0 { named("Forest") } else { unit() };
                g.create_object_from_definition(&d, A, Zone::Library);
                let q = step(&mut g, true);
                trig(&mut g, q, s, None, 1);
                execute(&mut g, &mut dm);
                assert_eq!(
                    g.current_name(s).unwrap().as_str(),
                    c.faces[usize::from(n > 0)].card.name.as_str()
                );
                if n > 0 {
                    assert_eq!(g.current_colors(s), Some(ColorSet::COLORLESS));
                    assert!(g.current_card_types(s).unwrap().contains(&T::Land))
                }
                continue;
            }
            58924 => {
                let mut d = CardDefinitionBuilder::new(CardId::new(), "Treasure")
                    .card_types(vec![T::Artifact])
                    .subtypes(vec![Subtype::Treasure])
                    .build();
                d.card.is_token = true;
                for _ in 0..2 {
                    place(&mut g, A, &d);
                }
                let y = body(&mut g, B);
                if n > 0 {
                    g.move_object_by_effect(y, Zone::Graveyard).unwrap();
                } else {
                    x = Some(y)
                }
            }
            58942 => {
                for _ in 0..if n == 0 { 3 } else { 4 } {
                    x = Some(place(&mut g, A, &named("Storm Crow")))
                }
            }
            _ => unreachable!(),
        }
        let q = if c.id == 58942 {
            g.turn.phase = Phase::FirstMain;
            g.turn.step = None;
            g.mark_main_phase_started();
            let mut q = TriggerQueue::new();
            ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
            q
        } else {
            step(&mut g, false)
        };
        trig(&mut g, q, s, None, usize::from(n > 0));
        if c.id == 58924 && n == 0 {
            g.move_object_by_effect(x.unwrap(), Zone::Graveyard)
                .unwrap();
            assert_eq!(count(&pending(&mut g), s), 0)
        } else if n == 1 && c.id != 58924 {
            leave(&mut g, x.unwrap())
        }
        resolve_all(&mut g);
        let transformed = n == 2 || (c.id == 58924 && n == 1);
        assert_eq!(
            g.current_name(s).unwrap().as_str(),
            c.faces[usize::from(transformed)].card.name.as_str()
        );
    }
}
fn siege(c: &Case) {
    let mut g = game();
    let mut dm = Picks::default();
    match c.id {
        58906 | 58915 | 58924 | 58942 => quest(c),
        58948 => {
            let s = place(&mut g, A, &c.def);
            let x = body(&mut g, B);
            start(&mut g, &[s]);
            let q = block(&mut g, &[(x, s)]);
            trig(&mut g, q, s, None, 1);
            change(&mut g, s, Modification::RemoveAllAbilities);
            resolve(&mut g, true);
            assert_eq!(power(&g, x), 2)
        }
        58964 => {
            let s = place(&mut g, A, &c.def);
            let x = g.create_object_from_definition(&unit(), A, Zone::Library);
            fill(&mut g, A, Zone::Library, 2);
            assert_ne!(g.player(A).unwrap().library.last(), Some(&x));
            g.move_object_by_effect(x, Zone::Graveyard).unwrap();
            let q = pending(&mut g);
            trig(&mut g, q, s, None, 1);
            resolve(&mut g, true);
            assert_eq!(g.battlefield.len(), 2)
        }
        58971 => {
            for n in 0..3 {
                let mut g = game();
                let s = place(&mut g, A, &c.def);
                let y = body(&mut g, A);
                let a = body(&mut g, B);
                let b = body(&mut g, B);
                start(&mut g, &[s, y]);
                block(&mut g, &[(a, s), (b, y)]);
                g.turn.step = Some(Step::CombatDamage);
                let co = g.combat.clone().unwrap();
                for i in 0..2 {
                    let ask = ironsmith::game_loop::next_combat_damage_assignment_prompt(
                        &g, &co, false, None,
                    )
                    .expect("independent assignment decision");
                    let blocker = if ask.source == s {
                        a
                    } else {
                        assert_eq!(ask.source, y);
                        b
                    };
                    let target = if i < n {
                        Target::Player(B)
                    } else {
                        Target::Object(blocker)
                    };
                    let alloc = [(target, ask.total)];
                    ask.validate(&g, &alloc).unwrap();
                    ask.record(&mut g, &alloc);
                }
                ironsmith::execute_combat_damage_step_with_dm(&mut g, &co, false, &mut dm);
                assert_eq!(
                    usize::from(g.damage_on(a) == 0) + usize::from(g.damage_on(b) == 0),
                    n
                );
                let dealt = if g.damage_on(a) == 0 { power(&g, s) } else { 0 }
                    + if g.damage_on(b) == 0 { power(&g, y) } else { 0 };
                assert_eq!(life(&g, B), 20 - dealt)
            }
        }
        58979..=58982 => {
            let s = place(&mut g, A, &c.def);
            let x = body(&mut g, A);
            grant(&mut g, x, S::vigilance());
            grant(&mut g, s, S::vigilance());
            let n = power(&g, s);
            let q = start(&mut g, &[s, x]);
            trig(&mut g, q, s, None, 1);
            assert!(!g.is_tapped(s) && !g.is_tapped(x));
            execute(&mut g, &mut dm);
            assert!(g.is_tapped(s) && g.is_tapped(x));
            assert!(g.stack.is_empty());
            assert_eq!(g.combat.as_ref().unwrap().attackers.len(), 2);
            assert_eq!(power(&g, s), n + 2);
            g.untap(s);
            leave(&mut g, x);
            assert_eq!(power(&g, s), n + 2)
        }
        58991 => {
            let x = place(&mut g, A, &named("Mountain"));
            spell(&mut g, &c.def, A, vec![Target::Object(x)]);
            ironsmith::turn::execute_cleanup_step(&mut g);
            g.next_turn();
            g.refresh_continuous_state().unwrap();
            assert_eq!(power(&g, x), 3);
            assert_eq!(g.current_subtypes(x).unwrap(), vec![Subtype::Mountain])
        }
        58993 => replicate(&c.def),
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "shelob" => shelob(c),
        "shield" => shield(c),
        "shimmer" => shimmer(c),
        "show" => show(c),
        "shredder" => shredder(c),
        "siege" => siege(c),
        _ => unreachable!(),
    }
}

use ironsmith::{EffectContext, OptionalCostsPaid, events::SpellCastEvent, triggers::TriggerEvent};
fn record(g: &mut GameState, id: ObjectId, who: PlayerId, zone: Zone) -> TriggerEvent {
    // Directly assembling a completed cast bypasses priority_mana's
    // snapshot of the original spell. Preserve the targets and optional
    // payments so a copy trigger can still read them after a counter.
    let entry = g.stack.last().unwrap().clone();
    assert_eq!(entry.object_id, id);
    assert!(!entry.is_ability);
    g.record_resolving_spell_lki(&entry);
    assert!(g.turn_store.cast_spell_lki.contains_key(&id));
    let event = TriggerEvent::new(
        SpellCastEvent::from_completed_cast(id, who, zone, g),
        Default::default(),
    );
    g.turn_store.turn_history.record_event(&event, None, None);
    event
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

// The ruling names Shattering Spree even though it is attached to Siege of
// Towers. Check the same paid-replicate route with both compiled spells.
fn replicate(d: &CardDefinition) {
    for def in [d, &named("Shattering Spree")] {
        let mut g = game();
        let x = place(
            &mut g,
            A,
            &if def.card.name == "Shattering Spree" {
                named("Bonesplitter")
            } else {
                named("Mountain")
            },
        );
        let spell = g.create_object_from_definition(def, A, Zone::Stack);
        let i = def
            .optional_costs
            .iter()
            .position(|v| v.kind == ironsmith_core::OptionalCostKind::Replicate)
            .unwrap();
        let mut paid = OptionalCostsPaid::from_costs(&def.optional_costs);
        paid.pay_times(i, 2);
        g.object_mut(spell).unwrap().optional_costs_paid = paid.clone();
        let e = StackEntry::new(spell, A)
            .with_optional_costs_paid(paid)
            .with_targets(vec![Target::Object(x)]);
        g.push_to_stack(e);
        let ev = record(&mut g, spell, A, Zone::Hand);
        let mut q = TriggerQueue::new();
        for t in ironsmith::check_triggers(&g, &ev) {
            if t.source == spell {
                q.add(t);
            }
        }
        push(&mut g, q, &mut Picks::default());
        assert_eq!(g.stack.len(), 2);
        counter(&mut g, spell);
        resolve(&mut g, false);
        assert_eq!(g.stack.len(), 2);
    }
}
