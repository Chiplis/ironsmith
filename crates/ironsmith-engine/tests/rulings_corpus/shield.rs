//! Observe each replacement before the next state-based action check.
use super::*;
use CounterType::{MinusOneMinusOne as Minus, PlusOnePlusOne as Plus, Shield};
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo, ChooseSpec, CombatState, Effect, EffectContext,
    EffectExecutor, LegalAction, ManaCost, ManaSymbol, StackEntry, StaticAbility, Subtype, Target,
    Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker,
    effects::{DealDamageEffect, DestroyEffect},
    game_loop::{execute_combat_damage_step, resolve_stack_entry_with},
    object::AttachmentTarget,
    rules::state_based::apply_state_based_actions_with,
    turn::execute_cleanup_step,
};
fn resolve(g: &mut GameState, e: StackEntry) {
    g.push_to_stack(e);
    resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
}
fn sba(g: &mut GameState) {
    apply_state_based_actions_with(g, &mut SelectFirstDecisionMaker).unwrap();
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn cast(c: &Case, g: &mut GameState, target: Option<ObjectId>) {
    let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
    resolve(
        g,
        StackEntry::new(id, A).with_targets(target.into_iter().map(Target::Object).collect()),
    );
}
fn enter(c: &Case, g: &mut GameState) -> ObjectId {
    let old = g.battlefield.clone();
    cast(c, g, None);
    *g.battlefield
        .iter()
        .find(|id| !old.contains(id))
        .expect("permanent entered")
}
fn ability(c: &Case, src: ObjectId, triggered: bool, n: usize) -> StackEntry {
    let effects = c
        .def
        .abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Activated(x) if !triggered => Some(x.effects.clone()),
            AbilityKind::Triggered(x) if triggered => Some(x.effects.clone()),
            _ => None,
        })
        .nth(n)
        .expect("printed ability");
    StackEntry::ability(src, A, effects)
}
fn hit(g: &mut GameState, src: ObjectId, to: ChooseSpec, amount: i32, bypass: bool) {
    let controller = g.current_controller(src).unwrap();
    DealDamageEffect::new(amount, to)
        .with_unpreventable(bypass)
        .execute(g, &mut EffectContext::new_default(src, controller))
        .unwrap();
}
fn destroy(g: &mut GameState, id: ObjectId) {
    DestroyEffect::with_spec(ChooseSpec::SpecificObject(id))
        .execute(g, &mut EffectContext::new_default(id, A))
        .unwrap();
}
fn sacrifice(g: &mut GameState, id: ObjectId) {
    let controller = g.current_controller(id).unwrap();
    resolve(
        g,
        StackEntry::ability(id, controller, vec![Effect::sacrifice_source()]),
    );
    assert!(!g.battlefield.contains(&id));
}
fn body(g: &mut GameState, owner: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Recipient")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 5))
        .haste()
        .build();
    g.create_object_from_definition(&d, owner, Zone::Battlefield)
}
fn attack(id: ObjectId) -> CombatState {
    let mut combat = CombatState::default();
    combat.attackers.push(AttackerInfo {
        creature: id,
        target: AttackTarget::Player(B),
    });
    combat
}

