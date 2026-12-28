//! Check which values are inherited by later copies and which expire.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, DecisionMaker, LegalAction, ObjectKind, StackEntry, StaticAbility, Step, Subtype,
    Supertype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    game_loop::{
        generate_and_queue_step_triggers, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    rules::state_based::{apply_state_based_actions_with, get_legend_rule_specs},
    turn::execute_cleanup_step,
};
const BF: Zone = Zone::Battlefield;
const P: CounterType = CounterType::PlusOnePlusOne;
#[derive(Default)]
struct Pick {
    choice: Option<ObjectId>,
    target: Option<Target>,
    decline: bool,
}
impl Pick {
    fn choose(x: ObjectId) -> Self {
        Self {
            choice: Some(x),
            ..Default::default()
        }
    }
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        !self.decline && c.can_accept
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if let Some(id) = self.choice
            && c.candidates.iter().any(|v| v.legal && v.id == id)
        {
            return vec![id];
        }
        First.decide_objects(g, c)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(t) = self.target.clone() {
            assert!(c.requirements[0].legal_targets.contains(&t));
            vec![t]
        } else {
            First.decide_targets(g, c)
        }
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if let Some(v) = c.options.iter().find(|v| {
            v.legal
                && if self.decline {
                    v.description == "Don't copy"
                } else {
                    self.choice.is_some() && v.object_id == self.choice
                }
        }) {
            return vec![v.index];
        }
        First.decide_options(g, c)
    }
}
fn d(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().split(|c:char|!c.is_ascii_alphanumeric()).filter(|s|!s.is_empty()).collect::<Vec<_>>().join("-"),"faces":[n]})).remove(0)
}
fn add(g: &mut GameState, n: &str, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(&d(n), p, BF)
}
fn same(g: &GameState, x: ObjectId, n: &str) {
    assert_eq!(g.current_name(x).as_deref(), Some(n));
}
fn resolve(g: &mut GameState, mut dm: Pick) {
    resolve_stack_entry_with(g, &mut dm)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn pop(g: &mut GameState) {
    resolve(g, Pick::default())
}
fn play(g: &mut GameState, def: &CardDefinition, ts: &[ObjectId], dm: Pick) -> ObjectId {
    let x = g.create_object_from_definition(def, A, Zone::Stack);
    let key = g.object(x).unwrap().stable_id;
    let mut e = StackEntry::new(x, A);
    e.targets = ts.iter().copied().map(Target::Object).collect();
    if ts.len() > 1 {
        let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            g,
            def.spell_effect.as_ref().unwrap(),
            A,
            Some(x),
            None,
        );
        e.target_assignments =
            ironsmith::game_loop::build_target_assignments(&req, &e.targets, 0).unwrap();
    }
    g.push_to_stack(e);
    resolve(g, dm);
    g.find_object_by_stable_id(key).unwrap()
}
fn boost(g: &mut GameState, x: ObjectId) {
    play(g, &d("Giant Growth"), &[x], Pick::default());
}
fn clone_of(g: &mut GameState, x: ObjectId) -> ObjectId {
    let y = play(g, &d("Clone"), &[], Pick::choose(x));
    assert_eq!(g.current_name(y), g.current_name(x));
    y
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn stack(g: &mut GameState, mut q: TriggerQueue, x: ObjectId, n: usize, t: Option<Target>) {
    q.entries.retain(|v| v.source == x);
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(
        g,
        &mut q,
        &mut Pick {
            target: t,
            ..Default::default()
        },
    )
    .unwrap();
}
fn count(g: &GameState, x: ObjectId, active: bool) -> usize {
    g.current_abilities(x)
        .unwrap()
        .iter()
        .filter(|a| match &a.kind {
            AbilityKind::Activated(_) => active,
            AbilityKind::Triggered(_) => !active,
            _ => false,
        })
        .count()
}
const BEAR: &str = "Runeclaw Bear";
const DOG: &str = "Isamaru, Hound of Konda";
const ELF: &str = "Llanowar Elves";
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let id = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(id, A, EffectTarget::Specific(x), m).until(Until::Forever),
    );
    g.refresh_continuous_state().unwrap();
}
fn animate(g: &mut GameState, x: ObjectId) {
    for m in [
        Modification::AddCardTypes(vec![CardType::Creature]),
        Modification::SetPowerToughness {
            power: 3.into(),
            toughness: 3.into(),
            sublayer: ironsmith::continuous::PtSublayer::Setting,
        },
    ] {
        let src = g.new_object_id();
        g.effect_store.continuous_effects.add_effect(
            ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
        );
    }
    g.refresh_continuous_state().unwrap();
    assert!(g.object_has_card_type(x, CardType::Creature));
}
fn permanent(g: &mut GameState, c: &Case) -> ObjectId {
    g.create_object_from_definition(&c.def, A, BF)
}
fn done(g: &mut GameState) {
    execute_cleanup_step(g);
    g.refresh_continuous_state().unwrap();
}
fn sba(g: &mut GameState) {
    apply_state_based_actions_with(g, &mut First).unwrap();
    g.refresh_continuous_state().unwrap();
}
fn step(g: &mut GameState, x: ObjectId, s: Step, t: Option<ObjectId>) {
    g.turn.phase = if s == Step::End {
        Phase::Ending
    } else {
        Phase::Beginning
    };
    g.turn.step = Some(s);
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    stack(g, q, x, 1, t.map(Target::Object));
}
fn token(g: &mut GameState, n: &str, p: PlayerId) -> ObjectId {
    g.create_token_object_from_definition(&d(n), p, BF)
}
fn action(g: &GameState, x: ObjectId, n: usize) -> Option<LegalAction> {
    let i = g
        .current_abilities(x)?
        .iter()
        .enumerate()
        .filter(|(_, a)| matches!(&a.kind, AbilityKind::Activated(_)))
        .nth(n)?
        .0;
    ironsmith::compute_legal_actions(g,A).unwrap().into_iter().find(|a|matches!(a,LegalAction::ActivateAbility{source,ability_index,..}if *source==x&&*ability_index==i))
}
fn activate(g: &mut GameState, x: ObjectId, n: usize, cost: &str, t: Option<ObjectId>) {
    fund(g, cost);
    g.turn.priority_player = Some(A);
    g.refresh_continuous_state().unwrap();
    let a = action(g, x, n).expect("expected activation");
    let mut dm = Pick {
        target: t.map(Target::Object),
        ..Default::default()
    };
    act(g, A, a, &mut dm).unwrap();
}
fn modify(g: &mut GameState, y: ObjectId) {
    g.tap(y);
    g.add_counters(y, P, 2).unwrap();
    boost(g, y);
}
fn card(g: &GameState, x: ObjectId) {
    assert_eq!(g.object(x).unwrap().kind, ObjectKind::Card);
}
fn court(c: &Case) {
    let mut g = game();
    g.set_monarch(Some(B)).unwrap();
    let x = permanent(&mut g, c);
    let n = match c.id {
        13669 => "Giant Strength",
        13680 => "Ichor Wellspring",
        _ => "Memnite",
    };
    let y = match c.id {
        13667 => {
            let a = add(&mut g, n, A);
            let y = add(&mut g, ELF, A);
            super::prepare::copy_as(&mut g, y, a);
            modify(&mut g, y);
            y
        }
        13668 => token(&mut g, n, A),
        13669 => {
            let host = add(&mut g, BEAR, A);
            play(&mut g, &d(n), &[host], Pick::default())
        }
        _ => add(&mut g, n, A),
    };
    let _ = pending(&mut g);
    step(&mut g, x, Step::Upkeep, Some(y));
    pop(&mut g);
    same(&g, x, n);
    card(&g, x);
    assert_eq!(count(&g, x, false), count(&g, y, false) + 1);
    match c.id {
        13669 => {
            sba(&mut g);
            assert!(!g.battlefield.contains(&x));
            assert_eq!(g.players[0].graveyard.len(), 1);
        }
        13680 => assert!(!pending(&mut g).entries.iter().any(|e| e.source == x)),
        _ => {
            assert_eq!(g.current_power(x), Some(1));
            assert_eq!(g.counter_count(x, P), 0);
            assert!(!g.is_tapped(x));
            let z = if c.id == 13670 {
                Some(clone_of(&mut g, x))
            } else {
                None
            };
            done(&mut g);
            same(&g, x, n);
            g.turn.turn_number += 1;
            let target = add(&mut g, "Ornithopter", A);
            step(&mut g, z.unwrap_or(x), Step::Upkeep, Some(target));
            pop(&mut g);
            same(&g, z.unwrap_or(x), "Ornithopter");
            if z.is_some() {
                same(&g, x, n);
            }
        }
    }
}
fn copies(c: &Case) {
    let mut g = game();
    let x = permanent(&mut g, c);
    match c.scenario.as_str() {
        "mizzium" => {
            let y = add(&mut g, "Memnite", A);
            let z = add(&mut g, "Ornithopter", A);
            let i = usize::from(c.id == 42996);
            if c.id == 42992 {
                super::prepare::copy_as(&mut g, y, z);
                modify(&mut g, y);
            }
            activate(&mut g, x, i, if i == 0 { "3" } else { "1ur" }, Some(y));
            if c.id == 42993 {
                activate(&mut g, x, 1, "1ur", Some(z));
                pop(&mut g);
                same(&g, x, "Ornithopter");
            }
            pop(&mut g);
            same(
                &g,
                x,
                if c.id == 42992 {
                    "Ornithopter"
                } else {
                    "Memnite"
                },
            );
            assert_eq!(count(&g, x, true), i);
            assert_eq!(g.counter_count(x, P), 0);
            assert!(!g.is_tapped(x));
            if c.id == 42992 {
                assert_eq!(g.current_power(x), Some(0));
            }
            let w = if c.id == 42995 {
                Some(play(&mut g, &d("Copy Artifact"), &[], Pick::choose(x)))
            } else {
                None
            };
            done(&mut g);
            same(
                &g,
                x,
                match c.id {
                    42993 => "Ornithopter",
                    42996 => "Memnite",
                    _ => &c.name,
                },
            );
            if let Some(w) = w {
                same(&g, w, "Memnite");
            }
            assert_eq!(
                count(&g, x, true),
                if matches!(c.id, 42993 | 42996) { 1 } else { 2 }
            );
        }
        "stage" => {
            let n = match c.id {
                67742 => "Mutavault",
                67743 => "Bojuka Bog",
                _ => "Island",
            };
            let y = add(&mut g, n, A);
            if c.id == 67742 {
                animate(&mut g, y);
                g.add_counters(y, P, 2).unwrap();
            }
            activate(&mut g, x, 1, "2", Some(y));
            pop(&mut g);
            same(&g, x, n);
            assert!(g.is_tapped(x));
            assert!(!g.current_is_creature(x));
            assert_eq!(g.counter_count(x, P), 0);
            assert!(!pending(&mut g).entries.iter().any(|e| e.source == x));
            done(&mut g);
            same(&g, x, n);
            if c.id == 67744 {
                g.untap(x);
                let z = add(&mut g, "Forest", A);
                g.turn.step = None;
                g.turn.phase = Phase::FirstMain;
                g.turn.priority_player = Some(A);
                fund(&mut g, "2");
                g.refresh_continuous_state().unwrap();
                let actions = ironsmith::compute_legal_actions(&g, A).unwrap();
                let copies: Vec<_> = actions
                    .into_iter()
                    .filter(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==x))
                    .collect();
                assert_eq!(
                    copies.len(),
                    1,
                    "Stage must retain the copy ability alongside Island mana"
                );
                act(
                    &mut g,
                    A,
                    copies[0].clone(),
                    &mut Pick {
                        target: Some(Target::Object(z)),
                        ..Default::default()
                    },
                )
                .unwrap();
                pop(&mut g);
                same(&g, x, "Forest");
            }
        }
        "commander" => {
            let y = if c.id == 58165 {
                animate(&mut g, x);
                x
            } else {
                add(&mut g, DOG, A)
            };
            g.set_as_commander(y, A);
            let z = add(&mut g, BEAR, B);
            activate(&mut g, y, 0, "2u", Some(z));
            pop(&mut g);
            same(&g, y, BEAR);
            assert!(g.is_commander(y));
            assert_eq!(count(&g, y, true), usize::from(c.id != 58165));
            done(&mut g);
            same(&g, y, BEAR);
            if c.id == 58173 {
                let v = add(&mut g, "Serra Angel", B);
                activate(&mut g, y, 0, "2u", Some(v));
                pop(&mut g);
                same(&g, y, "Serra Angel");
            }
        }
        "shift" => {
            if c.id == 59580 {
                change(
                    &mut g,
                    x,
                    Modification::AddCardTypes(vec![CardType::Artifact]),
                );
            }
            if c.id == 59582 {
                change(&mut g, x, Modification::AddAbility(StaticAbility::flying()));
            }
            if c.id == 59583 {
                g.turn.active_player = B;
            }
            activate(&mut g, x, 0, "g", None);
            assert_eq!(g.stack[0].chosen_modes.as_deref(), Some(&[0usize][..]));
            pop(&mut g);
            assert_eq!(g.current_subtypes(x).unwrap(), vec![Subtype::Rhino]);
            assert_eq!(g.current_power(x), Some(4));
            assert_eq!(g.object_has_card_type(x, CardType::Artifact), c.id == 59580);
            assert_eq!(
                g.object_has_ability(x, &StaticAbility::flying()),
                c.id == 59582
            );
            if c.id == 59581 {
                let y = clone_of(&mut g, x);
                assert!(
                    g.current_has_subtype(y, Subtype::Human)
                        && g.current_has_subtype(y, Subtype::Shaman)
                );
                assert_eq!(g.current_power(y), Some(1));
            }
            if c.id == 59583 {
                fund(&mut g, "g");
                assert!(action(&g, x, 0).is_none());
            }
        }
        _ => unreachable!(),
    }
}
fn fresh(g: &GameState, old: &[ObjectId]) -> Vec<ObjectId> {
    g.battlefield
        .iter()
        .copied()
        .filter(|&x| !old.contains(&x) && g.object(x).unwrap().kind == ObjectKind::Token)
        .collect()
}
fn entry(c: &Case) {
    let mut g = game();
    let id = c.id;
    if matches!(id, 15082 | 55735 | 55736 | 72766) {
        add(&mut g, if id == 72766 { "Forest" } else { BEAR }, A);
        let x = play(
            &mut g,
            &c.def,
            &[],
            Pick {
                decline: true,
                ..Default::default()
            },
        );
        same(&g, x, &c.name);
        match id {
            15082 => {
                assert_eq!(g.current_power(x), Some(0));
                sba(&mut g);
                assert!(!g.battlefield.contains(&x));
            }
            72766 => {
                assert!(!g.is_tapped(x));
                assert_eq!(count(&g, x, true), 0);
            }
            _ => {
                assert_eq!(
                    (g.current_power(x), g.current_toughness(x)),
                    (Some(3), Some(1))
                );
                assert_eq!(count(&g, x, true), 0);
                assert!(
                    g.current_has_subtype(x, Subtype::Human)
                        && g.current_has_subtype(x, Subtype::Rogue)
                );
            }
        }
        return;
    }
    let n = match id {
        11791 | 61184 => DOG,
        13245 | 42669 => "Giant Strength",
        13248 | 13249 | 42672 | 42673 => "Glorious Anthem",
        13254 | 13255 | 72765 | 72767 => "Island",
        72763 => "Bojuka Bog",
        56912..=56914 => "Memnite",
        55739 => "Jace Beleren",
        61182 => "Mutavault",
        _ => BEAR,
    };
    let mut y = match id {
        13245 | 42669 => {
            let host = add(&mut g, BEAR, A);
            play(&mut g, &d(n), &[host], Pick::default())
        }
        13248 | 13254 | 42672 | 56912 | 61179 | 72797 => token(&mut g, n, A),
        55739 => play(&mut g, &d(n), &[], Pick::default()),
        55741 => {
            play(&mut g, &d("Raise the Alarm"), &[], Pick::default());
            g.battlefield[0]
        }
        _ => add(&mut g, n, A),
    };
    if matches!(id, 13249 | 13255 | 42673 | 56913 | 61180 | 72765 | 72798) {
        let w = add(&mut g, "Sol Ring", A);
        super::prepare::copy_as(&mut g, w, y);
        y = w;
    }
    if id == 55742 {
        y = clone_of(&mut g, y);
    }
    if matches!(id, 61182 | 72767) {
        animate(&mut g, y);
    }
    if matches!(id, 56914 | 72767 | 72800) {
        modify(&mut g, y);
    }
    let _ = pending(&mut g);
    let x = if matches!(id, 72797..=72800) {
        #[derive(Default)]
        struct Accept {
            asked: bool,
            selected: Option<ObjectId>,
            want: Option<ObjectId>,
        }
        impl DecisionMaker for Accept {
            fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                self.asked = true;
                c.can_accept
            }
            fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
                let id = self.want.unwrap();
                assert!(c.candidates.iter().any(|v| v.legal && v.id == id));
                self.selected = Some(id);
                vec![id]
            }
            fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
                if let Some(o) = c
                    .options
                    .iter()
                    .find(|o| o.legal && o.object_id == self.want)
                {
                    self.selected = self.want;
                    return vec![o.index];
                }
                First.decide_options(g, c)
            }
        }
        let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let key = g.object(spell).unwrap().stable_id;
        let mut dm = Accept {
            want: Some(y),
            ..Default::default()
        };
        g.push_to_stack(StackEntry::new(spell, A));
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        g.refresh_continuous_state().unwrap();
        let x = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(
            g.current_name(x),
            g.current_name(y),
            "accepted prompt {}, selected {:?} expected {:?}",
            dm.asked,
            dm.selected,
            y
        );
        x
    } else {
        play(&mut g, &c.def, &[], Pick::choose(y))
    };
    card(&g, x);
    if id == 55737 {
        same(&g, x, &c.name);
        assert_eq!(count(&g, x, true), 1);
        activate(&mut g, x, 0, "2uu", None);
        pop(&mut g);
        g.move_object_by_effect(x, Zone::Exile).unwrap();
        g.turn.phase = Phase::Ending;
        g.turn.step = Some(Step::End);
        let mut q = TriggerQueue::new();
        generate_and_queue_step_triggers(&mut g, &mut q);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        if !g.stack.is_empty() {
            pop(&mut g);
        }
        assert!(g.players[0].hand.is_empty());
        assert_eq!(g.exile.len(), 1);
        return;
    }
    assert_eq!(g.current_name(x), g.current_name(y));
    match id {
        11791 => {
            assert_eq!(get_legend_rule_specs(&g).len(), 1);
            ironsmith::rules::state_based::apply_legend_rule_choice(&mut g, x).unwrap();
            assert!(!g.battlefield.contains(&y));
            assert_eq!(g.players[0].graveyard.len(), 1);
        }
        13245 | 42669 => {
            assert_eq!(
                g.object(x).unwrap().attached_to,
                g.object(y).unwrap().attached_to
            );
            assert!(g.object(x).unwrap().attached_to.is_some());
        }
        13248 | 13249 | 42672 | 42673 => {
            let w = add(&mut g, BEAR, A);
            assert_eq!(
                g.current_power(w),
                Some(if matches!(id, 13249 | 42673) { 5 } else { 4 })
            );
        }
        13254 | 13255 => assert!(
            [CardType::Enchantment, CardType::Land]
                .iter()
                .all(|&t| g.object_has_card_type(x, t))
        ),
        15073 | 27125 | 48682 | 50386 | 72799 => {
            let z = clone_of(&mut g, x);
            match id {
                15073 => {
                    assert!(g.object_has_ability(z, &StaticAbility::haste()));
                    assert_eq!(count(&g, z, false), 1);
                }
                27125 => assert!(
                    g.current_has_subtype(z, Subtype::Shapeshifter)
                        && g.current_has_subtype(z, Subtype::Rogue)
                ),
                48682 => {
                    assert!(g.current_has_subtype(z, Subtype::Illusion));
                    assert_eq!(count(&g, z, false), 1);
                }
                50386 => {
                    let old = g.battlefield.clone();
                    step(&mut g, z, Step::Upkeep, None);
                    pop(&mut g);
                    assert_eq!(fresh(&g, &old).len(), 1);
                }
                72799 => {
                    step(&mut g, z, Step::Upkeep, None);
                    pop(&mut g);
                    assert!(g.is_face_down(z));
                }
                _ => unreachable!(),
            }
        }
        50388 => {
            let old = g.battlefield.clone();
            step(&mut g, x, Step::Upkeep, None);
            pop(&mut g);
            let ts = fresh(&g, &old);
            assert_eq!(ts.len(), 1);
            g.turn.turn_number += 1;
            let mut q = TriggerQueue::new();
            generate_and_queue_step_triggers(&mut g, &mut q);
            assert_eq!(q.entries.len(), 1);
            assert_eq!(q.entries[0].source, x);
        }
        55739 => assert_eq!(g.counter_count(x, CounterType::Loyalty), 3),
        55741 => assert_eq!(g.current_power(x), Some(1)),
        55742 | 72797 | 72798 => assert_eq!(g.current_power(x), Some(2)),
        56912..=56914 | 72800 => {
            assert!(!g.is_tapped(x));
            assert_eq!(g.counter_count(x, P), 0);
            assert_eq!(g.current_power(x), Some(if id == 72800 { 2 } else { 1 }));
        }
        61179 | 61180 | 61184 => {
            assert_eq!(g.counter_count(x, P), 1);
            assert_eq!(g.current_power(x), Some(3));
            if id == 61184 {
                let z = clone_of(&mut g, x);
                assert!(!g.current_has_supertype(x, Supertype::Legendary));
                assert!(!g.current_has_supertype(z, Supertype::Legendary));
                assert!(get_legend_rule_specs(&g).is_empty());
            }
        }
        61182 | 72765 | 72767 => {
            assert!(!g.current_is_creature(x));
            assert_eq!(g.counter_count(x, P), 0);
            assert!(g.object_has_card_type(x, CardType::Land));
            if id != 61182 {
                assert!(g.is_tapped(x));
            }
        }
        72763 => {
            assert!(g.is_tapped(x));
            let q = pending(&mut g);
            stack(&mut g, q, x, 1, Some(Target::Player(B)));
        }
        _ => unreachable!(),
    }
}
fn bulk(c: &Case) {
    let id = c.id;
    let mut g = game();
    let n = match id {
        44471 => DOG,
        44475 => "Mutavault",
        42657 => "Lone Missionary",
        _ => BEAR,
    };
    let mut y = if matches!(id, 29647 | 44472 | 55762) {
        token(&mut g, n, A)
    } else {
        add(&mut g, n, A)
    };
    if matches!(id, 29646 | 42659 | 44473 | 55764) {
        y = clone_of(&mut g, y);
    }
    if id == 44475 {
        animate(&mut g, y);
    }
    if matches!(id, 203 | 29645 | 42660 | 44471 | 55767) {
        modify(&mut g, y);
    }
    let x = if id < 300 {
        add(&mut g, "Universal Automaton", A)
    } else {
        add(&mut g, ELF, A)
    };
    let z = add(&mut g, "Serra Angel", B);
    let a = add(&mut g, "Sol Ring", A);
    let w = token(
        &mut g,
        if id < 300 {
            "Universal Automaton"
        } else {
            "Memnite"
        },
        A,
    );
    if id == 44474 {
        boost(&mut g, x);
    }
    let old = g.clone();
    match id {
        29644..=29647 => {
            let h = permanent(&mut g, c);
            // Attraction visit programs are stored in spell_effect by the engine.
            let p = c
                .def
                .spell_effect
                .clone()
                .expect("Attraction visit program");
            g.push_to_stack(StackEntry::ability(h, A, p).with_targets(vec![Target::Object(y)]));
            pop(&mut g);
        }
        55762..=55769 => {
            let h = g.create_object_from_definition(&c.def, A, Zone::Stack);
            g.push_to_stack(StackEntry::new(h, A).with_chosen_modes(Some(vec![1])));
            if id == 55769 {
                y = add(&mut g, n, A);
            }
            resolve(&mut g, Pick::choose(y));
        }
        _ => {
            play(&mut g, &c.def, &[y], Pick::default());
        }
    }
    for v in [x, w] {
        same(&g, v, n);
        assert_eq!(g.counter_count(v, P), 0);
    }
    card(&g, x);
    assert_eq!(g.object(w).unwrap().kind, ObjectKind::Token);
    if id == 44475 {
        assert!(!g.current_is_creature(x));
    } else {
        assert_eq!(g.current_power(x), Some(if id == 44474 { 5 } else { 2 }));
    }
    assert!(!g.current_has_supertype(x, Supertype::Legendary));
    same(
        &g,
        z,
        if (44470..=44475).contains(&id) {
            n
        } else {
            "Serra Angel"
        },
    );
    same(
        &g,
        a,
        if (42657..=42660).contains(&id) {
            n
        } else {
            "Sol Ring"
        },
    );
    if id == 42657 {
        assert!(
            !pending(&mut g)
                .entries
                .iter()
                .any(|e| [x, w, a].contains(&e.source))
        );
    }
    if id == 202 {
        let mut h = old.clone();
        play(
            &mut h,
            &c.def,
            &[y],
            Pick {
                decline: true,
                ..Default::default()
            },
        );
        for v in [x, w] {
            same(&h, v, "Universal Automaton");
        }
    }
    if id == 44470 {
        let b = add(&mut g, "Memnite", A);
        play(&mut g, &c.def, &[b], Pick::default());
        same(&g, x, "Memnite");
    }
    let later = add(&mut g, "Ornithopter", A);
    same(&g, later, "Ornithopter");
    done(&mut g);
    if (42657..=42660).contains(&id) {
        same(&g, x, n);
    } else {
        for v in [x, w, z] {
            assert_eq!(g.current_name(v), old.current_name(v));
        }
    }
}
fn make(c: &Case) {
    let mut g = game();
    let id = c.id;
    if id == 71874 {
        let x = permanent(&mut g, c);
        let y = add(&mut g, "Sol Ring", A);
        let old = g.battlefield.clone();
        activate(&mut g, x, 0, "6", Some(y));
        pop(&mut g);
        let v = fresh(&g, &old);
        assert_eq!(v.len(), 1);
        let z = clone_of(&mut g, v[0]);
        g.move_object_by_effect(x, Zone::Exile).unwrap();
        g.refresh_continuous_state().unwrap();
        for w in [v[0], z] {
            same(&g, w, "Sol Ring");
            assert!(g.current_has_subtype(w, Subtype::Soldier));
            assert!(g.object_has_card_type(w, CardType::Artifact));
            assert_eq!(
                (g.current_power(w), g.current_toughness(w)),
                (Some(1), Some(1))
            );
        }
        return;
    }
    let invasion = (42606..=42611).contains(&id);
    let p = if invasion { B } else { A };
    let n = match id {
        42606 | 65915 => "Lone Missionary",
        65910 => "Phantom Nishoba",
        _ => BEAR,
    };
    let mut y = if matches!(id, 42610 | 51180) {
        token(&mut g, n, p)
    } else {
        add(&mut g, n, p)
    };
    if matches!(id, 42611 | 65913) {
        let w = add(&mut g, ELF, p);
        super::prepare::copy_as(&mut g, w, y);
        y = w;
    }
    if matches!(id, 51181 | 65916) {
        modify(&mut g, y);
    }
    if id == 42608 {
        change(&mut g, y, Modification::AddAbility(StaticAbility::shroud()));
        add(&mut g, "Memnite", B);
    }
    let old = g.battlefield.clone();
    let _ = pending(&mut g);
    if id == 42608 {
        let h = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let mut paid = ironsmith::OptionalCostsPaid::from_costs(&c.def.optional_costs);
        paid.pay_times(0, 1);
        g.object_mut(h).unwrap().optional_costs_paid = paid.clone();
        g.push_to_stack(
            StackEntry::new(h, A)
                .with_optional_costs_paid(paid)
                .with_targets(vec![Target::Player(B)]),
        );
        pop(&mut g);
    } else {
        play(&mut g, &c.def, &[y], Pick::default());
    }
    let v = fresh(&g, &old);
    let total = if id == 42608 {
        2
    } else if id >= 65910 {
        3
    } else {
        1
    };
    assert_eq!(v.len(), total);
    for &w in &v {
        if id != 42608 {
            same(&g, w, n);
        }
        if invasion {
            assert!(g.object_has_ability(w, &StaticAbility::menace()));
        }
        if id == 65910 {
            assert_eq!(g.counter_count(w, P), 7);
        }
        if n == BEAR && id != 42608 {
            assert_eq!(g.current_power(w), Some(2));
            assert_eq!(g.counter_count(w, P), 0);
            assert!(!g.is_tapped(w));
        }
    }
    if matches!(id, 42606 | 65915) {
        assert!(g.stack.is_empty());
        let q = pending(&mut g);
        for x in v {
            assert_eq!(q.entries.iter().filter(|e| e.source == x).count(), 1);
        }
    }
}
fn trigger(c: &Case) {
    let id = c.id;
    let mut g = game();
    let x = permanent(&mut g, c);
    let riku = id > 50000;
    let n = if riku { BEAR } else { "Memnite" };
    let y = play(&mut g, &d(n), &[], Pick::default());
    let q = pending(&mut g);
    stack(&mut g, q, x, 1, None);
    if matches!(id, 42718 | 54030) {
        let z = add(&mut g, "Ornithopter", A);
        super::prepare::copy_as(&mut g, y, z);
    }
    modify(&mut g, y);
    if matches!(id, 42720 | 54035) {
        g.move_object_by_effect(y, Zone::Exile).unwrap();
    }
    let old = g.battlefield.clone();
    fund(
        &mut g,
        if riku {
            "gu"
        } else if id == 42719 {
            "4"
        } else {
            "2"
        },
    );
    pop(&mut g);
    let ts = fresh(&g, &old);
    assert_eq!(ts.len(), 1);
    let t = ts[0];
    same(
        &g,
        t,
        if matches!(id, 42718 | 54030) {
            "Ornithopter"
        } else {
            n
        },
    );
    assert_eq!(
        g.current_power(t),
        Some(if matches!(id, 42718 | 54030) {
            0
        } else if riku {
            2
        } else {
            1
        })
    );
    assert!(!g.is_tapped(t));
    assert_eq!(g.counter_count(t, P), 0);
    if id == 42719 {
        assert_eq!(g.players[0].mana_pool.total(), 2);
    }
    if matches!(id, 42721 | 54038) {
        let w = clone_of(&mut g, t);
        assert_eq!(g.current_power(w), g.current_power(t));
    }
}
fn other(c: &Case) {
    let mut g = game();
    let id = c.id;
    match id {
        22923 | 22924 => {
            let y = g.create_object_from_definition(&d(BEAR), A, Zone::Graveyard);
            let key = g.object(y).unwrap().stable_id;
            play(&mut g, &c.def, &[y], Pick::default());
            let x = g.find_object_by_stable_id(key).unwrap();
            let z = clone_of(&mut g, x);
            done(&mut g);
            assert!(g.object_has_ability(x, &StaticAbility::indestructible()));
            assert!(!g.object_has_ability(z, &StaticAbility::indestructible()));
            let a = g.move_object_by_effect(x, Zone::Exile).unwrap();
            let b = g.move_object_by_effect(a, BF).unwrap();
            assert!(!g.object_has_ability(b, &StaticAbility::indestructible()));
        }
        24642..=24644 => {
            let n = if id == 24642 { "Lone Missionary" } else { BEAR };
            let y = add(&mut g, n, A);
            let x = play(&mut g, &c.def, &[y], Pick::default());
            step(&mut g, x, Step::Upkeep, None);
            if id == 24643 {
                play(&mut g, &d("Upheaval"), &[], Pick::default());
                assert!(g.battlefield.is_empty());
            }
            if id == 24644 {
                let z = add(&mut g, ELF, A);
                assert!(g.attach_object_to_target(x, AttachmentTarget::Object(z)));
            }
            let old = g.battlefield.clone();
            pop(&mut g);
            let ts = fresh(&g, &old);
            assert_eq!(ts.len(), 1);
            same(&g, ts[0], if id == 24644 { ELF } else { n });
            if id == 24642 {
                let q = pending(&mut g);
                stack(&mut g, q, ts[0], 1, None);
                pop(&mut g);
                assert_eq!(g.players[0].life, 24);
            }
        }
        41907 | 41912 => {
            let n = if id == 41907 {
                "Mutavault"
            } else {
                "Doomed Traveler"
            };
            let y = add(&mut g, n, A);
            if id == 41907 {
                animate(&mut g, y);
            }
            let x = add(&mut g, "Elvish Visionary", A);
            let e = play(&mut g, &c.def, &[x], Pick::choose(y));
            same(&g, x, n);
            if id == 41907 {
                assert!(!g.current_is_creature(x));
                sba(&mut g);
                assert!(!g.battlefield.contains(&e));
                same(&g, x, "Elvish Visionary");
            } else {
                let _ = pending(&mut g);
                g.move_object_by_effect(x, Zone::Graveyard).unwrap();
                let q = pending(&mut g);
                stack(&mut g, q, x, 1, None);
                let old = g.battlefield.clone();
                pop(&mut g);
                let ts = fresh(&g, &old);
                assert_eq!(ts.len(), 1);
                assert!(g.current_has_subtype(ts[0], Subtype::Spirit));
            }
        }
        45385 => {
            let x = play(&mut g, &c.def, &[], Pick::default());
            let q = pending(&mut g);
            stack(&mut g, q, x, 1, None);
            let old = g.battlefield.clone();
            pop(&mut g);
            let shards = fresh(&g, &old);
            assert_eq!(shards.len(), 2);
            let y = add(&mut g, BEAR, A);
            modify(&mut g, y);
            g.remove_summoning_sickness(x);
            activate(&mut g, x, 0, "2", Some(y));
            pop(&mut g);
            assert!(!g.battlefield.contains(&y));
            for w in shards {
                same(&g, w, BEAR);
                assert_eq!(g.current_power(w), Some(2));
                assert_eq!(g.counter_count(w, P), 0);
                assert!(!g.is_tapped(w));
            }
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "court" => court(c),
        "entry" => entry(c),
        "bulk" => bulk(c),
        "mizzium" | "stage" | "commander" | "shift" => copies(c),
        "token" => make(c),
        "trigger" => trigger(c),
        "other" => other(c),
        _ => unreachable!(),
    }
}
