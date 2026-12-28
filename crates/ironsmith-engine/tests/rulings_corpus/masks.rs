//! Resolve copy programs using real copiable donors and compare identity,
//! temporary modifications, triggered abilities, and replacement effects.
use super::*;
use ironsmith::{
    AbilityKind, DecisionMaker, ObjectKind, StackEntry, Step, Subtype, Supertype, Target,
    TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        generate_and_queue_step_triggers, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    rules::state_based::apply_state_based_actions_with,
    static_abilities::StaticAbilityId as K,
};
const BF: Zone = Zone::Battlefield;
const PLUS: CounterType = CounterType::PlusOnePlusOne;
struct Pick(ObjectId, bool);
impl DecisionMaker for Pick {
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if c.requirements.len() == 1
            && c.requirements[0]
                .legal_targets
                .contains(&Target::Object(self.0))
        {
            return vec![Target::Object(self.0)];
        }
        First.decide_targets(g, c)
    }
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        self.1
    }
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if !self.1 {
            if let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.description == "Don't copy")
            {
                return vec![o.index];
            }
        }
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.object_id == Some(self.0))
        {
            return vec![o.index];
        }
        c.options
            .iter()
            .filter(|o| o.legal)
            .take(c.min)
            .map(|o| o.index)
            .collect()
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if !self.1 && c.min == 0 {
            return vec![];
        }
        if c.min <= 1 && c.candidates.iter().any(|o| o.legal && o.id == self.0) {
            return vec![self.0];
        }
        First.decide_objects(g, c)
    }
}
fn card(name: &str) -> CardDefinition {
    subject(&json!({"route":name.to_lowercase().replace(' ',"-"),"faces":[name]})).remove(0)
}
fn enter(g: &mut GameState, d: &CardDefinition, pick: ObjectId, yes: bool) -> ObjectId {
    let hand = g.create_object_from_definition(d, A, Zone::Hand);
    let s = g.object(hand).unwrap().stable_id;
    let step = g
        .move_object_with_etb_processing_with_dm(hand, Zone::Battlefield, &mut Pick(pick, yes))
        .unwrap();
    assert!(!step.pending && step.programs.is_empty());
    let x = g.find_object_by_stable_id(s).unwrap();
    assert!(g.battlefield.contains(&x));
    x
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}

fn tokens(g: &GameState) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&id| g.object(id).unwrap().kind == ObjectKind::Token)
        .collect()
}

