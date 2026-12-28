//! Count printed symbols separately from colors and mana paid.
use super::*;
use ironsmith::{
    Ability, AbilityKind,
    CardType::*,
    Color, ColorSet, DecisionMaker, Effect, LegalAction, ManaCost, ManaSymbol,
    ManaSymbol::*,
    ObjectFilter, ObjectKind, StackEntry, StaticAbility, Target, TotalCost, TriggerQueue,
    UnifiedObjectSnapshot, Until, Value,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    game_loop::{put_triggers_on_stack_with_dm, resolve_stack_entry_with},
    object::AttachmentTarget,
    static_abilities::CostReduction,
};

fn modify(g: &mut GameState, id: ObjectId, m: Modification) {
    let origin = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(origin, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}

// A hybrid spell may be offered before the caster chooses each half. The
// decisive test is whether the chosen combination actually reaches the stack.
struct Announce(std::collections::VecDeque<usize>);
impl DecisionMaker for Announce {
    fn decide_options(
        &mut self,
        g: &GameState,
        ctx: &ironsmith::decisions::context::SelectOptionsContext,
    ) -> Vec<usize> {
        if ctx.description.starts_with("Choose how to pay pip ") {
            return vec![ctx.options[self.0.pop_front().unwrap()].index];
        }
        First.decide_options(g, ctx)
    }
    fn decide_targets(
        &mut self,
        g: &GameState,
        ctx: &ironsmith::decisions::context::TargetsContext,
    ) -> Vec<Target> {
        First.decide_targets(g, ctx)
    }
}
fn hybrid(c: &Case) {
    let colors: Vec<_> = c
        .def
        .card
        .mana_cost
        .as_ref()
        .unwrap()
        .pips()
        .iter()
        .map(|p| *p.iter().find(|s| s.unit_color().is_some()).unwrap())
        .collect();
    let expected: ColorSet = colors.iter().filter_map(|s| s.unit_color()).collect();
    for n in 0..=colors.len() {
        let mut payment = colors[..n].to_vec();
        payment.extend(vec![
            Colorless;
            (2 * (colors.len() - n))
                .saturating_sub(usize::from(c.scenario == "reduce"))
        ]);
        if c.scenario == "receipt" {
            let mut g = game();
            let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
            for pip in payment {
                g.object_mut(id).unwrap().mana_spent_to_cast.add(pip, 1);
            }
            assert_eq!(g.current_colors(id), Some(expected));
            assert_eq!(
                UnifiedObjectSnapshot::from_object(g.object(id).unwrap(), &g).mana_value(),
                2 * colors.len() as u32
            );
        } else {
            for short in [false, true] {
                let mut g = game();
                g.turn.priority_player = Some(A);
                creature(&mut g, "Target", 2, 2);
                if c.scenario == "reduce" {
                    let d = CardDefinitionBuilder::new(CardId::new(), "Reduce")
                        .card_types(vec![Enchantment])
                        .with_ability(Ability::static_ability(StaticAbility::new(
                            CostReduction::new(ObjectFilter::default(), Value::Fixed(1)),
                        )))
                        .build();
                    g.create_object_from_definition(&d, B, Zone::Battlefield);
                }
                let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
                for &pip in &payment[..payment.len() - usize::from(short)] {
                    g.player_mut(A).unwrap().mana_pool.add(pip, 1);
                }
                let choices = c
                    .def
                    .card
                    .mana_cost
                    .as_ref()
                    .unwrap()
                    .pips()
                    .iter()
                    .enumerate()
                    .map(|(i, pip)| {
                        pip.iter()
                            .position(|s| *s == if i < n { colors[i] } else { Generic(2) })
                            .unwrap()
                    })
                    .collect();
                let mut dm = Announce(choices);
                let stable = g.object(id).unwrap().stable_id;
                let before = g.player(A).unwrap().mana_pool.clone();
                let action = ironsmith::compute_legal_actions(&g, A)
                    .unwrap()
                    .into_iter()
                    .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id));
                if let Some(action) = action {
                    let result = super::myriad::act(&mut g, A, action, &mut dm);
                    if !short {
                        result.unwrap();
                    }
                }
                let current = g.find_object_by_stable_id(stable).unwrap();
                assert_eq!(
                    g.object(current).unwrap().zone,
                    if short { Zone::Hand } else { Zone::Stack },
                    "colored choices {n}, short {short}"
                );
                if short {
                    assert_eq!(g.player(A).unwrap().mana_pool, before);
                } else {
                    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
                }
            }
        }
    }
}

