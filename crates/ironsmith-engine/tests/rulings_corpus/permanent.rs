//! Keep object location, card type and subtype independent. Restrict the
//! cast, target and search probes to the printed subject's own program.
use super::*;
use ironsmith::{
    AbilityKind,
    CardType::*,
    ChooseSpec, Color, ColorSet, Effect, EffectContext, LegalAction, ManaCost, ManaSymbol,
    ObjectKind, ResolutionProgram, StackEntry, Subtype, Target, TriggerEvent, TriggerQueue,
    ability::ActivatedAbilityRuntimeExt,
    decision::SelectFirstDecisionMaker as First,
    effect::EmblemDescription,
    events::SpellCastEvent,
    execute_effect,
    game_loop::{
        extract_target_requirements_from_program_with_modes, put_triggers_on_stack_with_dm,
        resolve_stack_entry_with,
    },
    object::AttachmentTarget,
    special_actions::perform_activate_mana_ability,
};
fn def(types: &[CardType], sub: Option<Subtype>) -> CardDefinition {
    let mut b = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(types.to_vec())
        .subtypes(sub.into_iter().collect());
    if types.contains(&Creature) {
        b = b.power_toughness(PowerToughness::fixed(4, 5));
    }
    if types.contains(&Planeswalker) {
        b = b.loyalty(4);
    }
    if types.contains(&Battle) {
        b = b.defense(4);
    }
    b.build()
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn spell(c: &Case) -> bool {
    c.def.card.is_instant() || c.def.card.is_sorcery()
}
fn program(c: &Case, act: bool, pos: usize) -> ResolutionProgram {
    if spell(c) {
        return c.def.spell_effect.clone().unwrap();
    }
    c.def
        .abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Activated(x) if act && !x.is_mana_ability() => Some(x.effects.clone()),
            AbilityKind::Triggered(x) if !act => Some(x.effects.clone()),
            _ => None,
        })
        .nth(pos)
        .expect("printed ability")
}
fn stack(g: &mut GameState, c: &Case, src: ObjectId, ts: Vec<Target>, act: bool) {
    let e = if spell(c) {
        StackEntry::new(src, A)
    } else {
        StackEntry::ability(src, A, program(c, act, 0))
    };
    g.push_to_stack(e.with_targets(ts).with_x(1));
    resolve(g);
}
fn designation(c: &Case, story: bool) {
    for enough in [false, true] {
        let mut g = game();
        let marker = def(&[Artifact], None);
        let src = g.create_object_from_definition(
            &c.def,
            A,
            if spell(c) {
                Zone::Stack
            } else {
                Zone::Battlefield
            },
        );
        let other = g.create_object_from_definition(&def(&[Creature], None), B, Zone::Battlefield);
        let count = if story {
            1
        } else if spell(c) {
            9
        } else {
            8
        };
        for _ in 0..count - 1 {
            g.create_object_from_definition(&marker, A, Zone::Battlefield);
        }
        let land = def(if story { &[Land, Artifact] } else { &[Land] }, None);
        g.create_object_from_definition(&land, A, Zone::Battlefield);
        execute_effect(
            &mut g,
            &Effect::create_emblem(EmblemDescription::new("Test", "")),
            &mut EffectContext::new_default(src, A),
        )
        .unwrap();
        assert!(
            g.command_zone
                .iter()
                .any(|&id| g.object(id).unwrap().kind == ObjectKind::Emblem)
        );
        let pending = g.create_object_from_definition(&marker, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(pending, A));
        if enough {
            g.create_token_object_from_definition(&marker, A, Zone::Battlefield);
        }
        if spell(c) {
            for _ in 0..4 {
                g.create_object_from_definition(&marker, A, Zone::Library);
            }
            let targets = if c.name == "Expel from Orazca" {
                vec![Target::Object(other)]
            } else {
                vec![]
            };
            stack(&mut g, c, src, targets, false);
        }
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.stack.len(), 1);
        if story {
            assert_eq!(g.has_enduring_story(A), enough);
        } else {
            assert_eq!(g.has_citys_blessing(A), enough);
        }
        assert!(!g.has_citys_blessing(B) && !g.has_enduring_story(B));
    }
}
fn emblem(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let p = c
        .def
        .abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Activated(t) if t.is_loyalty_ability() => Some(t.effects.clone()),
            _ => None,
        })
        .last()
        .unwrap();
    g.push_to_stack(StackEntry::ability(src, A, p));
    resolve(&mut g);
    let e = *g
        .command_zone
        .iter()
        .find(|&&x| g.object(x).unwrap().kind == ObjectKind::Emblem)
        .unwrap();
    assert!(!g.battlefield.contains(&e));
    assert_eq!(g.current_colors(e), Some(ColorSet::COLORLESS));
    assert!(g.current_card_types(e).unwrap().is_empty());
    assert!(!g.object(e).unwrap().abilities.is_empty());
    g.move_object_by_effect(src, Zone::Graveyard).unwrap();
    g.next_turn();
    assert!(g.command_zone.contains(&e));
}
fn subtype(name: &str) -> Subtype {
    match name {
        "Merfolk" => Subtype::Merfolk,
        "Pirate" => Subtype::Pirate,
        "Knight" => Subtype::Knight,
        "Dinosaur" => Subtype::Dinosaur,
        "Goblin" => Subtype::Goblin,
        "Vampire" => Subtype::Vampire,
        "Elemental" => Subtype::Elemental,
        "Elf" => Subtype::Elf,
        "Kithkin" => Subtype::Kithkin,
        "Dragon" => Subtype::Dragon,
        _ => panic!("type {name}"),
    }
}
fn target(c: &Case, mode: &str) {
    let mut g = game();
    let src = g.create_object_from_definition(
        &c.def,
        A,
        if spell(c) {
            Zone::Stack
        } else {
            Zone::Battlefield
        },
    );
    let act = matches!(
        c.name.as_str(),
        "Atzocan Seer" | "Nissa, Vital Force" | "Salvager of Ruin"
    );
    let p = program(c, act, usize::from(c.name == "Nissa, Vital Force"));
    let mut candidates = vec![];
    for ty in [
        Artifact,
        Creature,
        Enchantment,
        Planeswalker,
        Land,
        Battle,
        Instant,
        Sorcery,
    ] {
        let d = def(&[ty], None);
        let id = if matches!(ty, Instant | Sorcery) {
            g.create_object_from_definition(&d, A, Zone::Graveyard)
        } else {
            let id = g.create_object_from_definition(&d, A, Zone::Battlefield);
            g.move_object_by_effect(id, Zone::Graveyard).unwrap()
        };
        candidates.push((id, mode == "permanent" && !matches!(ty, Instant | Sorcery)));
    }
    if mode == "Dinosaur" {
        candidates.push((
            g.create_object_from_definition(
                &def(&[Creature, Artifact], Some(Subtype::Dinosaur)),
                A,
                Zone::Graveyard,
            ),
            true,
        ));
    }
    candidates.push((
        g.create_object_from_definition(
            &def(&[Creature], Some(Subtype::Dinosaur)),
            B,
            Zone::Graveyard,
        ),
        false,
    ));
    let req = extract_target_requirements_from_program_with_modes(&g, &p, A, Some(src), None);
    assert!(!req.is_empty());
    for (id, eligible) in candidates {
        assert_eq!(
            req[0].legal_targets.contains(&Target::Object(id)),
            eligible,
            "{:?}",
            g.current_card_types(id)
        );
    }
}
fn cast(c: &Case, kind: &str, mode: &str) {
    for ty in [
        vec![Creature],
        vec![Artifact, Creature],
        vec![Enchantment, Creature],
        vec![Artifact],
        vec![Instant],
    ] {
        let mut g = game();
        let src = g.create_object_from_definition(
            &c.def,
            A,
            if spell(c) {
                Zone::Stack
            } else {
                Zone::Battlefield
            },
        );
        let victim = creature(&mut g, "Attachment", 2, 3);
        if matches!(c.name.as_str(), "Predatory Hunger" | "Brand of Ill Omen") {
            assert!(g.attach_object_to_target(src, AttachmentTarget::Object(victim)));
        }
        let is_creature = ty.contains(&Creature);
        let tribal = matches!(mode, "Merfolk" | "Knight");
        let matching = is_creature && ty.contains(&Artifact);
        let sub = if tribal && matching {
            Some(subtype(mode))
        } else {
            None
        };
        let mut d = def(&ty, sub);
        d.card.mana_cost = Some(ManaCost::from_generic(3));
        if matches!(kind, "ban" | "tax") {
            let id = g.create_object_from_definition(&d, A, Zone::Hand);
            if kind == "ban" {
                g.player_mut(A).unwrap().mana_pool.add(ManaSymbol::Blue, 3);
                let legal = ironsmith::compute_legal_actions(&g, A).unwrap();
                assert_eq!(
                    legal
                        .iter()
                        .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id)),
                    !is_creature
                );
            } else {
                let obj = g.object(id).unwrap();
                assert_eq!(
                    ironsmith::decision::calculate_effective_mana_cost(
                        &g,
                        A,
                        obj,
                        obj.mana_cost.as_ref().unwrap()
                    )
                    .mana_value(),
                    if is_creature { 5 } else { 3 }
                );
            }
            continue;
        }
        let who = if tribal
            || matches!(
                c.name.as_str(),
                "Onslaught" | "Equilibrium" | "Skittering Skirge"
            ) {
            A
        } else {
            B
        };
        let id = g.create_object_from_definition(&d, who, Zone::Stack);
        g.push_to_stack(StackEntry::new(id, who));
        let expected = if tribal {
            matching
        } else if mode == "non" {
            !is_creature
        } else {
            is_creature
        };
        if kind == "counter" {
            let p = program(c, true, usize::from(c.name == "Brine Shaman"));
            let req =
                extract_target_requirements_from_program_with_modes(&g, &p, A, Some(src), None);
            assert_eq!(req[0].legal_targets.contains(&Target::Object(id)), expected);
        } else {
            let event = TriggerEvent::new(
                SpellCastEvent::from_completed_cast(id, who, Zone::Hand, &g),
                Default::default(),
            );
            let mut queue = TriggerQueue::new();
            for t in ironsmith::check_triggers(&g, &event)
                .into_iter()
                .filter(|t| t.source == src)
            {
                queue.add(t);
            }
            assert_eq!(queue.entries.len(), usize::from(expected));
            if expected && matches!(mode, "transform" | "countered" | "revert") {
                put_triggers_on_stack_with_dm(&mut g, &mut queue, &mut First).unwrap();
                assert!(!g.current_is_creature(src));
                if mode == "countered" {
                    execute_effect(
                        &mut g,
                        &Effect::counter(ChooseSpec::SpecificObject(id)),
                        &mut EffectContext::new_default(victim, A),
                    )
                    .unwrap();
                }
                resolve(&mut g);
                assert_eq!(g.stack.len(), usize::from(mode != "countered"));
                assert!(g.current_is_creature(src));
                assert!(!g.current_has_card_type(src, Enchantment));
                if mode == "revert" {
                    stack(&mut g, c, src, vec![], true);
                    assert!(
                        g.current_has_card_type(src, Enchantment) && !g.current_is_creature(src)
                    );
                }
            }
        }
    }
}
fn search(c: &Case, mode: &str) {
    for ty in [
        Artifact,
        Creature,
        Enchantment,
        Land,
        Planeswalker,
        Battle,
        Instant,
        Sorcery,
    ] {
        let mut g = game();
        let tribal = !mode.is_empty();
        if tribal && !matches!(ty, Artifact | Creature | Instant) {
            continue;
        }
        let src = g.create_object_from_definition(
            &c.def,
            A,
            if spell(c) {
                Zone::Stack
            } else {
                Zone::Battlefield
            },
        );
        let matched = if tribal {
            ty == Creature
        } else {
            !matches!(ty, Instant | Sorcery)
        };
        let d = if tribal && matched {
            def(&[Artifact, Creature], Some(subtype(mode)))
        } else if tribal && ty == Artifact {
            def(&[Creature], Some(Subtype::Cat))
        } else {
            def(&[ty], None)
        };
        let id = g.create_object_from_definition(&d, A, Zone::Library);
        let key = g.object(id).unwrap().stable_id;
        if c.name == "Primal Surge" {
            // The ruling concerns which cards qualify for the optional move.
            // Decline the offer so the repeat instruction never applies.
            struct Decline(bool);
            impl ironsmith::DecisionMaker for Decline {
                fn decide_boolean(
                    &mut self,
                    _: &GameState,
                    ctx: &ironsmith::decisions::context::BooleanContext,
                ) -> bool {
                    assert!(!self.0, "Primal Surge repeated despite declining");
                    self.0 = ctx.can_accept;
                    false
                }
            }
            let mut dm = Decline(false);
            g.push_to_stack(StackEntry::new(src, A));
            resolve_stack_entry_with(&mut g, &mut dm)
                .unwrap()
                .expect_complete();
            let moved = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(g.object(moved).unwrap().zone, Zone::Exile);
            assert_eq!(dm.0, matched, "{ty:?}");
            continue;
        }
        let top = c.name.starts_with("Forerunner");
        if top {
            g.create_object_from_definition(&def(&[Sorcery], None), A, Zone::Library);
        }
        stack(
            &mut g,
            c,
            src,
            vec![],
            matches!(
                c.name.as_str(),
                "Planar Bridge" | "Priest of the Wakening Sun"
            ),
        );
        let x = g.find_object_by_stable_id(key).unwrap();
        if top {
            assert_eq!(g.object(x).unwrap().zone, Zone::Library);
            if matched {
                assert_eq!(g.player(A).unwrap().library.last(), Some(&x));
            }
        } else {
            let end = if tribal
                || matches!(
                    c.name.as_str(),
                    "Acolyte of Affliction" | "Bond of Flourishing"
                ) {
                Zone::Hand
            } else {
                Zone::Battlefield
            };
            assert_eq!(g.object(x).unwrap().zone == end, matched, "{ty:?}");
        }
    }
}
fn reveal(c: &Case, arg: &str) {
    let (ty, color) = arg.split_once(':').unwrap();
    for matched in [false, true] {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
        let d = def(
            &[Artifact, Creature],
            Some(if matched { subtype(ty) } else { Subtype::Cat }),
        );
        g.create_object_from_definition(&d, A, Zone::Hand);
        g.player_mut(A).unwrap().mana_pool.add(
            ManaSymbol::from_color(
                Color::from_mana_code_or_name(&color.to_ascii_lowercase()).unwrap(),
            ),
            c.def.card.mana_value(),
        );
        let can = ironsmith::compute_legal_actions(&g, A)
            .unwrap()
            .iter()
            .any(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id));
        assert_eq!(can, matched, "only base cost available");
    }
}
fn discount(c: &Case) {
    let mut g = game();
    g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    for ty in [Subtype::Cat, Subtype::Dinosaur] {
        let d = CardDefinitionBuilder::new(CardId::new(), "Dinosaur enthusiast")
            .card_types(vec![Artifact, Creature])
            .subtypes(vec![ty])
            .mana_cost(ManaCost::from_generic(4))
            .power_toughness(PowerToughness::fixed(2, 3))
            .build();
        let id = g.create_object_from_definition(&d, A, Zone::Hand);
        let obj = g.object(id).unwrap();
        let discount = if ty == Subtype::Cat {
            0
        } else if c.name == "Knight of the Stampede" {
            2
        } else {
            1
        };
        assert_eq!(
            ironsmith::decision::calculate_effective_mana_cost(
                &g,
                A,
                obj,
                obj.mana_cost.as_ref().unwrap()
            )
            .mana_value(),
            4 - discount
        );
    }
}
fn count(c: &Case, under: bool, mode: &str) {
    // First isolate the opponent and noncreature decoys, then add a real card
    // and finally isolate the token in an otherwise identical graveyard.
    let inputs = if under {
        &[(false, false), (true, false), (false, true), (true, true)][..]
    } else {
        &[(false, false), (true, false)][..]
    };
    for &(extra, token) in inputs {
        let mut g = game();
        let witness = g.create_object_from_definition(
            &def(&[Creature], None),
            if mode == "damage" { B } else { A },
            Zone::Battlefield,
        );
        let n = if under {
            let d = def(&[Creature, Artifact], None);
            if token {
                let t = g.create_token_object_from_definition(&d, A, Zone::Graveyard);
                assert_eq!(g.object(t).unwrap().kind, ObjectKind::Token);
            }
            g.create_object_from_definition(&d, B, Zone::Graveyard);
            g.create_object_from_definition(&def(&[Artifact], None), A, Zone::Graveyard);
            if extra {
                g.create_object_from_definition(&d, A, Zone::Graveyard);
            }
            i32::from(extra)
        } else {
            let l = g.create_object_from_definition(
                &def(&[Land], Some(Subtype::Swamp)),
                A,
                Zone::Battlefield,
            );
            assert_eq!(g.current_colors(l), Some(ColorSet::COLORLESS));
            let black = CardDefinitionBuilder::new(CardId::new(), "Black artifact")
                .card_types(vec![Artifact])
                .color_indicator(ColorSet::BLACK)
                .build();
            g.create_object_from_definition(&black, B, Zone::Battlefield);
            if extra {
                g.create_object_from_definition(&black, A, Zone::Battlefield);
            }
            // Shimmercreep is black, so use a different extra color for it.
            let base = if spell(c) || mode == "cost" {
                0
            } else if c.name == "Glister Bairn" {
                2
            } else {
                1
            };
            if c.name == "Shimmercreep" && extra {
                let red = CardDefinitionBuilder::new(CardId::new(), "Red")
                    .card_types(vec![Artifact])
                    .color_indicator(ColorSet::RED)
                    .build();
                g.create_object_from_definition(&red, A, Zone::Battlefield);
            }
            base + i32::from(extra)
        };
        let id = g.create_object_from_definition(
            &c.def,
            A,
            if mode == "cost" {
                Zone::Hand
            } else if spell(c) || matches!(mode, "counters" | "damage") {
                Zone::Stack
            } else {
                Zone::Battlefield
            },
        );
        if mode == "cost" {
            let obj = g.object(id).unwrap();
            let cost = obj.mana_cost.as_ref().unwrap();
            assert_eq!(
                ironsmith::decision::calculate_effective_mana_cost(&g, A, obj, cost).mana_value()
                    + n as u32,
                cost.mana_value()
            );
        } else if mode == "counters" {
            let key = g.object(id).unwrap().stable_id;
            g.push_to_stack(StackEntry::new(id, A));
            resolve(&mut g);
            assert_eq!(
                g.counter_count(
                    g.find_object_by_stable_id(key).unwrap(),
                    CounterType::PlusOnePlusOne
                ),
                n as u32
            );
        } else if mode == "power" {
            assert_eq!(g.current_power(id), Some(n));
        } else if mode == "mana" {
            g.remove_summoning_sickness(id);
            activate(&mut g, id, 0);
            assert_eq!(g.player(A).unwrap().mana_pool.total(), n as u32);
        } else {
            for _ in 0..4 {
                g.create_object_from_definition(&def(&[Land], None), A, Zone::Library);
            }
            let ts = match mode {
                "pump" | "shrink" => vec![Target::Object(witness)],
                "damage" if under => vec![Target::Player(B)],
                "damage" => vec![Target::Object(witness)],
                _ => vec![],
            };
            let before = g.battlefield.len();
            if mode == "damage" {
                // "It deals" needs the actual enters event to bind the source.
                g.push_to_stack(StackEntry::new(id, A));
                resolve(&mut g);
                let mut q = TriggerQueue::new();
                ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                assert_eq!(g.stack.last().unwrap().targets, ts);
                resolve(&mut g);
            } else {
                stack(&mut g, c, id, ts, false);
            }
            match mode {
                "tokens" => assert_eq!(g.battlefield.len(), before + n as usize),
                "life" => assert_eq!(g.player(A).unwrap().life, 20 + n),
                "damage" if !under => assert_eq!(g.damage_on(witness), n as u32),
                "damage" | "drain" => assert_eq!(g.player(B).unwrap().life, 20 - n),
                "draw" => assert_eq!(g.player(A).unwrap().hand.len(), n as usize),
                "pump" => assert_eq!(g.current_power(witness), Some(4 + n)),
                "shrink" => assert_eq!(g.current_power(witness), Some(4 - n)),
                _ => unreachable!(),
            }
        }
    }
}
fn activate(g: &mut GameState, id: ObjectId, index: usize) {
    let i = g
        .current_abilities(id)
        .unwrap()
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(t) if t.is_runtime_mana_ability(g, id, A) => Some(i),
            _ => None,
        })
        .nth(index)
        .unwrap();
    perform_activate_mana_ability(g, A, id, i, &mut First).unwrap();
}
fn pain(c: &Case) {
    for i in [0, 1] {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        assert_eq!(g.current_colors(id), Some(ColorSet::COLORLESS));
        activate(&mut g, id, i);
        assert_eq!(g.player(A).unwrap().life, 20 - i as i32);
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
        assert_eq!(g.player(A).unwrap().mana_pool.colorless, u64::from(i == 0));
    }
}
pub(super) fn run(c: &Case) {
    let (kind, mode) = c.scenario.split_once(':').unwrap_or((&c.scenario, ""));
    match kind {
        "ascend" | "storied" => designation(c, kind == "storied"),
        "emblem" => emblem(c),
        "cast" | "ban" | "tax" | "counter" => cast(c, kind, mode),
        "target" => target(c, mode),
        "search" | "find" => search(c, mode),
        "discount" => discount(c),
        "reveal" => reveal(c, mode),
        "vivid" | "under" => count(c, kind == "under", mode),
        "pain" => pain(c),
        "sliver" => sliver(c),
        "choose" => choose(c),
        _ => panic!("unexpected scenario"),
    }
}

