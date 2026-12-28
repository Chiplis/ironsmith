//! Stage the printed ability or spell. Opponent selection and number choices
//! happen through the engine, with distinct results for each seat.
use super::*;
use Zone::{Battlefield as BF, Exile, Graveyard as GY, Hand, Library};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, AttackerInfo, CastingMethod, ChooseSpec,
    CombatState, DecisionMaker, Effect, EffectContext, EffectExecutor, LegalAction, StackEntry,
    StaticAbility, Step, Subtype, Supertype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{
        BooleanContext, NumberContext, SelectObjectsContext, SelectOptionsContext, TargetsContext,
    },
    effects::DealDamageEffect,
    game_loop::{
        check_and_apply_sbas, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
};
const C: PlayerId = PlayerId(2);
const ALL: [PlayerId; 3] = [A, B, C];
fn table() -> GameState {
    let mut g = GameState::new(vec!["Alice".into(), "Bob".into(), "Carol".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn body(n: &str) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), n)
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build()
}
fn put(g: &mut GameState, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(&body("Witness"), p, z)
}
fn fill(g: &mut GameState, p: PlayerId, z: Zone, n: usize) {
    for _ in 0..n {
        put(g, p, z);
    }
}
fn src(g: &mut GameState, c: &Case) -> ObjectId {
    g.create_object_from_definition(&c.def, A, BF)
}
fn real(g: &mut GameState, n: &str) {
    let d = subject(&json!({"route":n.to_lowercase().replace(' ',"-"),"faces":[n]}));
    g.create_object_from_definition(&d[0], A, BF);
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn tokens(g: &GameState, p: PlayerId, t: Subtype) -> usize {
    g.battlefield
        .iter()
        .filter(|&&x| g.current_controller(x) == Some(p) && g.current_has_subtype(x, t))
        .count()
}
fn refresh(g: &mut GameState) {
    g.refresh_continuous_state().unwrap()
}
fn watch(g: &mut GameState, x: ObjectId) -> usize {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == x);
    let n = q.entries.len();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    n
}
#[derive(Default)]
struct Seat {
    seats: Vec<PlayerId>,
    asked: Vec<PlayerId>,
    objects: Vec<PlayerId>,
    skip: bool,
    nums: Vec<u32>,
    count: usize,
    who: Option<ObjectId>,
    target: Option<Target>,
    wheel: bool,
}
impl DecisionMaker for Seat {
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        if !c.player_choices.is_empty() {
            assert_eq!(c.player, A);
            let p = self.seats.remove(0);
            self.asked.push(p);
            return vec![
                c.player_choices
                    .iter()
                    .position(|&x| x == p)
                    .expect("opponent selectable"),
            ];
        }
        // Untargeted "an opponent" uses ask_choose_one with player names,
        // unlike explicit "choose an opponent" which sets player_choices.
        if c.options.iter().any(|o| o.description == "Bob")
            && c.options.iter().any(|o| o.description == "Carol")
        {
            assert_eq!(c.player, A);
            let p = self.seats.remove(0);
            self.asked.push(p);
            let name = g.player(p).unwrap().name.to_string();
            return vec![
                c.options
                    .iter()
                    .find(|o| o.legal && o.description == name)
                    .unwrap()
                    .index,
            ];
        }
        if !self.nums.is_empty() {
            let n = self.nums[0];
            if let Some(o) = c
                .options
                .iter()
                .find(|o| o.legal && o.description == n.to_string())
            {
                self.nums.remove(0);
                self.count += 1;
                return vec![o.index];
            }
        }
        First.decide_options(g, c)
    }
    fn decide_number(&mut self, g: &GameState, c: &NumberContext) -> u32 {
        if self.wheel {
            for p in ALL {
                assert_eq!(hand(g, p), 1);
                assert_eq!(life(g, p), 20);
            }
        }
        let n = self.nums.remove(0);
        self.count += 1;
        assert!((c.min..=c.max).contains(&n));
        n
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.objects.push(c.player);
        assert!(self.objects.len() < 20);
        let ids: Vec<_> = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect();
        if let Some(x) = self.who {
            if ids.contains(&x) {
                return vec![x];
            }
        }
        let n = if self.skip && c.player == C {
            c.min
        } else {
            c.max.unwrap_or(ids.len())
        };
        ids.into_iter().take(n).collect()
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if let Some(t) = self.target.clone() {
            assert!(c.requirements[0].legal_targets.contains(&t));
            return vec![t];
        }
        First.decide_targets(g, c)
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept && !self.skip
    }
}
fn seat() -> Seat {
    Seat {
        seats: vec![C],
        ..Default::default()
    }
}
fn resolve(g: &mut GameState, dm: &mut Seat) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    refresh(g)
}
fn pop(g: &mut GameState) {
    resolve(g, &mut Seat::default())
}
fn spell(g: &mut GameState, c: &Case) -> ObjectId {
    let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
    g.push_to_stack(StackEntry::new(x, A));
    x
}
fn stage(g: &mut GameState, x: ObjectId, act: bool, n: usize, ts: Vec<Target>) {
    let (i, p) = g
        .current_abilities(x)
        .unwrap()
        .into_iter()
        .enumerate()
        .filter_map(|(i, a)| match a.kind {
            AbilityKind::Activated(t) if act => Some((i, t.effects)),
            AbilityKind::Triggered(t) if !act => Some((i, t.effects)),
            _ => None,
        })
        .nth(n)
        .expect("printed ability");
    let o = g.object(x).unwrap();
    let e = StackEntry::ability(x, g.current_controller(x).unwrap(), p)
        .with_ability_index(i)
        .with_source_info(o.stable_id, o.name.to_string())
        .with_targets(ts);
    g.push_to_stack(e);
}
fn master(c: &Case) {
    for skip in [false, true] {
        let mut g = table();
        let mut dm = seat();
        dm.skip = skip && c.id == 23420;
        let x = g.create_object_from_definition(&c.def, A, Hand);
        let mut old = vec![];
        for p in ALL {
            fill(&mut g, p, Library, 6);
            if c.id == 16844 {
                fill(&mut g, p, BF, 3);
            }
        }
        match c.id {
            4988 => {
                let t = put(&mut g, B, BF);
                dm.target = Some(Target::Object(t));
            }
            23420 | 23423 => {
                for _ in 0..2 {
                    old.push(put(&mut g, C, Hand));
                }
            }
            72702 => {
                for _ in 0..4 {
                    let d = CardDefinitionBuilder::new(CardId::new(), "Forest")
                        .card_types(vec![CardType::Land])
                        .subtypes(vec![Subtype::Forest])
                        .supertypes(vec![Supertype::Basic])
                        .build();
                    g.create_object_from_definition(&d, A, Library);
                }
            }
            _ => (),
        }
        let mana = match c.id {
            4988 => "1b",
            16844 => "2ww",
            23420 | 23423 => "2rr",
            33075 => "2u",
            72702 => "3g",
            _ => unreachable!(),
        };
        super::myriad::fund(&mut g, mana);
        let action = ironsmith::compute_legal_actions(&g,A).unwrap().into_iter().find(|a| matches!(a,LegalAction::CastSpell{spell_id,casting_method,..} if *spell_id==x && matches!(casting_method.origin_method(),CastingMethod::Alternative(_)))).expect("Mastery alternative payment");
        super::myriad::act(&mut g, A, action, &mut First).unwrap();
        assert_eq!(g.stack.len(), 1);
        assert!(dm.asked.is_empty());
        resolve(&mut g, &mut dm);
        assert_eq!(dm.asked, [C]);
        assert_eq!(hand(&g, B), 0);
        match c.id {
            4988 => {
                assert_eq!(hand(&g, C), 1);
                assert_eq!(g.exile.len(), 1);
            }
            16844 => {
                assert_eq!(hand(&g, C), 2);
                assert!(g.battlefield.is_empty());
            }
            23420 | 23423 => {
                assert!(dm.objects.contains(&C));
                assert_eq!(hand(&g, C), 2);
                for y in old {
                    assert_eq!(g.player(C).unwrap().hand.contains(&y), dm.skip);
                }
            }
            33075 => {
                assert_eq!(hand(&g, A), 3);
                assert_eq!(tokens(&g, C, Subtype::Treasure), 2);
                assert_eq!(tokens(&g, B, Subtype::Treasure), 0);
            }
            72702 => {
                assert_eq!(ALL.map(|p| tokens(&g, p, Subtype::Forest)), [2, 0, 1]);
                assert!(g.battlefield.iter().all(|&id| g.is_tapped(id)));
            }
            _ => unreachable!(),
        }
    }
}
fn offer(c: &Case) {
    for other in [B, C] {
        let mut g = table();
        let mut dm = Seat {
            seats: vec![C, other],
            ..Default::default()
        };
        let mut helpers = vec![];
        if c.id == 6052 {
            real(&mut g, "Illness in the Ranks");
        }
        for p in ALL {
            fill(&mut g, p, Library, 4);
            if c.id != 32954 || p != A {
                let y = put(&mut g, p, BF);
                g.tap(y);
                helpers.push(y);
            }
            if matches!(c.id, 32954..=32957) {
                fill(&mut g, p, GY, 2);
            }
        }
        let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(x, A).with_x(2));
        assert!(dm.asked.is_empty());
        resolve(&mut g, &mut dm);
        assert_eq!(dm.asked, [C, other]);
        match c.id {
            6052..=6054 => {
                assert_eq!(ALL.map(|p| tokens(&g, p, Subtype::Spirit)), [3, 0, 3]);
                assert_eq!(life(&g, A), 28);
                assert_eq!(life(&g, C), if other == C { 28 } else { 20 });
                assert_eq!(life(&g, B), if other == B { 22 } else { 20 });
                if c.id == 6052 {
                    check_and_apply_sbas(&mut g, &mut TriggerQueue::new()).unwrap();
                    assert_eq!(ALL.map(|p| tokens(&g, p, Subtype::Spirit)), [0; 3]);
                }
            }
            33412 | 33413 => {
                assert_eq!(ALL.map(|p| hand(&g, p)), [3, 0, 3]);
                for (p, id) in ALL.into_iter().zip(helpers) {
                    assert_eq!(g.is_tapped(id), p != A && p != other);
                }
            }
            64795 | 64796 => {
                assert_eq!(ALL.map(|p| tokens(&g, p, Subtype::Treefolk)), [1, 0, 1]);
                assert_eq!(tokens(&g, A, Subtype::Elf), 2);
                assert_eq!(tokens(&g, other, Subtype::Elf), 2);
                assert_eq!(tokens(&g, if other == B { C } else { B }, Subtype::Elf), 0);
            }
            _ => {
                assert_eq!(
                    ALL.map(|p| hand(&g, p)),
                    [if c.id == 32954 { 0 } else { 2 }, 0, 2]
                );
                assert!(dm.objects.ends_with(&[A, other]));
                for p in ALL {
                    assert_eq!(
                        g.player(p).unwrap().graveyard.len(),
                        2 + usize::from(p == A) // Infernal Offering itself
                            + usize::from(p == C || p == A && c.id != 32954)
                            - usize::from(p == A || p == other)
                    );
                }
            }
        }
    }
}
fn arrive(g: &mut GameState, c: &Case, id: ObjectId, p: PlayerId) -> ObjectId {
    let stable = g.object(id).unwrap().stable_id;
    let mut dm = Seat {
        seats: vec![p],
        ..Default::default()
    };
    let t = g.new_object_id();
    g.push_to_stack(StackEntry::ability(
        t,
        A,
        vec![Effect::move_to_zone(
            ChooseSpec::SpecificObject(id),
            BF,
            false,
        )],
    ));
    resolve(g, &mut dm);
    let x = g.find_object_by_stable_id(stable).unwrap();
    if matches!(c.id, 62251..=62254) {
        assert_eq!(watch(g, x), 1);
        resolve(g, &mut dm);
    }
    assert_eq!(g.secret_chosen_player(x, A), Some(p));
    assert_eq!(g.secret_chosen_player(x, B), None);
    assert_eq!(g.secret_chosen_player(x, C), None);
    assert_eq!(g.chosen_player(x), None);
    x
}
fn candidate(g: &mut GameState, x: ObjectId) -> Option<LegalAction> {
    g.turn.priority_player = Some(A);
    refresh(g);
    ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==x))
}
fn opportunity(g: &mut GameState, c: &Case, p: PlayerId, walker: bool) -> Target {
    if matches!(c.id, 20520..=20522) {
        let d = subject(&json!({"route":"lightning-bolt","faces":["Lightning Bolt"]}));
        let id = g.create_object_from_definition(&d[0], p, Zone::Stack);
        let e = StackEntry::new(id, p).with_targets(vec![Target::Player(A)]);
        let t = Target::Object(e.target_id());
        g.push_to_stack(e);
        t
    } else if matches!(c.id, 62251..=62254) {
        let id = put(g, p, BF);
        g.turn.active_player = p;
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        let mut combat = CombatState::default();
        let target = if walker {
            let d = CardDefinitionBuilder::new(CardId::new(), "Walker")
                .card_types(vec![CardType::Planeswalker])
                .loyalty(4)
                .build();
            AttackTarget::Planeswalker(g.create_object_from_definition(&d, A, BF))
        } else {
            AttackTarget::Player(A)
        };
        combat.attackers.push(AttackerInfo {
            creature: id,
            target,
        });
        g.combat = Some(combat);
        Target::Object(id)
    } else {
        Target::Object(put(g, A, BF))
    }
}
fn secret(c: &Case) {
    let mut g = if c.id == 29159 { game() } else { table() };
    if matches!(c.id, 20521 | 29158 | 62253) {
        let x = src(&mut g, c);
        let _ = opportunity(&mut g, c, B, false);
        assert_eq!(g.secret_chosen_player(x, A), None);
        assert!(candidate(&mut g, x).is_none());
        g.set_secret_chosen_player(x, A, B);
        assert!(candidate(&mut g, x).is_some());
        return;
    }
    let id = g.create_object_from_definition(&c.def, A, Hand);
    let x = arrive(&mut g, c, id, B);
    if matches!(c.id, 20522 | 29157 | 62254) {
        let new = g.create_object_from_definition(&c.def, A, Hand);
        let y = arrive(&mut g, c, new, C);
        assert_eq!(g.secret_chosen_player(x, A), Some(B));
        assert_eq!(g.secret_chosen_player(y, A), Some(C));
        return;
    }
    if c.id == 29159 {
        assert!(g.are_opponents(A, B));
        return;
    }
    if c.id == 62252 {
        for walker in [true, false] {
            let mut h = g.clone();
            let _ = opportunity(&mut h, c, B, walker);
            assert_eq!(candidate(&mut h, x).is_some(), !walker);
        }
        return;
    }
    let mut source = x;
    for p in [B, C] {
        let t = opportunity(&mut g, c, p, false);
        let a = candidate(&mut g, source).expect("secret may be revealed");
        super::myriad::act(
            &mut g,
            A,
            a,
            &mut Seat {
                target: Some(t),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(g.secret_chosen_player(source, A), None);
        assert_eq!(g.chosen_player(source), Some(p));
        assert!(candidate(&mut g, source).is_none());
        if p == B {
            let z = g.move_object_by_effect(source, Exile).unwrap();
            source = arrive(&mut g, c, z, C);
            assert_ne!(source, x);
        }
    }
}
fn numbers(c: &Case) {
    for same in [false, true] {
        let mut g = if c.id == 74858 {
            let mut h = GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
            h.turn.active_player = A;
            h.turn.priority_player = Some(A);
            h.turn.turn_number = 2;
            h.turn.phase = Phase::FirstMain;
            h
        } else {
            table()
        };
        match c.id {
            74857 | 74858 => {
                let nums = if c.id == 74858 {
                    vec![4, 7, 7, 7]
                } else if same {
                    vec![2, 2, 2]
                } else {
                    vec![0, 1, 4]
                };
                let max = *nums.iter().max().unwrap();
                let min = *nums.iter().min().unwrap();
                let mut dm = Seat {
                    nums: nums.clone(),
                    wheel: true,
                    ..Default::default()
                };
                for i in 0..nums.len() {
                    let p = PlayerId(i as u8);
                    fill(&mut g, p, Hand, 1);
                    fill(&mut g, p, Library, 8);
                }
                spell(&mut g, c);
                resolve(&mut g, &mut dm);
                assert_eq!(dm.count, nums.len());
                for (i, n) in nums.into_iter().enumerate() {
                    let p = PlayerId(i as u8);
                    assert_eq!(life(&g, p), if n == max { 20 - n as i32 } else { 20 });
                    assert_eq!(hand(&g, p), if n == min { 1 } else { 7 });
                }
            }
            22061 | 22062 => {
                let x = src(&mut g, c);
                fill(&mut g, A, Library, 4);
                stage(&mut g, x, false, 0, vec![]);
                pop(&mut g);
                assert_eq!(g.exile.len(), 2);
                for &z in &g.exile {
                    assert!(!g.physical_card_viewable_by(z, A));
                }
                stage(&mut g, x, true, 0, vec![Target::Player(C)]);
                let mut dm = Seat {
                    nums: vec![1, if same { 1 } else { 3 }],
                    ..Default::default()
                };
                resolve(&mut g, &mut dm);
                assert_eq!(dm.count, 2);
                assert_eq!(g.battlefield.contains(&x), !same);
                assert_eq!(hand(&g, A), if same { 2 } else { 0 });
                assert_eq!(g.exile.len(), if same { 0 } else { 3 });
                for &z in &g.exile {
                    assert!(!g.physical_card_viewable_by(z, A));
                }
            }
            _ => {
                let mut x = src(&mut g, c);
                fill(&mut g, A, Library, 4);
                for i in 0..if c.id == 67545 { 2 } else { 1 } {
                    stage(&mut g, x, false, 0, vec![]);
                    let exact = same && c.id == 67546;
                    let mut dm = Seat {
                        seats: vec![C],
                        nums: vec![4, if exact { 4 } else { 2 }],
                        ..Default::default()
                    };
                    resolve(&mut g, &mut dm);
                    assert_eq!(dm.count, 2);
                    assert_eq!(g.battlefield.contains(&x), !exact);
                    assert_eq!(life(&g, C), if exact { 20 } else { 20 - 2 * (i + 1) });
                    assert_eq!(hand(&g, A), if exact { 0 } else { (i + 1) as usize });
                    if c.id == 67545 && i == 0 {
                        let z = g.move_object_by_effect(x, Exile).unwrap();
                        x = g.move_object_by_effect(z, BF).unwrap();
                    }
                }
            }
        }
    }
}
fn crown(c: &Case) {
    for flag in [false, true] {
        let mut g = table();
        if c.id == 23121 {
            if flag {
                put(&mut g, C, BF);
            }
            spell(&mut g, c);
            pop(&mut g);
            assert_eq!(g.monarch(), Some(A));
            continue;
        }
        let x = src(&mut g, c);
        match c.id {
            2814 | 46108 => {
                let aragorn = c.id == 2814;
                g.set_monarch(Some(if aragorn { A } else { C })).unwrap();
                let y = g.create_object_from_definition(
                    &CardDefinitionBuilder::new(CardId::new(), "Human")
                        .card_types(vec![CardType::Creature])
                        .subtypes(vec![Subtype::Human])
                        .power_toughness(PowerToughness::fixed(2, 2))
                        .build(),
                    B,
                    BF,
                );
                let z = put(&mut g, B, BF);
                stage(
                    &mut g,
                    x,
                    false,
                    if aragorn { 1 } else { 2 },
                    if flag {
                        vec![Target::Object(y)]
                    } else {
                        vec![]
                    },
                );
                if flag {
                    g.move_object_by_effect(y, GY).unwrap();
                }
                pop(&mut g);
                if aragorn {
                    assert_eq!(g.can_block(z), flag);
                } else {
                    assert_eq!(g.monarch(), Some(if flag { C } else { A }));
                }
            }
            15578 => {
                g.set_monarch(Some(if flag { A } else { C })).unwrap();
                refresh(&mut g);
                assert_eq!(g.object_has_ability(x, &StaticAbility::hexproof()), flag);
            }
            25939 => {
                let y = put(&mut g, C, BF);
                g.set_monarch(Some(C)).unwrap();
                assert_eq!(watch(&mut g, x), 1);
                assert_eq!(g.stack.last().unwrap().targets, vec![Target::Object(y)]);
                if flag {
                    g.set_monarch(Some(B)).unwrap();
                }
                pop(&mut g);
                assert_eq!(g.current_controller(y), Some(if flag { C } else { A }));
            }
            35002 => {
                g.set_monarch(Some(A)).unwrap();
                let src = put(&mut g, C, BF);
                refresh(&mut g);
                DealDamageEffect::new(2, ChooseSpec::SpecificObject(x))
                    .with_unpreventable(flag)
                    .execute(
                        &mut g,
                        &mut EffectContext::new_default(src, C).with_decision_maker(&mut First),
                    )
                    .unwrap();
                assert_eq!(g.counter_count(x, CounterType::PlusOnePlusOne), 2);
                assert_eq!(g.damage_on(x), if flag { 2 } else { 0 });
            }
            35003 => {
                let y = g.create_object_from_definition(&c.def, B, BF);
                let prev = if flag { A } else { C };
                stage(&mut g, y, false, 0, vec![Target::Player(prev)]);
                pop(&mut g);
                assert!(!g.can_become_monarch(B));
                assert_eq!(g.monarch(), Some(prev));
                stage(&mut g, x, false, 0, vec![Target::Player(B)]);
                pop(&mut g);
                assert_eq!(g.monarch(), Some(prev));
                assert!(!g.can_become_monarch(A));
            }
            37244 => {
                g.set_monarch(Some(if flag { A } else { B })).unwrap();
                g.establish_turn_start_continuous_control();
                g.set_monarch(Some(B)).unwrap();
                let mut q = TriggerQueue::new();
                try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                g.set_monarch(Some(C)).unwrap();
                assert_eq!(watch(&mut g, x), usize::from(flag));
                if flag {
                    pop(&mut g);
                    assert_eq!(life(&g, A), 22);
                    assert_eq!(life(&g, C), 18);
                }
            }
            47788 => {
                g.set_monarch(Some(C)).unwrap();
                if flag {
                    g.turn.active_player = C;
                    g.turn.priority_player = Some(C);
                }
                assert!(g.leave_game(C).unwrap());
                assert_eq!(g.monarch(), Some(A));
                assert!(g.battlefield.contains(&x));
            }
            _ => {
                g.set_monarch(Some(if c.id == 47787 { B } else { A }))
                    .unwrap();
                let y = if c.id == 47786 {
                    let mut d = body("Token");
                    d.card.is_token = true;
                    g.create_token_object_from_definition(&d, B, BF)
                } else {
                    put(&mut g, B, BF)
                };
                let stable = g.object(y).unwrap().stable_id;
                stage(&mut g, x, false, 1, vec![Target::Object(y)]);
                pop(&mut g);
                assert_eq!(g.exile.len(), 1);
                if c.id == 47786 {
                    check_and_apply_sbas(&mut g, &mut TriggerQueue::new()).unwrap();
                    assert!(g.find_object_by_stable_id(stable).is_none());
                }
                if c.id == 47789 {
                    g.move_object_by_effect(x, GY).unwrap();
                    assert_eq!(g.exile.len(), 1);
                }
                if flag && c.id == 47787 {
                    g.set_monarch(Some(A)).unwrap();
                    assert_eq!(g.exile.len(), 1);
                }
                // Resolution drains the duration-end return queue.
                let src = g.new_object_id();
                g.push_to_stack(StackEntry::ability(src, C, vec![Effect::become_monarch()]));
                pop(&mut g);
                assert_eq!(g.monarch(), Some(C));
                refresh(&mut g);
                if c.id == 47786 {
                    assert!(g.find_object_by_stable_id(stable).is_none());
                } else {
                    let z = g.find_object_by_stable_id(stable).unwrap();
                    assert!(g.battlefield.contains(&z));
                    assert_eq!(g.current_controller(z), Some(B));
                }
            }
        }
    }
}
fn players(c: &Case) {
    for flag in [false, true] {
        let mut g = table();
        let mut dm = seat();
        if matches!(c.id, 6925 | 6926) {
            let old = put(&mut g, A, BF);
            let mut foes = vec![];
            if c.id == 6925 {
                for p in [B, C] {
                    foes.push(put(&mut g, p, BF));
                }
            }
            fill(&mut g, A, Library, 2);
            spell(&mut g, c);
            pop(&mut g);
            assert_eq!(hand(&g, A), 1);
            let later = put(&mut g, C, BF);
            let s = g.new_object_id();
            g.effect_store.continuous_effects.add_effect(
                ContinuousEffect::new(
                    s,
                    A,
                    EffectTarget::Specific(old),
                    Modification::ChangeController(B),
                )
                .until(Until::EndOfTurn),
            );
            refresh(&mut g);
            assert_eq!(g.current_controller(old), Some(B));
            for y in [old, later] {
                assert_eq!(g.current_power(y), Some(2));
            }
            for y in foes {
                assert_eq!(g.current_power(y), Some(-2));
            }
            continue;
        }
        let x = src(&mut g, c);
        match c.id {
            27380 | 27381 => {
                g.turn.phase = Phase::Combat;
                g.turn.step = Some(Step::BeginCombat);
                g.write_life_total(B, 23);
                g.write_life_total(C, 19);
                let mut q = TriggerQueue::new();
                ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
                q.entries.retain(|e| e.source == x);
                assert_eq!(q.entries.len(), 1);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                if flag {
                    g.write_life_total(C, 20);
                }
                pop(&mut g);
                g.write_life_total(C, 24);
                refresh(&mut g);
                assert_eq!(
                    g.object_has_ability(x, &StaticAbility::double_strike()),
                    !flag
                );
            }
            54631 | 54632 | 54634 | 54635 => {
                let mut group = vec![x];
                if c.id == 54631 {
                    g.player_mut(A).unwrap().mana_pool.colorless = 1;
                }
                if matches!(c.id, 54634 | 54635) {
                    for p in ALL {
                        let y =
                            g.create_object_from_definition(&body("Kobolds of Kher Keep"), p, BF);
                        if p == B {
                            g.tap(y);
                        }
                        group.push(y);
                    }
                }
                stage(&mut g, x, false, 0, vec![]);
                assert!(g.stack.last().unwrap().targets.is_empty());
                resolve(&mut g, &mut dm);
                assert_eq!(dm.asked, [C]);
                for y in group {
                    assert_eq!(g.current_controller(y), Some(C));
                    if matches!(c.id, 54634 | 54635) {
                        assert!(g.is_tapped(y));
                    }
                }
                if c.id == 54631 {
                    assert_eq!(g.player(A).unwrap().mana_pool.colorless, 1);
                }
            }
            55995 | 55996 => {
                fill(&mut g, A, Hand, 2);
                fill(&mut g, A, Library, 9);
                fill(&mut g, B, Hand, 1);
                fill(&mut g, C, Hand, 5);
                if flag {
                    real(&mut g, "Thought Reflection");
                }
                stage(&mut g, x, false, 0, vec![]);
                resolve(&mut g, &mut dm);
                assert_eq!(dm.asked, [C]);
                assert_eq!(hand(&g, A), if flag { 8 } else { 5 });
            }
            59732 => {
                let ours = put(&mut g, A, GY);
                put(&mut g, C, GY);
                let y = put(&mut g, C, GY);
                let key = g.object(y).unwrap().stable_id;
                dm.who = Some(y);
                stage(&mut g, x, false, 0, vec![Target::Object(ours)]);
                resolve(&mut g, &mut dm);
                assert_eq!(dm.asked, [C]);
                assert!(dm.objects.contains(&C));
                assert_eq!(hand(&g, A), 1);
                assert!(
                    g.player(C)
                        .unwrap()
                        .hand
                        .contains(&g.find_object_by_stable_id(key).unwrap())
                );
            }
            68714 => {
                let y = put(&mut g, B, Hand);
                stage(&mut g, x, true, 0, vec![]);
                if flag {
                    g.move_object_by_effect(y, GY).unwrap();
                    put(&mut g, C, Hand);
                }
                pop(&mut g);
                assert_eq!(life(&g, B), if flag { 10 } else { 20 });
                assert_eq!(life(&g, C), if flag { 20 } else { 10 });
            }
            70083 => {
                let p = if flag { A } else { C };
                let y = put(&mut g, p, BF);
                let key = g.object(y).unwrap().stable_id;
                stage(&mut g, x, false, 0, vec![]);
                resolve(&mut g, &mut dm);
                assert_eq!(dm.asked, [C]);
                assert!(!g.battlefield.contains(&y));
                assert_eq!(g.exile.len(), 1);
                g.turn.phase = Phase::Ending;
                g.turn.step = Some(Step::End);
                let mut q = TriggerQueue::new();
                ironsmith::generate_and_queue_step_triggers(&mut g, &mut q);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                assert_eq!(g.stack.len(), 1);
                pop(&mut g);
                assert!(
                    g.battlefield
                        .contains(&g.find_object_by_stable_id(key).unwrap())
                );
            }
            _ => unreachable!(),
        }
    }
}
fn attack(c: &Case) {
    for flag in [false, true] {
        let mut g = table();
        let x = src(&mut g, c);
        g.turn.active_player = B;
        g.turn.priority_player = Some(B);
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        let y = put(&mut g, B, BF);
        g.remove_summoning_sickness(y);
        fill(&mut g, B, Library, 2);
        if c.id == 8472 {
            g.write_life_total(B, if flag { 18 } else { 20 });
        }
        let to = if c.id == 25102 && !flag {
            let w = g.create_object_from_definition(
                &CardDefinitionBuilder::new(CardId::new(), "Walker")
                    .card_types(vec![CardType::Planeswalker])
                    .loyalty(4)
                    .build(),
                C,
                BF,
            );
            AttackTarget::Planeswalker(w)
        } else {
            AttackTarget::Player(if flag || c.id == 8472 { C } else { A })
        };
        refresh(&mut g);
        let mut q = TriggerQueue::new();
        let mut combat = CombatState::default();
        ironsmith::apply_attacker_declarations(
            &mut g,
            &mut combat,
            &mut q,
            &[AttackerDeclaration {
                creature: y,
                target: to,
            }],
        )
        .unwrap();
        g.combat = Some(combat);
        refresh(&mut g);
        if c.id == 6682 {
            assert_eq!(
                g.object_has_ability(y, &StaticAbility::double_strike()),
                flag
            );
            continue;
        }
        q.entries.retain(|e| e.source == x);
        assert_eq!(q.entries.len(), usize::from(flag));
        if flag {
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
            pop(&mut g);
        }
        if c.id == 8472 {
            assert_eq!(hand(&g, B), usize::from(flag));
            assert_eq!(
                g.counter_count(x, CounterType::PlusOnePlusOne),
                if flag { 2 } else { 0 }
            );
        } else {
            assert_eq!(g.object_has_ability(y, &StaticAbility::menace()), flag);
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "master" => master(c),
        "offer" => offer(c),
        "secret" => secret(c),
        "numbers" => numbers(c),
        "crown" => crown(c),
        "players" => players(c),
        "attack" => attack(c),
        _ => unreachable!(),
    }
}
