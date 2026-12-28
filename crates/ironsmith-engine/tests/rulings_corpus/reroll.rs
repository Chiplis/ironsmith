//! Inspect the random instruction in the subject's resolution program.
//! Isolate it so other costs and later effects do not alter the observed event stream.
use super::*;
use ironsmith::{
    Ability, AbilityKind, DecisionMaker, Effect, EffectContext, EffectExecutor, ManaCost,
    PlayerFilter, StackEntry, StaticAbility, Target, check_triggers,
    decisions::context::{BooleanContext, SelectOptionsContext, ViewCardsContext},
    effects::{FlipCoinEffect, RollDiceChooseResultEffect, RollDieEffect, execute_effect},
    events::other::{CoinFlippedEvent, DieRolledEvent},
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes,
        resolve_stack_entry_with,
    },
    triggers::Trigger,
};
use ironsmith_core::CoinFace::{Heads, Tails};

#[derive(Default)]
struct Pick {
    decrease: bool,
    seen: Vec<ObjectId>,
    mine: bool,
    keep: usize,
}
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        // Payment options are identified by their explicit index. Zero
        // cancels even when the quoted mana cost is empty.
        if let Some(confirm) = c
            .options
            .iter()
            .find(|o| o.description == "Confirm payment" && o.legal)
        {
            return vec![confirm.index];
        }
        if c.options
            .first()
            .is_some_and(|o| o.description.starts_with("Keep "))
        {
            self.keep += 1;
        }
        if g.battlefield
            .iter()
            .any(|&id| g.object(id).unwrap().has_name("Land Mine"))
        {
            self.mine = true;
        }
        vec![usize::from(
            self.decrease && c.options.iter().any(|o| o.description == "Decrease"),
        )]
    }
    fn view_cards(
        &mut self,
        _: &GameState,
        viewer: PlayerId,
        cards: &[ObjectId],
        v: &ViewCardsContext,
    ) {
        assert!(!v.public);
        assert_eq!(viewer, A);
        self.seen.extend_from_slice(cards);
    }
}
fn programs(c: &Case) -> impl Iterator<Item = &ironsmith::resolution::ResolutionProgram> {
    c.def
        .spell_effect
        .iter()
        .chain(c.def.abilities.iter().filter_map(|a| match &a.kind {
            AbilityKind::Triggered(t) => Some(&t.effects),
            AbilityKind::Activated(t) => Some(&t.effects),
            _ => None,
        }))
}
fn instruction(c: &Case, coin: bool) -> Effect {
    fn walk(e: &Effect, coin: bool, found: &mut Option<Effect>) {
        if found.is_some() {
            return;
        }
        if if coin {
            e.downcast_ref::<FlipCoinEffect>().is_some()
        } else {
            e.downcast_ref::<RollDieEffect>().is_some()
                || e.downcast_ref::<RollDiceChooseResultEffect>().is_some()
        } {
            *found = Some(e.clone());
        } else {
            e.visit_child_effects(&mut |child| walk(child, coin, found));
        }
    }
    let mut found = None;
    for p in programs(c) {
        for e in p.flattened_default_effects() {
            walk(e, coin, &mut found);
        }
    }
    found.expect("compiled random instruction")
}