struct Reveal;
impl DecisionMaker for Reveal {
    fn decide_objects(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|o| o.legal)
            .take(c.max.unwrap_or(c.candidates.len()))
            .map(|o| o.id)
            .collect()
    }
}
fn stage(g: &mut GameState, c: &Case, target: Option<Target>) -> ObjectId {
    let spell = c.def.card.is_instant() || c.def.card.is_sorcery();
    let id = g.create_object_from_definition(
        &c.def,
        A,
        if spell {
            Zone::Stack
        } else {
            Zone::Battlefield
        },
    );
    // Chroma uses the entering permanent as the damage or power source.
    if matches!(c.name.as_str(), "Outrage Shaman" | "Heartlash Cinder") {
        let key = g.object(id).unwrap().stable_id;
        let hand = g.move_object_by_effect(id, Zone::Hand).unwrap();
        g.move_object_by_effect(hand, Zone::Battlefield).unwrap();
        let src = g.find_object_by_stable_id(key).unwrap();
        let mut q = TriggerQueue::new();
        ironsmith::game_loop::try_drain_pending_trigger_events(g, &mut q).unwrap();
        q.entries.retain(|e| e.source == src);
        assert_eq!(q.entries.len(), 1);
        struct Aim(Option<Target>);
        impl DecisionMaker for Aim {
            fn decide_targets(
                &mut self,
                _: &GameState,
                ctx: &ironsmith::decisions::context::TargetsContext,
            ) -> Vec<Target> {
                let t = self.0.unwrap();
                assert!(ctx.requirements[0].legal_targets.contains(&t));
                vec![t]
            }
        }
        put_triggers_on_stack_with_dm(g, &mut q, &mut Aim(target)).unwrap();
        return src;
    }
    let entry = if spell {
        StackEntry::new(id, A)
    } else {
        let effects = c
            .def
            .abilities
            .iter()
            .find_map(|a| match &a.kind {
                AbilityKind::Triggered(t) => Some(t.effects.clone()),
                _ => None,
            })
            .unwrap();
        StackEntry::ability(id, A, effects)
    };
    g.push_to_stack(entry.with_targets(target.into_iter().collect()));
    id
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn donor(pip: ManaSymbol, yes: bool) -> CardDefinition {
    let x = if yes {
        pip
    } else if pip == White {
        Black
    } else {
        White
    };
    let y = if x == Blue || pip == Blue { Red } else { Blue };
    CardDefinitionBuilder::new(CardId::new(), "Hybrid witness")
        .card_types(vec![Creature])
        .power_toughness(PowerToughness::fixed(2, 3))
        .mana_cost(ManaCost::from_pips(vec![
            vec![Generic(3)],
            vec![x, y],
            vec![x, y],
        ]))
        .with_activated(
            TotalCost::mana(ManaCost::from_symbols(vec![pip; 3])),
            vec![Effect::gain_life(1)],
        )
        .build()
}
fn chroma(c: &Case) {
    let name = c.name.as_str();
    let (pip, zone) = match name {
        "Phosphorescent Feast" => (Green, Zone::Hand),
        "Sanity Grinding" => (Blue, Zone::Library),
        "Umbra Stalker" => (Black, Zone::Graveyard),
        "Primalcrux" => (Green, Zone::Battlefield),
        "Springjack Shepherd" | "Light from Within" => (White, Zone::Battlefield),
        _ => (Red, Zone::Battlefield),
    };
    for yes in [false, true] {
        let mut g = game();
        let n = if yes { 2 } else { 0 };
        let d = donor(pip, yes);
        let witness = g.create_object_from_definition(&d, A, zone);
        let other = g.create_object_from_definition(&donor(pip, true), B, zone);
        match name {
            "Primalcrux" | "Umbra Stalker" => {
                for z in [
                    Zone::Hand,
                    Zone::Library,
                    Zone::Exile,
                    Zone::Stack,
                    Zone::Battlefield,
                    Zone::Graveyard,
                ] {
                    let id = g.create_object_from_definition(&c.def, A, z);
                    let total = n + if z != zone {
                        0
                    } else if pip == Black {
                        3
                    } else {
                        6
                    };
                    assert_eq!(g.current_power(id), Some(total), "{z:?}");
                    assert_eq!(g.current_toughness(id), Some(total), "{z:?}");
                    if z == zone {
                        g.move_object_by_effect(id, Zone::Exile).unwrap();
                    }
                }
            }
            "Light from Within" => {
                let plain = creature(&mut g, "No pips", 2, 3);
                g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                for (id, k) in [(plain, 0), (witness, n), (other, 0)] {
                    assert_eq!(g.current_power(id), Some(2 + k));
                    assert_eq!(g.current_toughness(id), Some(3 + k));
                }
            }
            "Phosphorescent Feast" => {
                stage(&mut g, c, None);
                resolve_stack_entry_with(&mut g, &mut Reveal)
                    .unwrap()
                    .expect_complete();
                assert_eq!(g.player(A).unwrap().life, 20 + 2 * n);
                assert!(g.player(A).unwrap().hand.contains(&witness));
            }
            "Sanity Grinding" => {
                for _ in 0..4 {
                    g.create_object_from_definition(&d, B, Zone::Library);
                }
                stage(&mut g, c, Some(Target::Player(B)));
                resolve(&mut g);
                assert_eq!(g.player(B).unwrap().graveyard.len(), n as usize);
                assert_eq!(g.player(A).unwrap().library, vec![witness]);
            }
            "Heartlash Cinder" => {
                let id = stage(&mut g, c, None);
                resolve(&mut g);
                assert_eq!(g.current_power(id), Some(2 + n));
                assert_eq!(g.current_toughness(id), Some(1));
            }
            "Outrage Shaman" => {
                let t = creature(&mut g, "Recipient", 1, 9);
                stage(&mut g, c, Some(Target::Object(t)));
                resolve(&mut g);
                assert_eq!(g.damage_on(t), 2 + n as u32);
            }
            "Springjack Shepherd" => {
                stage(&mut g, c, None);
                resolve(&mut g);
                assert_eq!(
                    g.battlefield
                        .iter()
                        .filter(|&&id| g.object(id).unwrap().kind == ObjectKind::Token)
                        .count(),
                    1 + n as usize
                );
            }
            _ => unreachable!(),
        }
    }
}
fn devotion(c: &Case) {
    let (pip, own, dp, dt) = match c.name.as_str() {
        "Nylea's Huntmaster" => (Green, 1, 1, 0),
        "Threnody Singer" => (Blue, 1, -1, 0),
        "Blight-Breath Catoblepas" => (Black, 2, -1, -1),
        "Master of Waves" => (Blue, 1, 0, 0),
        _ => (Green, 0, 1, 1),
    };
    for yes in [false, true] {
        let mut g = game();
        let t = if dp < 0 {
            let enemy = CardDefinitionBuilder::new(CardId::new(), "Before")
                .card_types(vec![Creature])
                .power_toughness(PowerToughness::fixed(7, 8))
                .build();
            g.create_object_from_definition(&enemy, B, Zone::Battlefield)
        } else {
            creature(&mut g, "Before", 7, 8)
        };
        let src = stage(
            &mut g,
            c,
            (!matches!(c.name.as_str(), "Master of Waves" | "Klothys's Design"))
                .then_some(Target::Object(t)),
        );
        let d = g.create_object_from_definition(&donor(pip, yes), A, Zone::Battlefield);
        let n = own + if yes { 2 } else { 0 };
        resolve(&mut g);
        g.move_object_by_effect(d, Zone::Exile).unwrap();
        if c.scenario == "waves" {
            let tokens: Vec<_> = g
                .battlefield
                .iter()
                .copied()
                .filter(|&id| g.object(id).unwrap().kind == ObjectKind::Token)
                .collect();
            assert_eq!(tokens.len(), n as usize);
            for &id in &tokens {
                assert_eq!(
                    (g.current_power(id), g.current_toughness(id)),
                    (Some(2), Some(1))
                );
            }
            g.move_object_by_effect(src, Zone::Graveyard).unwrap();
            ironsmith::apply_state_based_actions(&mut g).unwrap();
            assert!(tokens.iter().all(|&id| g.object(id).is_none()));
        } else {
            let late = creature(&mut g, "After", 7, 8);
            for (id, k) in [(t, n), (late, 0)] {
                assert_eq!(g.current_power(id), Some(7 + dp * k));
                assert_eq!(g.current_toughness(id), Some(8 + dt * k));
            }
        }
    }
}
struct Aim;
impl DecisionMaker for Aim {
    fn decide_targets(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::TargetsContext,
    ) -> Vec<Target> {
        assert!(c.requirements[0].legal_targets.contains(&Target::Player(B)));
        vec![Target::Player(B)]
    }
}
fn multicolor(c: &Case) {
    for hybrid in [false, true] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let who = if c.name == "Soldier of the Pantheon" {
            B
        } else {
            A
        };
        let pip = if hybrid {
            vec![Green, Blue]
        } else {
            vec![Green]
        };
        let d = CardDefinitionBuilder::new(CardId::new(), "Cast witness")
            .card_types(vec![Instant])
            .mana_cost(ManaCost::from_pips(vec![pip; 2]))
            .with_spell_effect(vec![Effect::gain_life(3)])
            .build();
        let id = g.create_object_from_definition(&d, who, Zone::Stack);
        g.object_mut(id).unwrap().mana_spent_to_cast.add(Green, 2);
        g.push_to_stack(StackEntry::new(id, who));
        if c.name == "Lobber Crew" {
            g.tap(src);
        }
        let ev = ironsmith::triggers::TriggerEvent::new(
            ironsmith::events::SpellCastEvent::from_completed_cast(id, who, Zone::Hand, &g),
            Default::default(),
        );
        let mut q = TriggerQueue::new();
        q.entries.extend(
            ironsmith::check_triggers(&g, &ev)
                .into_iter()
                .filter(|t| t.source == src),
        );
        assert_eq!(q.entries.len(), usize::from(hybrid));
        if hybrid {
            put_triggers_on_stack_with_dm(&mut g, &mut q, &mut Aim).unwrap();
            resolve(&mut g);
        }
        assert_eq!(g.object(id).unwrap().zone, Zone::Stack);
        match c.name.as_str() {
            "Lobber Crew" => assert_eq!(g.is_tapped(src), !hybrid),
            "Soldier of the Pantheon" => {
                assert_eq!(g.player(A).unwrap().life, 20 + i32::from(hybrid))
            }
            "Quirion Dryad" => assert_eq!(g.current_power(src), Some(1 + i32::from(hybrid))),
            "Pyroconvergence" => assert_eq!(g.player(B).unwrap().life, 20 - 2 * i32::from(hybrid)),
            _ => unreachable!(),
        }
    }
}
fn color_count(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let elder = c.scenario == "elder";
    let target = if elder {
        src
    } else {
        let id = creature(&mut g, "Bearer", 2, 3);
        assert!(g.attach_object_to_target(src, AttachmentTarget::Object(id)));
        id
    };
    let all = Color::ALL.into_iter().collect::<ColorSet>();
    let rainbow = CardDefinitionBuilder::new(CardId::new(), "Rainbow")
        .card_types(vec![Artifact])
        .color_indicator(all)
        .build();
    g.create_object_from_definition(&rainbow, B, Zone::Battlefield);
    let check = |g: &GameState, n: i32| {
        assert_eq!(g.current_power(target), Some(if elder { n } else { 2 + n }));
        assert_eq!(
            g.current_toughness(target),
            Some(if elder {
                n
            } else if c.scenario == "saber" {
                3
            } else {
                3 + n
            })
        );
    };
    let base = if elder { 2 } else { 0 };
    check(&g, base);
    let extra = g.create_object_from_definition(&rainbow, A, Zone::Battlefield);
    if c.scenario == "saber" {
        check(&g, 0);
        modify(&mut g, target, Modification::SetColors(all));
    }
    check(&g, 5);
    g.move_object_by_effect(extra, Zone::Exile).unwrap();
    if c.scenario == "saber" {
        modify(&mut g, target, Modification::SetColors(ColorSet::COLORLESS));
    }
    check(&g, base);
}