fn resolve(g: &mut GameState, x: ObjectId) {
    resolve_stack_entry_with(g, &mut Pick(x, true))
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn pt(g: &GameState, x: ObjectId) -> (i32, i32) {
    (
        g.calculated_power(x).unwrap(),
        g.calculated_toughness(x).unwrap(),
    )
}
fn put(g: &mut GameState, d: &CardDefinition, z: Zone) -> ObjectId {
    g.create_object_from_definition(d, A, z)
}
fn ability(g: &GameState, x: ObjectId, trigger: bool, n: usize) -> StackEntry {
    let (i, p) = g
        .current_abilities(x)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(t) if !trigger => Some((i, t.effects)),
            AbilityKind::Triggered(t) if trigger => Some((i, t.effects)),
            _ => None,
        })
        .nth(n)
        .unwrap();
    let obj = g.object(x).unwrap();
    StackEntry::ability(x, A, p)
        .with_ability_index(i)
        .with_source_info(obj.stable_id, obj.name.to_string())
}
fn refresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap();
    g.update_cant_effects();
}
const GY: Zone = Zone::Graveyard;
fn cast(g: &mut GameState, d: &CardDefinition, target: Option<ObjectId>, pick: ObjectId) {
    let s = put(g, d, Zone::Stack);
    let mut e = StackEntry::new(s, A);
    e.targets = target.into_iter().map(Target::Object).collect();
    g.push_to_stack(e);
    resolve(g, pick);
}
fn top(g: &mut GameState, x: ObjectId) {
    let mut q = pending(g);
    q.entries.retain(|e| e.source == x);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn count(g: &GameState, x: ObjectId, trig: bool) -> usize {
    g.current_abilities(x)
        .unwrap()
        .iter()
        .filter(|a| match &a.kind {
            AbilityKind::Activated(_) => !trig,
            AbilityKind::Triggered(_) => trig,
            _ => false,
        })
        .count()
}
fn gain(g: &mut GameState, x: ObjectId, n: u32) {
    g.add_counters(x, PLUS, n).unwrap();
    refresh(g);
}
struct Form(ObjectId, &'static str);
impl DecisionMaker for Form {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        true
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.description.contains(self.1))
        {
            vec![o.index]
        } else {
            Pick(self.0, true).decide_options(g, c)
        }
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        Pick(self.0, true).decide_objects(g, c)
    }
}
fn form(
    g: &mut GameState,
    d: &CardDefinition,
    pick: Option<ObjectId>,
    label: &'static str,
) -> ObjectId {
    let x = put(g, d, Zone::Hand);
    let key = g.object(x).unwrap().stable_id;
    let r = g
        .move_object_with_etb_processing_with_dm(x, BF, &mut Form(pick.unwrap_or(x), label))
        .unwrap();
    assert!(!r.pending && r.programs.is_empty());
    refresh(g);
    let t = g.find_object_by_stable_id(key).unwrap();
    assert!(g.battlefield.contains(&t));
    t
}
fn entry(c: &Case) {
    let mut g = game();
    if matches!(c.id, 13419 | 50081 | 50104) {
        for z in [Zone::Hand, Zone::Library, GY, Zone::Stack] {
            let x = put(&mut g, &c.def, z);
            assert_eq!(pt(&g, x), (0, 0));
            for k in [K::Defender, K::Flying, K::Vigilance] {
                assert!(!g.current_has_static_ability_id(x, k));
            }
        }
    } else {
        let aqua = matches!(c.id, 2746..=2748);
        let corrupt = matches!(c.id, 13416 | 13417);
        let label = if aqua {
            "1/5"
        } else if corrupt {
            "0/12"
        } else {
            "2/2"
        };
        let x = form(&mut g, &c.def, None, label);
        let shape = pt(&g, x);
        if c.id == 43296 {
            assert!(matches!(shape, (5, 2) | (2, 5)));
        } else {
            assert_eq!(
                shape,
                if aqua {
                    (1, 5)
                } else if corrupt {
                    (0, 12)
                } else {
                    (2, 2)
                }
            );
        }
        if matches!(c.id, 2746 | 13416 | 50079 | 50102) {
            let y = form(
                &mut g,
                &card("Clone"),
                Some(x),
                if aqua { "5/1" } else { "3/3" },
            );
            assert_eq!(pt(&g, y), if aqua { (5, 1) } else { (3, 3) });
            assert_eq!(g.current_name(y), g.current_name(x));
            if !aqua {
                assert!(g.current_has_static_ability_id(y, K::Flying));
            }
            if corrupt {
                assert!(g.current_has_static_ability_id(y, K::Defender));
            }
        } else if c.id == 2748 {
            assert!(g.stack.is_empty());
            assert!(pending(&mut g).entries.is_empty());
        } else {
            let y = creature(&mut g, "Change", 4, 4);
            cast(&mut g, &card("Cytoshape"), Some(y), x);
            assert_eq!(g.current_name(y), g.current_name(x));
            assert_eq!(pt(&g, y), shape);
            for k in [K::Flying, K::Haste, K::Defender] {
                assert_eq!(
                    g.current_has_static_ability_id(x, k),
                    g.current_has_static_ability_id(y, k)
                );
            }
        }
    }
}
fn board(c: &Case) {
    let mut g = game();
    let a = put(&mut g, &card("Runeclaw Bear"), BF);
    match c.id {
        15040 => {
            let x = put(&mut g, &card("Blinkmoth Nexus"), BF);
            let e = ability(&g, x, false, 1);
            g.push_to_stack(e);
            resolve(&mut g, x);
            assert!(g.current_is_creature(x));
            cast(&mut g, &c.def, Some(a), x);
            assert!(g.current_has_card_type(a, CardType::Land));
            assert!(!g.current_is_creature(a));
            assert_eq!(g.current_name(a), g.current_name(x));
        }
        41552 => {
            let x = put(&mut g, &c.def, BF);
            gain(&mut g, a, 2);
            cast(&mut g, &card("Cytoshape"), Some(a), x);
            assert_eq!(g.current_name(a), g.current_name(x));
            assert_eq!(g.counter_count(a, PLUS), 2);
        }
        22256 => {
            let eye = put(&mut g, &c.def, BF);
            let b = token_clone(&mut g, a);
            assert_eq!(g.current_name(b), g.current_name(a));
            top(&mut g, eye);
            resolve(&mut g, b);
            assert!(!g.battlefield.contains(&a));
            assert!(g.battlefield.contains(&b));
        }
        29087 | 29089 => {
            let _ = put(&mut g, &c.def, BF);
            let h = put(&mut g, &card("Savannah Lions"), BF);
            let v = put(&mut g, &card("Benalish Hero"), BF);
            assert!(g.current_has_subtype(v, Subtype::Human));
            for (t, n) in [(v, 0), (h, 1)] {
                let b = enter(&mut g, &card("Clone"), t, true);
                assert_eq!(g.current_name(t), g.current_name(b));
                assert_eq!(g.counter_count(b, PLUS), n);
            }
            if c.id == 29087 {
                let b = enter(&mut g, &card("Runeclaw Bear"), a, true);
                assert_eq!(g.counter_count(b, PLUS), 1);
            }
        }
        61000 => {
            let x = put(&mut g, &c.def, BF);
            cast(&mut g, &card("Sprout"), None, a);
            let token = tokens(&g)[0];
            assert!(!pending(&mut g).entries.iter().any(|e| e.source == x));
            put(&mut g, &card("Forest"), Zone::Library);
            let b = token_clone(&mut g, token);
            assert_ne!(g.object(b).unwrap().kind, ObjectKind::Token);
            assert!(g.current_has_subtype(b, Subtype::Saproling));
            top(&mut g, x);
            resolve(&mut g, x);
            assert_eq!(g.player(A).unwrap().hand.len(), 1);
        }
        _ => unreachable!(),
    }
}
fn grave(c: &Case) {
    let mut g = game();
    let x = put(&mut g, &c.def, BF);
    if matches!(c.id, 38167 | 38169 | 38170) {
        let s = g.create_object_from_definition(&card("Sprout"), B, Zone::Stack);
        g.push_to_stack(StackEntry::new(s, B));
        resolve(&mut g, x);
        let tok = tokens(&g)[0];
        assert_eq!(g.object(tok).unwrap().owner, B);
        cast(&mut g, &card("Murder"), Some(tok), tok);
        assert!(!g.battlefield.contains(&tok));
        assert!(!pending(&mut g).entries.iter().any(|e| e.source == x));
        let donor = g.create_object_from_definition(&card("Elvish Visionary"), B, BF);
        let dead = if c.id == 38169 {
            let s = g.create_object_from_definition(&card("Clone"), B, Zone::Stack);
            let key = g.object(s).unwrap().stable_id;
            g.push_to_stack(StackEntry::new(s, B));
            resolve(&mut g, donor);
            let y = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(g.current_name(y), g.current_name(donor));
            let _ = pending(&mut g);
            y
        } else {
            donor
        };
        let key = g.object(dead).unwrap().stable_id;
        cast(&mut g, &card("Murder"), Some(dead), dead);
        top(&mut g, x);
        let gy = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(g.object(gy).unwrap().zone, GY);
        if c.id == 38169 {
            g.move_object_by_effect(gy, Zone::Exile).unwrap();
        }
        resolve(&mut g, gy);
        assert_eq!(pt(&g, x), if c.id == 38169 { (0, 0) } else { (1, 1) });
        assert!(
            g.current_name(x)
                .is_some_and(|n| n.eq_ignore_ascii_case(&c.name))
        );
        assert!(!pending(&mut g).entries.iter().any(|e| e.source == x));
    } else {
        let familiar = matches!(c.id, 38173 | 38176 | 38178);
        let land = matches!(c.id, 58535 | 58536 | 58538);
        let before = matches!(c.id, 38173 | 38952 | 58535);
        let etb = matches!(c.id, 38178 | 58536);
        let n = if etb {
            "Elvish Visionary"
        } else {
            "Hill Giant"
        };
        let prior = put(&mut g, &card(n), BF);
        gain(&mut g, prior, 5);
        g.tap(prior);
        let y = g.move_object_by_effect(prior, GY).unwrap();
        if land {
            for extra in ["Opt", "Forest", "Sol Ring"] {
                put(&mut g, &card(extra), GY);
            }
        }
        if before {
            gain(&mut g, x, 2);
            if !land {
                cast(&mut g, &card("Giant Growth"), Some(x), x);
            }
        }
        let mut e = ability(&g, x, familiar, usize::from(!familiar));
        if !familiar {
            e.targets = vec![Target::Object(y)];
            if !land {
                e = e.with_x(4);
            }
        }
        g.push_to_stack(e);
        resolve(&mut g, y);
        assert_eq!(g.current_name(x).as_deref(), Some(n));
        let delta = (if before { if land { 2 } else { 5 } } else { 0 }) + i32::from(familiar);
        let p = if etb { 1 } else { 3 };
        assert_eq!(pt(&g, x), (p + delta, p + delta));
        assert!(!g.is_tapped(x));
        if !land && !familiar {
            assert!(g.current_has_static_ability_id(x, K::Flying));
        }
        if etb {
            assert!(!pending(&mut g).entries.iter().any(|e| e.source == x));
        }
    }
}
fn token_clone(g: &mut GameState, t: ObjectId) -> ObjectId {
    let x = put(g, &card("Clone"), Zone::Stack);
    let key = g.object(x).unwrap().stable_id;
    g.push_to_stack(StackEntry::new(x, A));
    resolve(g, t);
    g.find_object_by_stable_id(key).unwrap()
}
fn copy(c: &Case) {
    let mut g = game();
    let x = if c.id == 46605 {
        // Resolve an actual planeswalker spell so this is a new permanent.
        let id = put(&mut g, &c.def, Zone::Stack);
        let key = g.object(id).unwrap().stable_id;
        g.push_to_stack(StackEntry::new(id, A));
        resolve(&mut g, id);
        g.find_object_by_stable_id(key).unwrap()
    } else {
        put(&mut g, &c.def, BF)
    };
    let id = c.id;
    let echo = matches!(id, 16143 | 16144 | 16151 | 16152);
    let irma = matches!(id, 34381 | 34383 | 34384);
    let trick = matches!(id, 46605..=46610);
    let ring = matches!(id, 46596 | 46602 | 46603);
    let silent = matches!(id, 59138..=59143);
    let dino = matches!(id, 64108 | 64111);
    let gardens = matches!(id, 67274 | 67275);
    let zygon = matches!(id, 77028..=77031);
    let etb = matches!(id, 34381 | 43856 | 46602 | 59142 | 77030);
    let legend = id == 64108;
    let donor = if legend {
        subject(&json!({"route":"ghalta-primal-hunger","faces":["Ghalta, Primal Hunger"]}))
            .remove(0)
    } else {
        card(if dino {
            "Colossal Dreadmaw"
        } else if gardens {
            "Ornithopter"
        } else if etb {
            "Elvish Visionary"
        } else if id == 46605 {
            "Llanowar Elves"
        } else {
            "Hill Giant"
        })
    };
    let donor_id = put(&mut g, &donor, BF);
    let y = if matches!(
        id,
        16144 | 34383 | 43850 | 46596 | 46607 | 59138 | 64111 | 67274
    ) {
        enter(&mut g, &card("Clone"), donor_id, true)
    } else if id == 77029 {
        cast(&mut g, &card("Sprout"), None, x);
        tokens(&g)[0]
    } else {
        donor_id
    };
    let (p, t) = pt(&g, y);
    let name = g.current_name(y);
    let _ = pending(&mut g);
    if matches!(id, 16143 | 34384 | 46608 | 67275 | 73800 | 77031) {
        gain(&mut g, y, 3);
        g.tap(y);
    }
    if id == 16151 {
        gain(&mut g, x, 3);
        cast(&mut g, &card("Giant Growth"), Some(x), x);
    }
    if echo {
        put(&mut g, &card("Forest"), Zone::Library);
    }
    if (ring || trick) && id != 46605 {
        g.add_counters(x, CounterType::Loyalty, 4).unwrap();
    }
    let loyalty = g.counter_count(x, CounterType::Loyalty);
    let mut e = ability(
        &g,
        x,
        !(trick || gardens || zygon || id == 73800),
        if gardens { 2 } else { usize::from(trick) },
    );
    if !echo {
        e.targets = vec![Target::Object(y)];
    }
    if gardens {
        e = e.with_x(0);
    }
    if silent {
        e.chosen_modes = Some(vec![2]);
    }
    if id == 43857 {
        let mut b = e.clone();
        let another = put(&mut g, &card("Runeclaw Bear"), BF);
        b.targets = vec![Target::Object(another)];
        g.push_to_stack(b);
    }
    if dino {
        g.remove_summoning_sickness(x);
        g.mark_combat_phase_started();
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        let mut combat = ironsmith::CombatState::default();
        let mut q = TriggerQueue::new();
        ironsmith::apply_attacker_declarations(
            &mut g,
            &mut combat,
            &mut q,
            &[ironsmith::AttackerDeclaration {
                creature: x,
                target: ironsmith::AttackTarget::Player(B),
            }],
        )
        .unwrap();
        g.combat = Some(combat);
        q.entries.retain(|a| a.source == x);
        assert_eq!(q.entries.len(), 1);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Pick(y, true)).unwrap();
        assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(y)]);
    } else {
        g.push_to_stack(e);
    }
    if matches!(id, 43852 | 46606 | 59139) {
        g.move_object_by_effect(y, GY).unwrap();
    }
    resolve(&mut g, y);
    if matches!(id, 43852 | 46606 | 59139) {
        assert!(
            g.current_name(x)
                .is_some_and(|n| n.eq_ignore_ascii_case(&c.name))
        );
        if trick {
            cast(&mut g, &card("Lightning Bolt"), Some(x), x);
            assert_eq!(g.counter_count(x, CounterType::Loyalty), loyalty - 3);
        } else {
            assert_eq!(count(&g, x, true), 1);
        }
    } else if id == 73800 {
        assert_eq!(pt(&g, x), (7, 5));
        assert_eq!(count(&g, x, true), 0);
        assert_eq!(count(&g, x, false), 1);
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::BeginCombat);
        let mut q = TriggerQueue::new();
        generate_and_queue_step_triggers(&mut g, &mut q);
        assert!(!q.entries.iter().any(|e| e.source == x));
    } else {
        let delta = if id == 16151 { 6 } else { i32::from(irma) };
        assert_eq!(pt(&g, x), (p + delta, t + delta));
        if irma || dino {
            assert!(
                g.current_name(x)
                    .is_some_and(|n| n.eq_ignore_ascii_case(&c.name))
            );
            assert!(count(&g, x, true) >= 1);
            if legend {
                assert!(g.current_has_supertype(x, Supertype::Legendary));
                apply_state_based_actions_with(&mut g, &mut First).unwrap();
                assert!(g.battlefield.contains(&x) && g.battlefield.contains(&y));
            }
        } else {
            assert_eq!(g.current_name(x), name);
        }
        assert_eq!(g.is_tapped(x), dino);
        if etb {
            assert!(!pending(&mut g).entries.iter().any(|e| e.source == x));
        }
        if id == 16152 || id == 59143 {
            assert!(g.current_abilities(x).unwrap().is_empty());
        }
        if id == 16152 {
            ironsmith::turn::execute_cleanup_step(&mut g);
            refresh(&mut g);
            assert_eq!(count(&g, x, true), 1);
        }
        if id == 43857 {
            assert_eq!(count(&g, x, true), 1);
            resolve(&mut g, x);
            assert_eq!(pt(&g, x), (2, 2));
            assert_eq!(count(&g, x, true), 1);
        }
        if ring || trick {
            assert!(!g.current_has_card_type(x, CardType::Planeswalker));
            assert!(g.current_is_creature(x));
            if ring {
                assert!(g.current_has_static_ability_id(x, K::Hexproof));
                assert_eq!(count(&g, x, false), 0);
            }
            if matches!(id, 46603 | 46610) {
                cast(&mut g, &card("Shock"), Some(x), x);
                assert_eq!(g.counter_count(x, CounterType::Loyalty), loyalty);
                if ring {
                    assert_eq!(g.damage_on(x), 2);
                }
            }
            if id == 46605 {
                assert!(!ironsmith::can_attack(g.object(x).unwrap(), &g));
                g.remove_summoning_sickness(x);
                assert!(ironsmith::can_attack(g.object(x).unwrap(), &g));
            }
        }
        if id == 77028 {
            let v = token_clone(&mut g, x);
            assert_eq!(g.current_name(v), name);
            assert_eq!(pt(&g, v), (p, t));
        }
        if id == 77029 {
            assert_ne!(g.object(x).unwrap().kind, ObjectKind::Token);
            assert!(g.current_has_subtype(x, Subtype::Saproling));
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "entry" => entry(c),
        "board" => board(c),
        "grave" => grave(c),
        "copy" => copy(c),
        _ => unreachable!(),
    }
}