// For trigger instructions we begin at resolution with a legal chosen target.
fn protected(c: &Case, g: &mut GameState, kind: &str) -> ObjectId {
    let id = if kind == "entry" {
        if c.name == "Undercover Operative" {
            // The shield is conditional on copying a creature we control.
            let other = body(g, A);
            struct CopySubject(ObjectId);
            impl ironsmith::DecisionMaker for CopySubject {
                fn decide_options(
                    &mut self,
                    _: &GameState,
                    c: &ironsmith::decisions::context::SelectOptionsContext,
                ) -> Vec<usize> {
                    vec![
                        c.options
                            .iter()
                            .find(|o| o.object_id == Some(self.0))
                            .expect("copy our creature")
                            .index,
                    ]
                }
                fn decide_boolean(
                    &mut self,
                    _: &GameState,
                    c: &ironsmith::decisions::context::BooleanContext,
                ) -> bool {
                    c.can_accept
                }
            }
            let spell = g.create_object_from_definition(&c.def, A, Zone::Stack);
            let key = g.object(spell).unwrap().stable_id;
            g.push_to_stack(StackEntry::new(spell, A));
            resolve_stack_entry_with(g, &mut CopySubject(other))
                .unwrap()
                .expect_complete();
            let id = g.find_object_by_stable_id(key).unwrap();
            assert_eq!(g.current_name(id), g.current_name(other));
            assert_eq!(g.counter_count(other, Shield), 0);
            id
        } else {
            enter(c, g)
        }
    } else {
        let opponent = matches!(
            c.name.as_str(),
            "Shield Broker" | "Kros, Defense Contractor"
        );
        let target = body(g, if opponent { B } else { A });
        match kind {
            "spell" => cast(c, g, Some(target)),
            "trigger" => {
                let zone = if c.name == "Brokers Veteran" {
                    Zone::Graveyard
                } else {
                    Zone::Battlefield
                };
                let src = g.create_object_from_definition(&c.def, A, zone);
                if c.name == "Family's Favor" {
                    g.combat = Some(attack(target));
                }
                let mut e = ability(c, src, true, 0).with_targets(vec![Target::Object(target)]);
                if matches!(c.name.as_str(), "Brotherhood Outcast" | "Proud Pack-Rhino") {
                    e = e.with_chosen_modes(Some(vec![usize::from(
                        c.name == "Brotherhood Outcast",
                    )]));
                }
                resolve(g, e);
                g.combat = None;
            }
            "transfer" => {
                let src = enter(c, g);
                assert_eq!(g.counter_count(src, Shield), 1);
                let e = ability(c, src, false, 1).with_targets(vec![Target::Object(target)]);
                resolve(g, e);
                assert_eq!(g.counter_count(src, Shield), 0);
            }
            "shared" => {
                g.add_counters(target, Shield, 1).unwrap();
            }
            _ => unreachable!(),
        }
        target
    };
    assert_eq!(
        g.counter_count(id, Shield),
        if c.name == "Sanctuary Warden" { 2 } else { 1 }
    );
    id
}
fn shields(c: &Case, kind: &str, mode: &str) {
    let mut g = game();
    let id = protected(c, &mut g, kind);
    let src = creature(&mut g, "Damage dealer", 2, 3);
    let to = ChooseSpec::SpecificObject(id);
    let n = g.counter_count(id, Shield);
    match mode {
        "multiple" | "bypass" => {
            if n == 1 {
                g.add_counters(id, Shield, 1).unwrap();
            }
            assert_eq!(g.counter_count(id, Shield), 2);
            hit(&mut g, src, to.clone(), 3, mode == "bypass");
            assert_eq!(g.counter_count(id, Shield), 1);
            assert_eq!(g.damage_on(id), if mode == "bypass" { 3 } else { 0 });
            if mode == "multiple" {
                hit(&mut g, src, to.clone(), 2, false);
                assert_eq!(g.counter_count(id, Shield), 0);
                assert_eq!(g.damage_on(id), 0);
                hit(&mut g, src, to, 1, false);
                assert_eq!(g.damage_on(id), 1);
            }
        }
        "blank" => {
            assert!(!g.current_abilities(id).unwrap().is_empty());
            change(&mut g, id, Modification::RemoveAllAbilities);
            assert!(g.current_abilities(id).unwrap().is_empty());
            hit(&mut g, src, to, 2, false);
            assert_eq!(g.counter_count(id, Shield), n - 1);
            assert_eq!(g.damage_on(id), 0);
        }
        "sacrifice" => {
            let owner = g.object(id).unwrap().owner;
            let before = g.player(owner).unwrap().graveyard.len();
            sacrifice(&mut g, id);
            assert_eq!(g.player(owner).unwrap().graveyard.len(), before + 1);
        }
        "destroy" => {
            g.mark_damage(id, 1);
            assert!(!g.is_tapped(id));
            destroy(&mut g, id);
            assert!(g.battlefield.contains(&id));
            assert_eq!(g.counter_count(id, Shield), n - 1);
            assert_eq!(g.regeneration_shield_count(id), 0);
            assert!(!g.is_tapped(id));
            assert_eq!(g.damage_on(id), 1);
        }
        "lethal" => {
            let toughness = g.calculated_toughness(id).unwrap();
            assert!(toughness > 0);
            g.mark_damage(id, toughness as u32);
            sba(&mut g);
            assert!(!g.battlefield.contains(&id));
            let mut g = game();
            let id = protected(c, &mut g, kind);
            change(
                &mut g,
                id,
                Modification::ModifyPowerToughness {
                    power: 0,
                    toughness: 2,
                },
            );
            g.add_counters(id, Shield, 1).unwrap();
            let d = CardDefinitionBuilder::new(CardId::new(), "Venom")
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(1, 1))
                .deathtouch()
                .build();
            let src = g.create_object_from_definition(&d, A, Zone::Battlefield);
            hit(&mut g, src, ChooseSpec::SpecificObject(id), 1, true);
            assert_eq!(g.counter_count(id, Shield), n);
            assert_eq!(g.damage_on(id), 1);
            assert!(g.calculated_toughness(id).unwrap() > 1);
            sba(&mut g);
            assert!(!g.battlefield.contains(&id));
        }
        _ => unreachable!(),
    }
}
fn unique(c: &Case, professional: bool) {
    for count in [1, 2] {
        let mut g = game();
        let id = if professional {
            creature(&mut g, "Recipient", 2, 3)
        } else {
            let d = CardDefinitionBuilder::new(CardId::new(), "Automaton")
                .card_types(vec![CardType::Artifact, CardType::Creature])
                .power_toughness(PowerToughness::fixed(1, 3))
                .build();
            let artifact = CardDefinitionBuilder::new(CardId::new(), "Relic")
                .card_types(vec![CardType::Artifact])
                .build();
            g.create_object_from_definition(&artifact, A, Zone::Battlefield);
            g.create_object_from_definition(&d, A, Zone::Battlefield)
        };
        g.add_counters(id, Shield, count).unwrap();
        cast(c, &mut g, professional.then_some(id));
        assert_eq!(
            g.counter_count(id, Shield),
            if professional { count - 1 } else { 0 }
        );
        assert_eq!(g.damage_on(id), if professional { 3 } else { 2 - count });
        sba(&mut g);
        assert_eq!(g.battlefield.contains(&id), !professional);
    }
}
fn phantom(c: &Case, key: &str) {
    let mut g = game();
    let id = enter(c, &mut g);
    let n = g.counter_count(id, Plus);
    assert!(n >= 2);
    let src = body(&mut g, B);
    let to = ChooseSpec::SpecificObject(id);
    match key {
        "zero" => {
            change(
                &mut g,
                id,
                Modification::ModifyPowerToughness {
                    power: 0,
                    toughness: 3,
                },
            );
            g.remove_counters(id, Plus, n, None, None).unwrap();
            sba(&mut g);
            assert!(g.battlefield.contains(&id));
            hit(&mut g, src, to, 3, false);
            assert_eq!(g.counter_count(id, Plus), 0);
            assert_eq!(g.damage_on(id), 0);
        }
        "bypass" => {
            hit(&mut g, src, to, 1, true);
            assert_eq!(g.damage_on(id), 1);
            assert_eq!(g.counter_count(id, Plus), n - 1);
        }
        "combat" => {
            let other = body(&mut g, B);
            let mut combat = attack(id);
            combat.blockers.insert(id, vec![src, other]);
            combat.blocked_attackers.insert(id);
            combat.block_declaration_complete = true;
            execute_combat_damage_step(&mut g, &combat, false);
            assert_eq!(g.damage_on(id), 0);
            assert_eq!(g.counter_count(id, Plus), n - 1);
        }
        _ => unreachable!(),
    }
}
fn infectious(c: &Case, g: &mut GameState) -> ObjectId {
    match c.name.as_str() {
        "Carrion Call" | "Trigon of Infestation" => {
            if c.name == "Carrion Call" {
                cast(c, g, None);
            } else {
                let src = enter(c, g);
                resolve(g, ability(c, src, false, 1));
            }
            *g.battlefield
                .iter()
                .find(|&&id| g.current_has_card_type(id, CardType::Creature))
                .unwrap()
        }
        "Tainted Strike" => {
            let dealer = body(g, A);
            cast(c, g, Some(dealer));
            dealer
        }
        "Grafted Exoskeleton" => {
            let dealer = body(g, A);
            let equip = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            assert!(g.attach_object_to_target(equip, AttachmentTarget::Object(dealer)));
            dealer
        }
        _ => {
            let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            if c.name == "Vector Asp" {
                resolve(g, ability(c, src, false, 0));
            }
            src
        }
    }
}
fn infect(c: &Case, key: &str) {
    for prevent in [false, true] {
        let mut g = game();
        let src = infectious(c, &mut g);
        let id = body(&mut g, B);
        if prevent {
            resolve(
                &mut g,
                StackEntry::ability(id, B, vec![Effect::prevent_all_damage(Until::EndOfTurn)]),
            );
        }
        hit(&mut g, src, ChooseSpec::SpecificPlayer(B), 2, false);
        hit(&mut g, src, ChooseSpec::SpecificObject(id), 2, false);
        let expected = if prevent { 0 } else { 2 };
        assert_eq!(g.player(B).unwrap().life, 20);
        assert_eq!(g.player(B).unwrap().poison_counters, expected);
        assert_eq!(g.counter_count(id, Minus), expected);
        assert_eq!(g.damage_on(id), 0);
        if key == "cleanup" {
            // Regeneration registers a one-shot replacement effect, separate
            // from the legacy shield count on the object.
            ironsmith::execute_effect(
                &mut g,
                &Effect::regenerate(ChooseSpec::SpecificObject(id), Until::EndOfTurn),
                &mut EffectContext::new_default(id, B),
            )
            .unwrap();
            destroy(&mut g, id);
            assert!(g.is_tapped(id));
            assert!(g.battlefield.contains(&id));
            assert_eq!(g.counter_count(id, Minus), expected);
            execute_cleanup_step(&mut g);
            assert!(g.battlefield.contains(&id));
            assert_eq!(g.counter_count(id, Minus), expected);
        }
    }
}
struct ChooseSource(ObjectId);
impl ironsmith::DecisionMaker for ChooseSource {
    fn decide_objects(
        &mut self,
        _: &GameState,
        _: &ironsmith::decisions::context::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        vec![self.0]
    }
}
fn circle(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let builder = CardDefinitionBuilder::new(CardId::new(), "Chosen source");
    let d = match c.name.split_once(": ").unwrap().1 {
        "Lands" => builder.card_types(vec![CardType::Land]),
        "Artifacts" => builder.card_types(vec![CardType::Artifact]),
        color => {
            let symbol = match color {
                "Black" => ManaSymbol::Black,
                "Blue" => ManaSymbol::Blue,
                "White" => ManaSymbol::White,
                "Red" => ManaSymbol::Red,
                "Green" => ManaSymbol::Green,
                _ => unreachable!(),
            };
            builder
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(3, 3))
                .mana_cost(ManaCost::from_pips(vec![vec![symbol]]))
        }
    }
    .build();
    let chosen = g.create_object_from_definition(&d, B, Zone::Battlefield);
    let other = body(&mut g, B);
    g.push_to_stack(ability(c, src, false, 0));
    resolve_stack_entry_with(&mut g, &mut ChooseSource(chosen))
        .unwrap()
        .expect_complete();
    assert_eq!(g.player(A).unwrap().life, 20);
    let to = ChooseSpec::SpecificPlayer(A);
    hit(&mut g, other, to.clone(), 1, false);
    assert_eq!(g.player(A).unwrap().life, 19);
    hit(&mut g, chosen, to.clone(), 3, false);
    assert_eq!(g.player(A).unwrap().life, 19);
    hit(&mut g, chosen, to.clone(), 3, false);
    assert_eq!(g.player(A).unwrap().life, 16);
    g.push_to_stack(ability(c, src, false, 0));
    resolve_stack_entry_with(&mut g, &mut ChooseSource(chosen))
        .unwrap()
        .expect_complete();
    execute_cleanup_step(&mut g);
    hit(&mut g, chosen, to, 3, false);
    assert_eq!(g.player(A).unwrap().life, 13);
}
fn regenerate(c: &Case) {
    for lethal in [false, true] {
        let mut g = game();
        let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let d = CardDefinitionBuilder::new(CardId::new(), "Spare")
            .card_types(vec![CardType::Creature])
            .subtypes(vec![Subtype::Goblin])
            .power_toughness(PowerToughness::fixed(1, 1))
            .build();
        g.create_object_from_definition(&d, A, Zone::Battlefield);
        g.create_object_from_definition(&d, A, Zone::Hand);
        g.player_mut(A).unwrap().mana_pool.add(ManaSymbol::Black, 2);
        let n = usize::from(c.name == "Skithiryx, the Blight Dragon");
        let index = c
            .def
            .abilities
            .iter()
            .enumerate()
            .filter(|(_, a)| matches!(&a.kind, AbilityKind::Activated(_)))
            .nth(n)
            .unwrap()
            .0;
        if lethal {
            g.tap(id);
        }
        assert_eq!(g.damage_on(id), 0);
        assert!(ironsmith::compute_legal_actions(&g,A).unwrap().iter().any(|a|matches!(a,LegalAction::ActivateAbility{source,ability_index} if *source==id && *ability_index==index)));
        resolve(&mut g, ability(c, id, false, n));
        assert!(g.battlefield.contains(&id));
        assert_eq!(g.is_tapped(id), lethal);
        if lethal {
            let amount = g.calculated_toughness(id).unwrap() as u32;
            g.mark_damage(id, amount);
            sba(&mut g);
        } else {
            destroy(&mut g, id);
        }
        assert!(g.battlefield.contains(&id));
        assert!(g.is_tapped(id));
        assert_eq!(g.damage_on(id), 0);
        // A second destruction must succeed after the one-shot replacement.
        destroy(&mut g, id);
        assert!(!g.battlefield.contains(&id));
    }
}
fn indestructible(c: &Case) {
    // Test the legend rule independently of the two ways to destroy a creature.
    if c.name != "Darksteel Juggernaut" {
        let mut g = game();
        let legend = if matches!(
            c.name.as_str(),
            "Sapling of Colfenor" | "Ulamog, the Infinite Gyre"
        ) {
            c.def.clone()
        } else {
            CardDefinitionBuilder::new(CardId::new(), "Indestructible legend")
                .card_types(vec![CardType::Creature])
                .supertypes(vec![ironsmith::Supertype::Legendary])
                .power_toughness(PowerToughness::fixed(2, 2))
                .indestructible()
                .build()
        };
        for _ in 0..2 {
            g.create_object_from_definition(&legend, A, Zone::Battlefield);
        }
        assert_eq!(g.battlefield.len(), 2);
        // apply_state_based_actions_with intentionally skips legend decisions.
        let keep = g.battlefield[0];
        assert_eq!(
            ironsmith::rules::state_based::get_legend_rule_specs(&g).len(),
            1
        );
        ironsmith::rules::state_based::apply_legend_rule_choice(&mut g, keep).unwrap();
        assert!(g.battlefield.contains(&keep));
        assert_eq!(g.battlefield.len(), 1);
        assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
    }
    for sacrifice_it in [true, false] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let id = match c.name.as_str() {
            "Eldrazi Monument" => body(&mut g, A),
            "Dauntless Escort" | "Deathless Angel" => {
                let other = body(&mut g, A);
                let mut e = ability(c, src, false, 0);
                if c.name == "Dauntless Escort" {
                    sacrifice(&mut g, src);
                } else {
                    e = e.with_targets(vec![Target::Object(other)]);
                }
                resolve(&mut g, e);
                other
            }
            "Thornling" => {
                resolve(&mut g, ability(c, src, false, 2));
                src
            }
            "Transcendent Master" => {
                g.add_counters(src, CounterType::Level, 12).unwrap();
                g.refresh_continuous_state().unwrap();
                src
            }
            _ => src,
        };
        assert!(g.object_has_ability(id, &StaticAbility::indestructible()));
        let t = g.calculated_toughness(id).unwrap();
        assert!(t > 0);
        destroy(&mut g, id);
        assert!(g.battlefield.contains(&id));
        g.mark_damage(id, t as u32);
        sba(&mut g);
        assert!(g.battlefield.contains(&id));
        if sacrifice_it {
            sacrifice(&mut g, id);
        } else {
            change(
                &mut g,
                id,
                Modification::ModifyPowerToughness {
                    power: 0,
                    toughness: -t,
                },
            );
            assert_eq!(g.calculated_toughness(id), Some(0));
            sba(&mut g);
        }
        assert!(!g.battlefield.contains(&id));
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "circle" => circle(c),
        "regenerate" => regenerate(c),
        "indestructible" => indestructible(c),
        "professional" | "structural" => unique(c, c.scenario == "professional"),
        s => {
            let (kind, mode) = s
                .trim_start_matches("shared:shield:")
                .split_once(':')
                .unwrap_or(("shared", s.trim_start_matches("shared:shield:")));
            match kind {
                "phantom" => phantom(c, mode),
                "infect" => infect(c, mode),
                _ => shields(c, kind, mode),
            }
        }
    }
}
