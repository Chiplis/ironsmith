//! Exercise the loss checkpoint separately from spell and trigger resolution.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo, CastingMethod, ChooseSpec, CombatState, DecisionMaker,
    Effect, LegalAction, StackEntry, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectObjectsContext, TargetsContext},
    game_loop::{
        execute_combat_damage_step, generate_and_queue_step_triggers,
        put_triggers_on_stack_with_dm, queue_combat_damage_triggers, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    rules::state_based::apply_state_based_actions_with,
    triggers::Trigger,
};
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
#[derive(Default)]
struct Choice(Vec<ObjectId>);
impl DecisionMaker for Choice {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        true
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        assert!(c.requirements[0].legal_targets.contains(&Target::Player(B)));
        vec![Target::Player(B)]
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let n = c.max.unwrap_or(c.min);
        let v: Vec<_> = self
            .0
            .iter()
            .filter(|&&x| c.candidates.iter().any(|o| o.legal && o.id == x))
            .take(n)
            .copied()
            .collect();
        self.0.retain(|x| !v.contains(x));
        assert!(v.len() >= c.min, "unexpected choice {}", c.description);
        v
    }
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn play(g: &mut GameState, e: StackEntry) {
    g.push_to_stack(e);
    resolve(g);
}
fn act(g: &mut GameState, p: PlayerId, es: Vec<Effect>) {
    let src = g.create_object_from_definition(&body(), p, Zone::Exile);
    play(g, StackEntry::ability(src, p, es));
}
fn cast(g: &mut GameState, d: &CardDefinition, p: PlayerId, targets: Vec<Target>) -> ObjectId {
    let id = g.create_object_from_definition(d, p, Zone::Stack);
    let stable = g.object(id).unwrap().stable_id;
    play(g, StackEntry::new(id, p).with_targets(targets));
    g.find_object_by_stable_id(stable).unwrap()
}
fn body() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Guard")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(4, 9))
        .build()
}
fn named(n: &str, r: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":r,"faces":[n]})).remove(0)
}
fn put(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(d, p, Zone::Battlefield)
}
fn library(g: &mut GameState, p: PlayerId, n: usize) {
    let d = body();
    for _ in 0..n {
        g.create_object_from_definition(&d, p, Zone::Library);
    }
}
fn life(g: &GameState, p: PlayerId) -> i32 {
    g.player(p).unwrap().life
}
fn lost(g: &GameState, p: PlayerId) -> bool {
    g.player(p).unwrap().has_lost
}
fn sba(g: &mut GameState) {
    apply_state_based_actions_with(g, &mut First).unwrap();
}
fn drain(g: &mut GameState, id: ObjectId) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == id);
    q
}
fn stack(g: &mut GameState, q: &mut TriggerQueue, n: usize) {
    assert_eq!(q.entries.len(), n);
    put_triggers_on_stack_with_dm(g, q, &mut Choice::default()).unwrap();
}
fn one(g: &mut GameState, id: ObjectId) {
    let mut q = drain(g, id);
    stack(g, &mut q, 1);
    resolve(g);
}
fn ability(d: &CardDefinition, id: ObjectId, active: bool) -> StackEntry {
    let effects = d
        .abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Activated(x) if active && !x.is_mana_ability() => Some(x.effects.clone()),
            AbilityKind::Triggered(x) if !active => Some(x.effects.clone()),
            _ => None,
        })
        .last()
        .unwrap();
    StackEntry::ability(id, A, effects)
}
fn steal(g: &mut GameState, id: ObjectId) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(
            src,
            B,
            EffectTarget::Specific(id),
            Modification::ChangeController(B),
        )
        .until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
    assert_eq!(g.current_controller(id), Some(B));
}
fn history(g: &GameState, p: PlayerId, gain: u32, loss: u32) {
    let h = &g.turn_store.turn_history;
    assert_eq!(
        (
            h.total_life_gained_for_players(&[p]),
            h.total_life_lost_for_players(&[p])
        ),
        (gain, loss)
    );
}
fn reversal(c: &Case) {
    for why in match c.id {
        63524 => vec!["ability", "poison", "draw", "life"],
        63518 => vec!["ability", "life"],
        63526 => vec!["expired", "life"],
        _ => vec!["life"],
    } {
        let team = c.id == 63523;
        let mut g = if team { table(true) } else { game() };
        let draws = if c.id == 63522 { 6 } else { 7 };
        library(&mut g, A, draws);
        let id = cast(&mut g, &c.def, A, vec![]);
        assert_eq!(g.object(id).unwrap().zone, Zone::Exile);
        if c.id == 63519 {
            act(&mut g, B, vec![Effect::win_the_game()]);
            assert!(lost(&g, A));
            continue;
        }
        if c.id == 63520 {
            let angel = put(&mut g, &named("Platinum Angel", "platinum-angel"), A);
            g.write_life_total(A, 0);
            sba(&mut g);
            assert_eq!(life(&g, A), 0);
            assert!(!lost(&g, A));
            assert!(g.player(A).unwrap().hand.is_empty());
            g.move_object_by_effect(angel, Zone::Exile).unwrap();
        }
        if c.id == 63521 {
            g.write_life_total(B, 0);
        }
        if why == "expired" {
            ironsmith::turn::execute_cleanup_step(&mut g);
            g.next_turn();
        }
        match why {
            "ability" => {
                g.write_life_total(A, 4);
                act(&mut g, A, vec![Effect::lose_the_game()]);
            }
            "poison" => {
                g.add_player_counters_with_source(A, CounterType::Poison, 10, None, None)
                    .unwrap();
                sba(&mut g);
            }
            "draw" => {
                act(&mut g, A, vec![Effect::draw(8)]);
                sba(&mut g);
            }
            _ if team => act(&mut g, B, vec![Effect::lose_the_game()]),
            _ => {
                g.write_life_total(A, -5);
                sba(&mut g);
            }
        }
        if why == "expired" {
            assert!(lost(&g, A));
            continue;
        }
        assert!(!lost(&g, A));
        assert_eq!(life(&g, A), 1);
        assert_eq!(
            g.player(A).unwrap().hand.len(),
            if why == "draw" { 7 } else { draws }
        );
        if team {
            assert_eq!(life(&g, B), 1);
            assert!(!lost(&g, B));
            assert!(g.player(B).unwrap().hand.is_empty());
            history(&g, A, 0, 29);
            history(&g, B, 0, 0);
        }
        if c.id == 63518 {
            if why == "ability" {
                history(&g, A, 0, 3);
            } else {
                history(&g, A, 6, 0);
            }
        }
        if c.id == 63521 {
            assert!(lost(&g, B));
        }
        sba(&mut g);
        assert_eq!(lost(&g, A), draws < 7 || matches!(why, "poison" | "draw"));
        if c.id == 63526 {
            g.write_life_total(A, 0);
            sba(&mut g);
            assert!(lost(&g, A));
        }
    }
}
fn lich(c: &Case) {
    let mut g = game();
    if c.id == 44825 {
        put(&mut g, &c.def, A);
        g.write_life_total(A, 0);
        sba(&mut g);
        assert!(lost(&g, A));
        return;
    }
    if c.id == 44824 {
        library(&mut g, A, 3);
        put(&mut g, &c.def, A);
        let d = named("Words of Worship", "words-of-worship");
        let src = put(&mut g, &d, A);
        play(&mut g, ability(&d, src, true));
        act(&mut g, A, vec![Effect::gain_life(1)]);
        assert_eq!(life(&g, A), 25);
        assert!(g.player(A).unwrap().hand.is_empty());
        act(&mut g, A, vec![Effect::gain_life(1)]);
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
        return;
    }
    let id = cast(&mut g, &c.def, A, vec![]);
    assert_eq!(life(&g, A), 0);
    sba(&mut g);
    assert!(!lost(&g, A));
    match c.id {
        38628 | 38629 => {
            steal(&mut g, id);
            assert_eq!(life(&g, B), 20);
            assert!(drain(&mut g, id).entries.is_empty());
            sba(&mut g);
            assert!(lost(&g, A));
        }
        38632 => {
            act(&mut g, A, vec![Effect::lose_life(2)]);
            assert_eq!(life(&g, A), -2);
            act(
                &mut g,
                B,
                vec![Effect::deal_damage(3, ChooseSpec::SpecificPlayer(A))],
            );
            sba(&mut g);
            assert_eq!(life(&g, A), -5);
            assert!(!lost(&g, A));
            assert_eq!(drain(&mut g, id).entries.len(), 1);
        }
        38634 => {
            g.move_object_by_effect(id, Zone::Graveyard).unwrap();
            sba(&mut g);
            assert!(lost(&g, A));
            assert!(g.stack.is_empty());
        }
        38635 | 38636 => {
            for mode in 0..3 {
                let mut h = g.clone();
                if mode == 0 {
                    h.write_life_total(A, 5);
                } else {
                    let d = if mode == 1 {
                        named("Phyrexian Unlife", "phyrexian-unlife")
                    } else {
                        named("Platinum Angel", "platinum-angel")
                    };
                    put(&mut h, &d, A);
                }
                h.move_object_by_effect(id, Zone::Graveyard).unwrap();
                sba(&mut h);
                assert!(!lost(&h, A));
                one(&mut h, id);
                assert_eq!(lost(&h, A), mode != 2);
            }
        }
        38630 | 38631 => {
            let mut sources = vec![id];
            if c.id == 38630 {
                sources.push(put(&mut g, &c.def, A));
                library(&mut g, A, 6);
                act(&mut g, A, vec![Effect::gain_life(2)]);
                assert_eq!(g.player(A).unwrap().hand.len(), 2);
            }
            let mut chosen = vec![];
            for _ in &sources {
                let x = put(&mut g, &body(), A);
                let aura = put(&mut g, &named("Holy Strength", "holy-strength"), A);
                assert!(g.attach_object_to_target(aura, AttachmentTarget::Object(x)));
                chosen.extend([x, aura]);
            }
            act(
                &mut g,
                B,
                vec![Effect::deal_damage(2, ChooseSpec::SpecificPlayer(A))],
            );
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            q.entries.retain(|e| sources.contains(&e.source));
            stack(&mut g, &mut q, sources.len());
            let mut dm = Choice(chosen.clone());
            for i in 1..=sources.len() {
                resolve_stack_entry_with(&mut g, &mut dm)
                    .unwrap()
                    .expect_complete();
                assert_eq!(
                    chosen.iter().filter(|x| !g.battlefield.contains(x)).count(),
                    2 * i
                );
            }
            assert!(!lost(&g, A));
            if c.id == 38630 {
                g.move_object_by_effect(id, Zone::Graveyard).unwrap();
                sba(&mut g);
                assert!(!lost(&g, A));
                one(&mut g, id);
                assert!(lost(&g, A));
            }
        }
        _ => unreachable!(),
    }
}
fn mastery(c: &Case) {
    let mut g = game();
    let id = put(&mut g, &c.def, A);
    let mut pool = vec![];
    for z in [
        Zone::Battlefield,
        Zone::Hand,
        Zone::Hand,
        Zone::Graveyard,
        Zone::Graveyard,
    ] {
        pool.push(g.create_object_from_definition(&body(), A, z));
    }
    pool.push(id);
    let stable: Vec<_> = pool
        .iter()
        .map(|&x| g.object(x).unwrap().stable_id)
        .collect();
    let n = match c.id {
        38639 => 6,
        38640 => 8,
        _ => 5,
    };
    act(
        &mut g,
        B,
        vec![Effect::deal_damage(n, ChooseSpec::SpecificPlayer(A))],
    );
    let mut q = drain(&mut g, id);
    stack(&mut g, &mut q, 1);
    resolve_stack_entry_with(&mut g, &mut Choice(pool))
        .unwrap()
        .expect_complete();
    for x in stable.iter().take((n as usize).min(6)) {
        let y = g.find_object_by_stable_id(*x).unwrap();
        assert_eq!(g.object(y).unwrap().zone, Zone::Exile);
    }
    if n == 5 {
        assert!(g.battlefield.contains(&id));
        assert!(!lost(&g, A));
    } else {
        one(&mut g, id);
        assert!(lost(&g, A));
    }
}
fn firesong(c: &Case) {
    let mut g = game();
    let id = put(&mut g, &c.def, A);
    let expected = match c.id {
        23993 => {
            let d = named("Renewed Faith", "renewed-faith");
            let src = g.create_object_from_definition(&d, A, Zone::Graveyard);
            g.push_to_stack(ability(&d, src, false));
            resolve_stack_entry_with(&mut g, &mut Choice::default())
                .unwrap()
                .expect_complete();
            assert_eq!(life(&g, A), 22);
            assert!(drain(&mut g, id).entries.is_empty());
            cast(&mut g, &d, A, vec![]);
            assert_eq!(life(&g, A), 28);
            1
        }
        23994 => {
            cast(
                &mut g,
                &named("Lightning Helix", "lightning-helix"),
                A,
                vec![Target::Player(B)],
            );
            assert_eq!((life(&g, A), life(&g, B)), (26, 17));
            2
        }
        23996 => {
            cast(
                &mut g,
                &named("Lightning Bolt", "lightning-bolt"),
                A,
                vec![Target::Player(A)],
            );
            assert_eq!(life(&g, A), 20);
            history(&g, A, 3, 3);
            0
        }
        23997 => {
            let t = put(&mut g, &body(), A);
            cast(
                &mut g,
                &named("Swords to Plowshares", "swords-to-plowshares"),
                B,
                vec![Target::Object(t)],
            );
            assert_eq!(life(&g, A), 24);
            1
        }
        _ => {
            for _ in 0..3 {
                put(&mut g, &body(), B);
            }
            cast(
                &mut g,
                &named("Congregate", "congregate"),
                A,
                vec![Target::Player(A)],
            );
            assert_eq!(life(&g, A), 28);
            1
        }
    };
    let mut q = drain(&mut g, id);
    assert_eq!(q.entries.len(), expected);
    if c.id == 23999 {
        let mut invalid = vec![];
        for ty in [CardType::Planeswalker, CardType::Battle] {
            let d = CardDefinitionBuilder::new(CardId::new(), "Ineligible permanent")
                .card_types(vec![ty])
                .build();
            let x = put(&mut g, &d, B);
            g.add_counters(
                x,
                if ty == CardType::Battle {
                    CounterType::Defense
                } else {
                    CounterType::Loyalty
                },
                4,
            );
            invalid.push(x);
        }
        let e = ability(&c.def, id, false);
        let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            &g,
            e.ability_effects.as_ref().unwrap(),
            A,
            Some(id),
            None,
        );
        let legal = &req[0].legal_targets;
        assert!(legal.contains(&Target::Object(id)) && legal.contains(&Target::Player(B)));
        for x in invalid {
            assert!(!legal.contains(&Target::Object(x)));
        }
    }
    let before = life(&g, B);
    stack(&mut g, &mut q, expected);
    for _ in 0..expected {
        resolve(&mut g);
    }
    assert_eq!(life(&g, B), before - 3 * expected as i32);
}
fn destiny(c: &Case) {
    for amount in [4, 5] {
        let mut g = game();
        for d in &c.faces {
            g.register_linked_face_definition(d);
        }
        let front = put(&mut g, &c.faces[0], A);
        let id = if c.id == 20759 {
            let d = named("Clone", "clone");
            // The first menu option can be "Don't copy". Choose the Angel
            // explicitly so the later loss tests the single-faced copy.
            struct CopyAngel(ObjectId);
            impl DecisionMaker for CopyAngel {
                fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
                    c.can_accept
                }
                fn decide_options(
                    &mut self,
                    g: &GameState,
                    c: &ironsmith::decisions::context::SelectOptionsContext,
                ) -> Vec<usize> {
                    if let Some(o) = c
                        .options
                        .iter()
                        .find(|o| o.legal && o.object_id == Some(self.0))
                    {
                        vec![o.index]
                    } else {
                        First.decide_options(g, c)
                    }
                }
                fn decide_objects(
                    &mut self,
                    _: &GameState,
                    c: &SelectObjectsContext,
                ) -> Vec<ObjectId> {
                    assert!(c.candidates.iter().any(|o| o.legal && o.id == self.0));
                    vec![self.0]
                }
            }
            let spell = g.create_object_from_definition(&d, A, Zone::Stack);
            let stable = g.object(spell).unwrap().stable_id;
            g.push_to_stack(StackEntry::new(spell, A));
            resolve_stack_entry_with(&mut g, &mut CopyAngel(front))
                .unwrap()
                .expect_complete();
            let clone = g.find_object_by_stable_id(stable).unwrap();
            assert!(g.battlefield.contains(&clone));
            assert_eq!(g.current_name(clone), g.current_name(front));
            g.move_object_by_effect(front, Zone::Exile).unwrap();
            clone
        } else {
            front
        };
        g.write_life_total(A, 5);
        act(&mut g, A, vec![Effect::lose_life(amount)]);
        assert!(g.stack.is_empty());
        if amount == 4 {
            assert_eq!(life(&g, A), 1);
            assert!(!lost(&g, A));
        } else if c.id == 20759 {
            assert!(lost(&g, A));
        } else {
            assert_eq!(life(&g, A), 3);
            assert_eq!(g.current_name(id).as_deref(), Some("Angelic Enforcer"));
            assert!(!lost(&g, A));
        }
    }
}
fn floor(c: &Case) {
    let team = matches!(c.id, 2276 | 2277 | 57797);
    let mut g = if team { table(true) } else { game() };
    if matches!(c.id, 2273 | 2277) {
        for start in [5, 17] {
            let mut h = g.clone();
            h.write_life_total(A, start);
            let src = h.create_object_from_definition(&c.def, A, Zone::Graveyard);
            let e = ability(&c.def, src, true);
            h.move_object_by_effect(src, Zone::Exile).unwrap();
            play(&mut h, e);
            assert_eq!(life(&h, A), 10);
            history(
                &h,
                A,
                (10 - start).max(0) as u32,
                (start - 10).max(0) as u32,
            );
            if team {
                assert_eq!(life(&h, B), 10);
                history(&h, B, 0, 0);
            }
        }
        return;
    }
    let id = put(&mut g, &c.def, A);
    if c.name == "Angel of Grace" {
        play(&mut g, ability(&c.def, id, false));
    }
    if c.name == "Serra the Benevolent" {
        put(&mut g, &body(), A);
        play(&mut g, ability(&c.def, id, true));
    }
    let foe = if team { C } else { B };
    let d = CardDefinitionBuilder::new(CardId::new(), "Healer")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(5, 6))
        .lifelink()
        .build();
    let src = put(&mut g, &d, foe);
    for &p in if team { &[A, B][..] } else { &[A][..] } {
        let mut h = g.clone();
        h.write_life_total(A, 3);
        let before = life(&h, foe);
        play(
            &mut h,
            StackEntry::ability(
                src,
                foe,
                vec![Effect::deal_damage(5, ChooseSpec::SpecificPlayer(p))],
            ),
        );
        assert_eq!(life(&h, A), 1);
        assert_eq!(life(&h, foe), before + 5);
        act(&mut h, A, vec![Effect::lose_life(3)]);
        assert_eq!(life(&h, A), -2);
        sba(&mut h);
        assert!(lost(&h, A));
    }
    if matches!(c.id, 57796 | 64454) {
        put(&mut g, &named("Platinum Angel", "platinum-angel"), A);
        g.write_life_total(A, 0);
        act(
            &mut g,
            B,
            vec![Effect::deal_damage(4, ChooseSpec::SpecificPlayer(A))],
        );
        assert_eq!(life(&g, A), -4);
    }
    if c.id == 64457 {
        act(&mut g, A, vec![Effect::lose_the_game()]);
        assert!(lost(&g, A));
    }
}
fn totals(c: &Case) {
    match c.scenario.as_str() {
        "counts" => {
            let shaman = c.name.starts_with("Shaman");
            for n in [0, 3] {
                let mut g = game();
                g.write_life_total(A, 1);
                put(&mut g, &body(), A);
                put(&mut g, &body(), A);
                let e = if shaman {
                    let id = put(&mut g, &c.def, A);
                    ability(&c.def, id, true)
                } else {
                    StackEntry::new(g.create_object_from_definition(&c.def, A, Zone::Stack), A)
                };
                g.push_to_stack(e);
                for _ in 0..n {
                    put(&mut g, &body(), B);
                }
                resolve(&mut g);
                let a = 2 + i32::from(shaman);
                assert_eq!((life(&g, A), life(&g, B)), (a, n));
                history(&g, A, (a - 1) as u32, 0);
                history(&g, B, 0, (20 - n) as u32);
                sba(&mut g);
                assert_eq!(lost(&g, B), n == 0);
            }
        }
        "equal" => {
            let mut g = table(false);
            g.write_life_total(A, 7);
            g.write_life_total(B, 28);
            let high = c.id == 2861;
            let w = CardDefinitionBuilder::new(CardId::new(), "Observer")
                .card_types(vec![CardType::Enchantment])
                .with_trigger(Trigger::you_gain_life(), vec![Effect::draw(1)])
                .build();
            let obs = put(&mut g, &w, A);
            if high {
                let id = put(&mut g, &c.def, A);
                play(&mut g, ability(&c.def, id, false));
            } else {
                cast(&mut g, &c.def, A, vec![]);
            }
            for p in [A, B, C] {
                assert_eq!(life(&g, p), if high { 28 } else { 7 });
            }
            assert_eq!(drain(&mut g, obs).entries.len(), usize::from(high));
            history(&g, C, if high { 8 } else { 0 }, if high { 0 } else { 13 });
        }
        "beacon" => {
            for start in [-10, 7] {
                let mut g = game();
                put(&mut g, &named("Platinum Angel", "platinum-angel"), A);
                g.write_life_total(A, start);
                let w = CardDefinitionBuilder::new(CardId::new(), "Observer")
                    .card_types(vec![CardType::Enchantment])
                    .with_trigger(
                        if start > 0 {
                            Trigger::you_gain_life()
                        } else {
                            Trigger::you_lose_life()
                        },
                        vec![Effect::draw(1)],
                    )
                    .build();
                let obs = put(&mut g, &w, A);
                cast(&mut g, &c.def, A, vec![Target::Player(A)]);
                assert_eq!(life(&g, A), 2 * start);
                assert_eq!(drain(&mut g, obs).entries.len(), 1);
            }
        }
        "children" => {
            let mut g = game();
            let id = put(&mut g, &c.def, A);
            let mut h = g.clone();
            act(&mut h, A, vec![Effect::lose_life(20)]);
            sba(&mut h);
            assert!(lost(&h, A));
            act(&mut g, A, vec![Effect::lose_life(5), Effect::gain_life(3)]);
            let e = ability(&c.def, id, true);
            g.move_object_by_effect(id, Zone::Graveyard).unwrap();
            play(&mut g, e);
            assert_eq!(life(&g, A), 23);
        }
        "remedy" => {
            for n in 0..=3 {
                let mut g = game();
                for _ in 0..n {
                    put(&mut g, &c.def, A);
                }
                act(&mut g, B, vec![Effect::gain_life(3)]);
                assert_eq!(life(&g, B), if n == 0 { 23 } else { 17 });
            }
        }
        _ => unreachable!(),
    }
}
fn worldfire(c: &Case) {
    let mut g = game();
    g.write_life_total(B, 8);
    let d = CardDefinitionBuilder::new(CardId::new(), "Observer")
        .card_types(vec![CardType::Enchantment])
        .with_trigger(Trigger::you_lose_life(), vec![Effect::gain_life(7)])
        .with_trigger(
            Trigger::this_leaves_battlefield(),
            vec![Effect::gain_life(2)],
        )
        .build();
    let src = put(&mut g, &d, A);
    for p in [A, B] {
        for z in [Zone::Graveyard, Zone::Hand] {
            g.create_object_from_definition(&body(), p, z);
        }
    }
    let spell = cast(&mut g, &c.def, A, vec![]);
    assert!(g.battlefield.is_empty());
    assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
    assert!(g.player(A).unwrap().graveyard.contains(&spell));
    assert!(g.player(B).unwrap().graveyard.is_empty());
    for p in [A, B] {
        assert_eq!(life(&g, p), 1);
        assert!(g.player(p).unwrap().hand.is_empty());
    }
    history(&g, A, 0, 19);
    history(&g, B, 0, 7);
    one(&mut g, src);
    assert_eq!(life(&g, A), 3);
}
fn reanimate(c: &Case) {
    for n in [4, 5] {
        let mut g = game();
        g.write_life_total(A, n);
        let fixed = c.id == 52469;
        let d = if fixed {
            named("Platinum Emperion", "platinum-emperion")
        } else {
            named("Loxodon Hierarch", "loxodon-hierarch")
        };
        let card = g.create_object_from_definition(&d, A, Zone::Graveyard);
        let stable = g.object(card).unwrap().stable_id;
        cast(&mut g, &c.def, A, vec![Target::Object(card)]);
        let id = g.find_object_by_stable_id(stable).unwrap();
        assert!(g.battlefield.contains(&id));
        assert_eq!(life(&g, A), if fixed { n } else { n - 4 });
        sba(&mut g);
        assert_eq!(lost(&g, A), !fixed && n == 4);
        if !fixed && n > 4 {
            one(&mut g, id);
            assert_eq!(life(&g, A), n);
        }
    }
}
fn triska(c: &Case) {
    for mode in 0..2 {
        let mut g = game();
        let id = put(&mut g, &c.def, A);
        let mut e = ability(&c.def, id, false);
        e.chosen_modes = Some(vec![mode]);
        if c.id == 69813 {
            g.write_life_total(A, 13);
            g.write_life_total(B, 13);
        }
        if c.id == 69814 {
            g.write_life_total(A, 1);
            g.write_life_total(B, 13);
        }
        play(&mut g, e);
        match c.id {
            69813 => assert!(lost(&g, A) && lost(&g, B)),
            69814 => assert!(lost(&g, B) && !lost(&g, A)),
            _ => {
                let n = if mode == 0 { 21 } else { 19 };
                assert_eq!((life(&g, A), life(&g, B)), (n, n));
            }
        }
    }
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
fn lurking(c: &Case) {
    let sygg = c.name.starts_with("Sygg");
    for active in [A, C] {
        for n in [0, 2, 4] {
            let mut g = table(false);
            g.turn.active_player = active;
            // Sygg offers its controller a draw. Ludevic offers the active player one.
            let drawer = if sygg { A } else { active };
            library(&mut g, A, 3);
            library(&mut g, C, 3);
            if n != 0 {
                act(
                    &mut g,
                    B,
                    vec![
                        Effect::gain_life(6),
                        Effect::pay_life(1),
                        Effect::deal_damage(n - 1, ChooseSpec::SpecificPlayer(B)),
                    ],
                );
                assert_eq!(life(&g, B), 26 - n);
                if matches!(c.id, 64758 | 39846) {
                    act(&mut g, C, vec![Effect::lose_life(n)]);
                }
            }
            if matches!(c.id, 64753 | 39838) {
                g.concede_game(B).unwrap();
            }
            let id = put(&mut g, &c.def, A);
            let mut q = step(&mut g, false);
            q.entries.retain(|x| x.source == id);
            let triggered = !sygg || n >= 3;
            stack(&mut g, &mut q, usize::from(triggered));
            if triggered {
                assert!(g.stack.last().unwrap().targets.is_empty());
                if c.id == 39843 && n == 0 {
                    act(&mut g, B, vec![Effect::lose_life(1)]);
                }
                resolve_stack_entry_with(&mut g, &mut Choice::default())
                    .unwrap()
                    .expect_complete();
            }
            for p in [A, C] {
                assert_eq!(
                    g.player(p).unwrap().hand.len(),
                    usize::from(p == drawer && triggered && (n > 0 || c.id == 39843)),
                    "recipient {p:?}, active {active:?}, amount lost {n}"
                );
            }
        }
    }
}
fn angels(c: &Case) {
    let regna = c.name.starts_with("Regna");
    let threshold = if c.name == "Resplendent Angel" { 5 } else { 1 };
    for n in [threshold - 1, threshold, 12] {
        let mut g = if regna { table(true) } else { game() };
        let p = if regna { B } else { A };
        if n >= 2 {
            act(&mut g, p, vec![Effect::gain_life(n / 2)]);
        }
        if n > 0 {
            act(
                &mut g,
                if regna && n == 1 { B } else { A },
                vec![Effect::gain_life(n - n / 2)],
            );
        }
        act(&mut g, p, vec![Effect::lose_life(n + 1)]);
        let id = put(&mut g, &c.def, A);
        let mut q = step(&mut g, false);
        q.entries.retain(|e| e.source == id);
        stack(&mut g, &mut q, usize::from(n >= threshold));
        if n < threshold {
            act(&mut g, A, vec![Effect::gain_life(5)]);
            assert!(drain(&mut g, id).entries.is_empty());
        } else {
            resolve(&mut g);
            let st = if regna {
                Subtype::Warrior
            } else if threshold == 5 {
                Subtype::Angel
            } else {
                Subtype::Bat
            };
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&x| x != id && g.current_has_subtype(x, st))
                    .count(),
                if regna { 2 } else { 1 }
            );
        }
    }
}
fn blood(c: &Case) {
    let mut g = table(false);
    let tyrant = c.id == 7118;
    act(&mut g, B, vec![Effect::lose_life(3), Effect::gain_life(5)]);
    let id = put(&mut g, &c.def, A);
    if c.id == 3144 {
        put(&mut g, &c.def, A);
    }
    let mut q = step(&mut g, tyrant);
    stack(&mut g, &mut q, if c.id == 3144 { 2 } else { 1 });
    resolve(&mut g);
    if tyrant {
        assert_eq!(g.counter_count(id, CounterType::PlusOnePlusOne), 4);
        for p in [A, B, C, PlayerId(3)] {
            assert_eq!(life(&g, p), if p == B { 21 } else { 19 });
        }
    } else {
        assert_eq!(life(&g, B), 19);
        assert_eq!(life(&g, A), 20);
        if c.id == 3144 {
            resolve(&mut g);
            assert_eq!(life(&g, B), 13);
        }
    }
}
fn combat(g: &mut GameState, id: ObjectId, t: &CombatState) -> TriggerQueue {
    let ev = execute_combat_damage_step(g, t, false);
    let mut q = TriggerQueue::new();
    queue_combat_damage_triggers(g, &ev, &mut q);
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == id);
    q
}
fn attack(t: &mut CombatState, id: ObjectId) {
    t.attackers.push(AttackerInfo {
        creature: id,
        target: AttackTarget::Player(B),
    });
}
fn scars(c: &Case) {
    let mut g = game();
    let id = put(&mut g, &c.def, A);
    let lasher = c.name == "Stigma Lasher";
    let mut t = CombatState::default();
    attack(&mut t, id);
    if !lasher {
        let blockers = if c.id == 56853 { 2 } else { 1 };
        let ids = (0..blockers).map(|_| put(&mut g, &body(), B)).collect();
        t.blockers.insert(id, ids);
    }
    let mut q = combat(&mut g, id, &t);
    sba(&mut g);
    if lasher {
        g.move_object_by_effect(id, Zone::Exile).unwrap();
    } else {
        assert!(!g.battlefield.contains(&id));
    }
    stack(&mut g, &mut q, 1);
    resolve(&mut g);
    let damage = if lasher {
        2
    } else if c.id == 56853 {
        8
    } else {
        4
    };
    assert_eq!(life(&g, B), 20 - damage);
    ironsmith::turn::execute_cleanup_step(&mut g);
    g.next_turn();
    library(&mut g, B, 4);
    act(&mut g, B, vec![Effect::gain_life(4), Effect::draw(1)]);
    assert_eq!(life(&g, B), 20 - damage);
    assert_eq!(g.player(B).unwrap().hand.len(), 1);
    act(&mut g, B, vec![Effect::set_life_total(25)]);
    assert_eq!(life(&g, B), 20 - damage);
    act(&mut g, B, vec![Effect::set_life_total(8)]);
    assert_eq!(life(&g, B), 8);
    act(&mut g, A, vec![Effect::gain_life(1)]);
    assert_eq!(life(&g, A), 21);
    if c.id == 62719 {
        let mut h = g.clone();
        put(&mut h, &named("Nefarious Lich", "nefarious-lich"), B);
        act(&mut h, B, vec![Effect::gain_life(2)]);
        assert_eq!(h.player(B).unwrap().hand.len(), 1);
        let d = named("Words of Worship", "words-of-worship");
        let w = put(&mut g, &d, B);
        let mut e = ability(&d, w, true);
        e.controller = B;
        play(&mut g, e);
        act(&mut g, B, vec![Effect::draw(1)]);
        assert_eq!(g.player(B).unwrap().hand.len(), 1);
        assert_eq!(life(&g, B), 8);
        let forest = CardDefinitionBuilder::new(CardId::new(), "Forest")
            .card_types(vec![CardType::Land])
            .subtypes(vec![Subtype::Forest])
            .build();
        put(&mut g, &forest, A);
        put(&mut g, &body(), A);
        let inv =
            g.create_object_from_definition(&named("Invigorate", "invigorate"), A, Zone::Hand);
        g.turn.priority_player = Some(A);
        assert!(!ironsmith::compute_legal_actions(&g,A).unwrap().iter().any(|x|matches!(x,LegalAction::CastSpell{spell_id,casting_method:CastingMethod::Alternative(_),..}if *spell_id==inv)));
    }
}
fn lethal(c: &Case) {
    for dies in [false, true] {
        let mut g = game();
        let id = put(&mut g, &c.def, A);
        let d = CardDefinitionBuilder::new(CardId::new(), "Healer")
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .lifelink()
            .build();
        let healer = put(&mut g, &d, A);
        let mut t = CombatState::default();
        attack(&mut t, id);
        attack(&mut t, healer);
        if dies {
            let block = CardDefinitionBuilder::new(CardId::new(), "Guard")
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(4, 9))
                .flying()
                .build();
            let x = put(&mut g, &block, B);
            let y = put(&mut g, &block, B);
            t.blockers.insert(id, vec![x, y]);
        }
        let mut q = combat(&mut g, id, &t);
        assert_eq!(life(&g, A), 22);
        assert_eq!(q.entries.len(), 1);
        assert_eq!(g.counter_count(id, CounterType::PlusOnePlusOne), 0);
        sba(&mut g);
        assert_eq!(g.battlefield.contains(&id), !dies);
        if !dies {
            stack(&mut g, &mut q, 1);
            resolve(&mut g);
            assert_eq!(g.counter_count(id, CounterType::PlusOnePlusOne), 1);
        }
    }
}
fn watch(c: &Case) {
    for prior in [false, true] {
        let mut g = game();
        if prior {
            act(&mut g, A, vec![Effect::lose_life(1)]);
        }
        let id = put(&mut g, &c.def, A);
        let scrivener = c.id == 72086;
        let mut n = 0;
        for i in 0..3 {
            let effect = if i == 0 {
                Effect::pay_life(4)
            } else if i == 1 {
                Effect::lose_life(1)
            } else {
                Effect::gain_life(4)
            };
            act(&mut g, A, vec![effect]);
            let mut q = drain(&mut g, id);
            let expected = scrivener || (!prior && i == 0);
            stack(&mut g, &mut q, usize::from(expected));
            if expected {
                resolve(&mut g);
                n += 1;
            }
            assert_eq!(g.counter_count(id, CounterType::PlusOnePlusOne), n);
        }
    }
}
fn half(c: &Case) {
    if c.name == "Personal Incarnation" {
        for z in [Zone::Exile, Zone::Graveyard] {
            let mut g = game();
            let id = put(&mut g, &c.def, A);
            steal(&mut g, id);
            let start = if c.id == 48545 { -10 } else { 19 };
            if start < 0 {
                put(&mut g, &named("Platinum Angel", "platinum-angel"), A);
            }
            g.write_life_total(A, start);
            if z == Zone::Graveyard {
                play(
                    &mut g,
                    StackEntry::ability(id, B, vec![Effect::sacrifice_source()]),
                );
            } else {
                g.move_object_by_effect(id, z).unwrap();
            }
            let mut q = drain(&mut g, id);
            stack(&mut g, &mut q, usize::from(z == Zone::Graveyard));
            if z == Zone::Graveyard {
                resolve(&mut g);
            }
            assert_eq!(life(&g, B), 20);
            assert_eq!(
                life(&g, A),
                if z == Zone::Graveyard && start > 0 {
                    9
                } else {
                    start
                }
            );
        }
    } else {
        for extra in [0, 3] {
            let mut g = game();
            let id = put(&mut g, &c.def, A);
            let src = if c.id == 51329 {
                let x = creature(&mut g, "Equipped", 1, 1);
                assert!(g.attach_object_to_target(id, AttachmentTarget::Object(x)));
                x
            } else {
                id
            };
            g.write_life_total(B, 10);
            let mut t = CombatState::default();
            attack(&mut t, src);
            let mut q = combat(&mut g, id, &t);
            assert_eq!(life(&g, B), 9);
            stack(&mut g, &mut q, 1);
            if extra > 0 {
                act(&mut g, B, vec![Effect::gain_life(extra)]);
            }
            resolve(&mut g);
            assert_eq!(life(&g, B), (9 + extra) / 2);
        }
    }
}
fn cloud(c: &Case) {
    let mut g = game();
    let id = put(&mut g, &c.def, A);
    let first = put(&mut g, &body(), A);
    let next = put(&mut g, &body(), A);
    assert!(g.attach_object_to_target(id, AttachmentTarget::Object(first)));
    g.write_life_total(A, 0);
    sba(&mut g);
    assert!(!lost(&g, A));
    let e = c
        .def
        .abilities
        .iter()
        .find_map(|a| {
            let AbilityKind::Activated(x) = &a.kind else {
                return None;
            };
            let r = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                &g,
                &x.effects,
                A,
                Some(id),
                None,
            );
            r.iter()
                .any(|r| r.legal_targets.contains(&Target::Object(next)))
                .then(|| {
                    StackEntry::ability(id, A, x.effects.clone())
                        .with_targets(vec![Target::Object(next)])
                })
        })
        .expect("reconfigure to a different creature");
    play(&mut g, e);
    sba(&mut g);
    assert!(!lost(&g, A));
    assert_eq!(
        g.object(id).unwrap().attached_to,
        Some(AttachmentTarget::Object(next))
    );
    let mut h = g.clone();
    assert!(h.detach_object_from_current_target(id));
    sba(&mut h);
    assert!(lost(&h, A));
    steal(&mut g, next);
    sba(&mut g);
    assert!(lost(&g, A));
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "lich" | "nefarious" => lich(c),
        "mastery" => mastery(c),
        "reversal" => reversal(c),
        "destiny" => destiny(c),
        "firesong" => firesong(c),
        "floor" => floor(c),
        "counts" | "equal" | "beacon" | "children" | "remedy" => totals(c),
        "triska" => triska(c),
        "reanimate" => reanimate(c),
        "worldfire" => worldfire(c),
        "angels" => angels(c),
        "lurking" => lurking(c),
        "despair" | "tyrant" => blood(c),
        "scars" => scars(c),
        "lethal" => lethal(c),
        "watch" => watch(c),
        "half" => half(c),
        "cloud" => cloud(c),
        _ => unreachable!(),
    }
}