fn hide(c: &Case) {
    let n = match c.scenario.as_str() {
        "hide3" => 3,
        "hide5" => 5,
        _ => 4,
    };
    let mut permutations = std::collections::HashSet::new();
    for seed in [7, 26, 53, 84, 111, 235, 477, 912] {
        let mut g = game();
        g.set_random_seed(seed);
        let mut library = vec![];
        for i in 0..n + 2 {
            let d = CardDefinitionBuilder::new(CardId::new(), format!("Card {i}"))
                .card_types(vec![CardType::Land])
                .build();
            library.push(g.create_object_from_definition(&d, A, Zone::Library));
        }
        let hand = g.create_object_from_definition(&c.def, A, Zone::Hand);
        // Run the full entry path to apply "enters tapped" replacement effects.
        let stable = g.object(hand).unwrap().stable_id;
        let source = g.new_object_id();
        let enter = ironsmith::effects::MoveToZoneEffect::new(
            ironsmith::ChooseSpec::SpecificObject(hand),
            Zone::Battlefield,
            false,
        );
        g.push_to_stack(StackEntry::ability(source, A, vec![Effect::new(enter)]));
        resolve_stack_entry_with(&mut g, &mut Pick::default())
            .unwrap()
            .expect_complete();
        let source = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(g.is_tapped(source), c.scenario == "hide4t");
        let program = programs(c).next().unwrap().clone();
        let o = g.object(source).unwrap();
        g.push_to_stack(
            StackEntry::ability(source, A, program)
                .with_source_info(o.stable_id, o.name.to_string()),
        );
        let mut dm = Pick::default();
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        assert_eq!(
            dm.seen,
            library[2..].iter().rev().copied().collect::<Vec<_>>()
        );
        assert_eq!(g.exile.len(), 1);
        let exiled = *g.exile.iter().next().unwrap();
        assert_eq!(g.object(exiled).unwrap().zone, Zone::Exile);
        assert!(g.is_face_down(exiled));
        assert!(g.can_player_look_at_face_down_exiled_card(exiled, A));
        assert!(!g.can_player_look_at_face_down_exiled_card(exiled, B));
        let remaining = g.player(A).unwrap().library.to_vec();
        assert_eq!(&remaining[n - 1..], &library[..2]);
        let bottom = &remaining[..n - 1];
        assert!(bottom.iter().all(|id| library[2..].contains(id)));
        permutations.insert(
            bottom
                .iter()
                .map(|id| library.iter().position(|x| x == id).unwrap())
                .collect::<Vec<_>>(),
        );
        g.set_current_controller(source, B).unwrap();
        assert_eq!(g.current_controller(source), Some(B));
        for p in [A, B] {
            assert!(g.can_player_look_at_face_down_exiled_card(exiled, p));
        }
        g.set_current_controller(source, A).unwrap();
        assert!(g.can_player_look_at_face_down_exiled_card(exiled, B));
    }
    assert!(
        permutations.len() > 1,
        "hideaway remainder must be randomized"
    );
}
fn dice(c: &Case, key: &str) {
    let sides = key
        .strip_prefix("fair")
        .map(|s| s.parse::<u32>().unwrap())
        .unwrap_or(6);
    let e = if c.scenario.starts_with("shared:") {
        Effect::roll_die(sides, PlayerFilter::You)
    } else {
        instruction(c, false)
    };
    let count = e
        .downcast_ref::<RollDiceChooseResultEffect>()
        .map_or(1, |d| if d.count_value.is_some() { 1 } else { d.count });
    if key.starts_with("fair") {
        let mut g = game();
        g.set_random_seed(4123521);
        let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
        // A deterministic check for gross bias in the face shuffle, not proof of fairness.
        let mut hist = vec![0u32; sides as usize];
        let mut faces = (1..=sides).collect::<Vec<_>>();
        for _ in 0..sides * 200 {
            g.shuffle_slice(&mut faces);
            hist[faces[0] as usize - 1] += 1;
        }
        assert!(hist.iter().all(|v| (125..=275).contains(v)), "{hist:?}");
        // Compare the actual card's first physical roll with its seeded shuffle.
        // Ignore-lowest effects must retain the maximum instead.
        for seed in 1..=24 {
            g.set_random_seed(seed);
            let mut expected = vec![];
            for _ in 0..count {
                let mut faces = (1..=sides).collect::<Vec<_>>();
                g.shuffle_slice(&mut faces);
                expected.push(faces[0]);
            }
            if e.downcast_ref::<RollDiceChooseResultEffect>()
                .is_some_and(|d| d.ignore_lower)
            {
                expected = vec![*expected.iter().max().unwrap()];
            }
            g.set_random_seed(seed);
            let out = execute_effect(
                &mut g,
                &e,
                &mut EffectContext::new(src, A, &mut Pick::default()).with_x(1),
            )
            .unwrap();
            let actual = out
                .events
                .iter()
                .filter_map(|t| t.downcast::<DieRolledEvent>())
                .map(|d| {
                    assert_eq!(d.sides, sides);
                    d.natural_result
                })
                .collect::<Vec<_>>();
            assert_eq!(actual, expected);
        }
        return;
    }
    for first in [1, 6] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let goal = match key {
            "reroll" => 7 - first,
            "extreme" => {
                if first == 1 {
                    0
                } else {
                    7
                }
            }
            _ => first,
        };
        let mut witness = CardDefinitionBuilder::new(CardId::new(), "Observer")
            .card_types(vec![CardType::Enchantment])
            .with_ability(Ability::triggered(
                Trigger::player_rolls_result(PlayerFilter::You, goal),
                vec![Effect::gain_life(1)],
            ));
        if key == "reroll" {
            witness = witness.with_ability(Ability::static_ability(
                StaticAbility::die_roll_reroll(PlayerFilter::You, ManaCost::new(), true, "Reroll"),
            ));
        }
        if key == "extreme" {
            witness = witness.with_ability(Ability::static_ability(
                StaticAbility::die_roll_result_adjustment(PlayerFilter::You, 1, 1, true, "Adjust"),
            ));
        }
        let w = g.create_object_from_definition(&witness.build(), A, Zone::Battlefield);
        g.force_next_die_roll(first);
        for _ in 1..count {
            g.force_next_die_roll(3);
        }
        if key == "reroll" {
            g.force_next_die_roll(goal);
        }
        let mut dm = Pick {
            decrease: first == 1,
            ..Default::default()
        };
        let out = execute_effect(
            &mut g,
            &e,
            &mut EffectContext::new(src, A, &mut dm).with_x(1),
        )
        .unwrap();
        let mut results = vec![];
        let mut triggers = 0;
        for t in &out.events {
            if let Some(d) = t.downcast::<DieRolledEvent>() {
                results.push((d.natural_result, d.result));
                triggers += check_triggers(&g, t)
                    .iter()
                    .filter(|x| x.source == w)
                    .count();
            }
        }
        assert_eq!(results.len(), count as usize);
        assert_eq!(
            results[0],
            (if key == "reroll" { goal } else { first }, goal)
        );
        assert!(results.iter().skip(1).all(|r| *r == (3, 3)));
        assert_eq!(triggers, 1);
        assert_eq!(g.turn_store.turn_history.completed_die_roll_count(A), count);
        assert_eq!(
            g.player(A).unwrap().life,
            if key == "extreme" { 19 } else { 20 }
        );
    }
}
fn coins(c: &Case) {
    for face in [Heads, Tails] {
        let mut g = game();
        let src = g.create_object_from_definition(
            &c.def,
            A,
            if c.def.spell_effect.is_some() {
                Zone::Stack
            } else {
                Zone::Battlefield
            },
        );
        let mut dm = Pick::default();
        let thumb = c.scenario == "thumb";
        let called = c.scenario == "called";
        let count = if thumb {
            3
        } else if c.name == "Ral Zarek" {
            5
        } else {
            1
        };
        for _ in 0..count {
            g.force_next_coin_flip(face);
            if thumb {
                g.force_next_coin_flip(if face == Heads { Tails } else { Heads });
            }
        }
        let mut ctx = EffectContext::new(src, A, &mut dm);
        ctx.iteration.iterated_player = Some(A);
        let out = if thumb {
            let mut flip = FlipCoinEffect::face_only(PlayerFilter::You);
            flip.count = 3;
            flip.execute(&mut g, &mut ctx).unwrap()
        } else {
            execute_effect(&mut g, &instruction(c, true), &mut ctx).unwrap()
        };
        let mut observed = 0;
        for t in &out.events {
            if let Some(d) = t.downcast::<CoinFlippedEvent>() {
                observed += 1;
                assert_eq!(d.face, face);
                assert_eq!(d.call, called.then_some(Heads));
                assert_eq!(d.winner, (called && face == Heads).then_some(A));
                assert_eq!(d.loser, (called && face == Tails).then_some(A));
                if called {
                    assert_eq!(
                        check_triggers(&g, t)
                            .iter()
                            .filter(|x| x.source == src)
                            .count(),
                        usize::from(face == Heads)
                    );
                }
            }
        }
        assert_eq!(observed, count);
        if thumb {
            assert_eq!(g.turn_store.turn_history.completed_coin_flip_count(A), 3);
            assert_eq!(dm.keep, 3);
        }
    }
}
fn timing(c: &Case) {
    for invalid in [false, true] {
        let mut g = game();
        let spell = c.def.spell_effect.is_some();
        let s = g.create_object_from_definition(
            &c.def,
            A,
            if spell {
                Zone::Stack
            } else {
                Zone::Battlefield
            },
        );
        let target = if spell {
            creature(&mut g, "Target", 2, 6)
        } else {
            s
        };
        let p = programs(c).next().unwrap();
        let mut e = if spell {
            StackEntry::new(s, A)
        } else {
            StackEntry::ability(s, A, p.clone())
        };
        let req = extract_target_requirements_from_program_with_modes(&g, p, A, Some(s), None);
        assert!(req[0].legal_targets.contains(&Target::Object(target)));
        e.targets = vec![Target::Object(target)];
        e.target_assignments = build_target_assignments(&req, &e.targets, 0).unwrap();
        g.push_to_stack(e);
        if invalid {
            g.move_object_by_effect(target, Zone::Exile).unwrap();
        }
        g.force_next_coin_flip(Tails);
        assert_eq!(g.turn_store.turn_history.completed_coin_flip_count(A), 0);
        resolve_stack_entry_with(&mut g, &mut Pick::default())
            .unwrap()
            .expect_complete();
        assert_eq!(
            g.turn_store.turn_history.completed_coin_flip_count(A),
            u32::from(!invalid)
        );
    }
}
fn mine(c: &Case) {
    for face in [Heads, Tails] {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        g.push_to_stack(StackEntry::ability(
            id,
            A,
            programs(c).next().unwrap().clone(),
        ));
        let mut dm = Pick::default();
        g.force_next_coin_flip(face);
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        assert!(dm.mine);
        assert_eq!(g.battlefield.len(), 2);
        assert_eq!(g.turn_store.turn_history.completed_coin_flip_count(A), 1);
        assert_eq!(g.damage_on(id), if face == Heads { 0 } else { 2 });
    }
}

pub(super) fn run(c: &Case) {
    let key = c.scenario.strip_prefix("shared:").unwrap_or(&c.scenario);
    match key {
        "mine" => mine(c),
        "timing" => timing(c),
        "thumb" | "faces" | "called" => coins(c),
        s if s.starts_with("hide") => hide(c),
        "plain" | "extreme" | "reroll" => dice(c, key),
        s if s.starts_with("fair") => dice(c, key),
        _ => unreachable!(),
    }
}