pub(super) fn run(c: &Case) {
    match c.scenario.split(':').next().unwrap() {
        "sunburst" => sunburst(c),
        "god" => super::gods::run(c),
        "vivid" => super::permanent::run(c),
        "chroma" => chroma(c),
        "receipt" | "price" | "reduce" => hybrid(c),
        "devotion" | "waves" => devotion(c),
        "multicolor" => multicolor(c),
        "saber" | "flail" | "elder" => color_count(c),
        "outside" | "courier" => {
            for z in [
                Zone::Hand,
                Zone::Library,
                Zone::Graveyard,
                Zone::Stack,
                Zone::Exile,
                Zone::Battlefield,
            ] {
                let mut g = game();
                let id = g.create_object_from_definition(&c.def, A, z);
                if c.scenario == "outside" {
                    assert_eq!(g.current_is_creature(id), z != Zone::Battlefield, "{z:?}");
                } else {
                    assert!(g.current_has_card_type(id, Artifact));
                    assert_eq!(g.current_colors(id), Some(Color::ALL.into_iter().collect()));
                }
            }
        }
        "altar" => {
            let mut g = game();
            let pair = ColorSet::RED.with(Color::Green);
            assert_eq!(g.devotion_to_colors(A, pair), 0);
            let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            for lose in [false, true] {
                if lose {
                    modify(&mut g, id, Modification::RemoveAllAbilities);
                }
                assert_eq!(g.devotion_to_colors(A, pair), 1);
                assert_eq!(g.devotion_to_color(A, Color::Red), 1);
                assert_eq!(g.devotion_to_colors(B, pair), 0);
            }
        }
        _ => unreachable!(),
    }
}