fn sliver(c: &Case) {
    use ironsmith::continuous::{ContinuousEffect, EffectTarget, Modification};
    use ironsmith::events::{DamageEvent, DamageTarget, EventCause};
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let other = g.create_object_from_definition(
        &def(&[Creature], Some(Subtype::Sliver)),
        A,
        Zone::Battlefield,
    );
    let foe = g.create_object_from_definition(
        &def(&[Creature], Some(Subtype::Cat)),
        B,
        Zone::Battlefield,
    );
    for changed in [false, true] {
        if changed {
            g.effect_store.continuous_effects.add_effect(
                ContinuousEffect::new(
                    foe,
                    B,
                    EffectTarget::Specific(src),
                    Modification::SetSubtypes(vec![Subtype::Cat]),
                )
                .until(ironsmith::Until::EndOfTurn),
            );
        }
        g.refresh_continuous_state().unwrap();
        for x in [src, other] {
            let applies = x == other || !changed;
            assert_eq!(g.current_has_subtype(x, Subtype::Sliver), applies);
            match c.name.as_str() {
                "Shifting Sliver" => assert_eq!(
                    ironsmith::can_block(g.object(x).unwrap(), g.object(foe).unwrap(), &g),
                    !applies
                ),
                "Sidewinder Sliver" => assert_eq!(
                    g.object_has_ability(x, &ironsmith::StaticAbility::flanking()),
                    applies
                ),
                _ => {
                    let t = if c.name == "Toxin Sliver" {
                        DamageTarget::Object(foe)
                    } else {
                        DamageTarget::Player(B)
                    };
                    let ev = TriggerEvent::new_with_provenance(
                        DamageEvent::with_cause(x, t, 2, true, EventCause::combat_damage(x)),
                        Default::default(),
                    );
                    assert_eq!(
                        ironsmith::check_triggers(&g, &ev)
                            .iter()
                            .filter(|e| e.source == src)
                            .count(),
                        usize::from(applies)
                    );
                }
            }
        }
    }
}

struct Pick(&'static str, bool);
impl ironsmith::DecisionMaker for Pick {
    fn decide_options(
        &mut self,
        _: &GameState,
        ctx: &ironsmith::decisions::context::SelectOptionsContext,
    ) -> Vec<usize> {
        assert!(
            !ctx.options
                .iter()
                .any(|o| o.legal && o.description == "Cat Warrior")
        );
        let selected = ctx
            .options
            .iter()
            .find(|o| o.legal && o.description == self.0)
            .expect("legal single creature type");
        self.1 = true;
        vec![selected.index]
    }
}
fn choose(c: &Case) {
    for (name, ty) in [("Cat", Subtype::Cat), ("Warrior", Subtype::Warrior)] {
        let mut g = game();
        let d = def(&[Creature], Some(Subtype::Cat));
        let catwarrior = CardDefinitionBuilder::new(CardId::new(), "Warrior")
            .card_types(vec![Creature])
            .subtypes(vec![Subtype::Cat, Subtype::Warrior])
            .power_toughness(PowerToughness::fixed(2, 3))
            .build();
        let x = g.create_object_from_definition(&catwarrior, A, Zone::Battlefield);
        let cat = g.create_object_from_definition(&d, A, Zone::Battlefield);
        let src = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let key = g.object(src).unwrap().stable_id;
        g.push_to_stack(StackEntry::new(src, A));
        let mut pick = Pick(name, false);
        resolve_stack_entry_with(&mut g, &mut pick)
            .unwrap()
            .expect_complete();
        assert!(pick.1);
        assert!(g.battlefield.contains(&x));
        match c.name.as_str() {
            "Kindred Charge" => {
                assert_eq!(g.battlefield.len(), if ty == Subtype::Cat { 4 } else { 3 })
            }
            "Kindred Dominance" => assert_eq!(g.battlefield.contains(&cat), ty == Subtype::Cat),
            _ => {
                let obj = g.find_object_by_stable_id(key).unwrap();
                assert_eq!(g.chosen_creature_type(obj), Some(ty));
                if matches!(c.name.as_str(), "Kindred Boon" | "Mirror of the Forebears") {
                    let req = extract_target_requirements_from_program_with_modes(
                        &g,
                        &program(c, true, 0),
                        A,
                        Some(obj),
                        None,
                    );
                    assert!(req[0].legal_targets.contains(&Target::Object(x)));
                    assert_eq!(
                        req[0].legal_targets.contains(&Target::Object(cat)),
                        ty == Subtype::Cat
                    );
                }
            }
        }
    }
}