// Stage the artifact after the payment step, then dispatch the completed cast.
fn sunburst(c: &Case) {
    for copies in [0usize, 1, 2] {
        for n in [0usize, 2, 5] {
            let mut g = game();
            for _ in 0..copies {
                let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
                if c.name == "Solar Array" {
                    ironsmith::special_actions::perform_activate_mana_ability(
                        &mut g, A, src, 0, &mut First,
                    )
                    .unwrap();
                    assert!(g.is_tapped(src));
                }
            }
            let artifact = CardDefinitionBuilder::new(CardId::new(), "Receiver")
                .card_types(vec![Artifact, Creature])
                .power_toughness(PowerToughness::fixed(1, 1))
                .mana_cost(ManaCost::from_generic(6));
            let artifact = if copies == 0 {
                artifact.sunburst()
            } else {
                artifact
            }
            .build();
            // Use real payments and spell-cast triggers for both the printed
            // sunburst control and the temporary grant(s). Array mana is
            // allowed to go unused, to isolate the chosen payment colors.
            let id = g.create_object_from_definition(&artifact, A, Zone::Hand);
            let key = g.object(id).unwrap().stable_id;
            g.empty_mana_pools().unwrap();
            let pool = &mut g.player_mut(A).unwrap().mana_pool;
            for pip in [White, Blue, Black, Red, Green].into_iter().take(n) {
                pool.add(pip, 1);
            }
            pool.add(if n > 0 { White } else { Colorless }, 6 - n as u32);
            let action = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
                .unwrap();
            super::myriad::act(&mut g, A, action, &mut First).unwrap();
            assert_eq!(g.stack.len(), copies + 1);
            let cast = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(g.object(cast).unwrap().mana_spent_to_cast.total(), 6);
            for _ in 0..=copies {
                resolve(&mut g);
            }
            let entered = g.find_object_by_stable_id(key).unwrap();
            assert!(g.battlefield.contains(&entered));
            assert_eq!(
                g.counter_count(entered, CounterType::PlusOnePlusOne) as usize,
                copies.max(1) * n,
                "{} copies {copies}, colors {n}",
                c.name
            );
        }
    }
}
