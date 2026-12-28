//! Compare legal and illegal resolutions from the same announced spell.
//! For delayed entry and equipment triggers the host is chosen independently.
use super::*;
use ironsmith::{
    AbilityKind, CastingMethod, ChooseSpec, DecisionMaker, Effect, LegalAction, StackEntry,
    StaticAbility, Subtype, Supertype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{PriorityContext, TargetsContext},
    game_loop::{
        build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
        validate_stack_entry_targets,
    },
    object::AttachmentTarget::{Object, Player},
    resolution::ResolutionProgram as Program,
    static_abilities::StaticAbilityId as K,
};
fn fixture(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace(' ',"-"),"faces":[n]})).remove(0)
}
fn sba(g: &mut GameState) {
    for _ in 0..6 {
        if !ironsmith::rules::state_based::apply_state_based_actions_with(g, &mut First).unwrap() {
            return;
        }
    }
    panic!("attachments not stable")
}
fn change(g: &mut GameState, x: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(x), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn shroud(g: &mut GameState, id: ObjectId) {
    change(g, id, Modification::AddAbility(StaticAbility::shroud()))
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn trigger(g: &mut GameState) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn body(g: &mut GameState, p: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Knight")
        .card_types(vec![CardType::Creature, CardType::Artifact])
        .supertypes(vec![Supertype::Legendary])
        .subtypes(vec![
            Subtype::Knight,
            Subtype::Rogue,
            Subtype::Wizard,
            Subtype::Soldier,
            Subtype::Warrior,
            Subtype::Shaman,
        ])
        .power_toughness(PowerToughness::fixed(3, 8))
        .build();
    g.create_object_from_definition(&d, p, Zone::Battlefield)
}
fn ability(d: &CardDefinition, index: usize) -> Program {
    d.abilities
        .iter()
        .filter_map(|a| match &a.kind {
            AbilityKind::Triggered(t) => Some(t.effects.clone()),
            AbilityKind::Activated(t) => Some(t.effects.clone()),
            _ => None,
        })
        .nth(index)
        .unwrap()
}
fn aim(g: &mut GameState, mut entry: StackEntry, p: &Program, targets: Vec<Target>) {
    let req = requirements(
        g,
        p,
        entry.controller,
        Some(entry.object_id),
        entry.chosen_modes.as_deref(),
    );
    entry.target_assignments = build_target_assignments(&req, &targets, 0).unwrap();
    entry.targets = targets;
    g.push_to_stack(entry);
    assert!(
        !validate_stack_entry_targets(g, g.stack.last().unwrap())
            .unwrap()
            .2
    );
}
fn cast(g: &mut GameState, d: &CardDefinition, target: Target, bestow: bool) -> ObjectId {
    let spell = g.create_object_from_definition(d, A, Zone::Stack);
    let mut e = StackEntry::new(spell, A);
    if bestow {
        g.object_mut(spell).unwrap().apply_bestow_cast_overlay();
        e = e.with_casting_method(CastingMethod::Alternative(0));
    }
    g.object_mut(spell).unwrap().ensure_aura_cast_spell_effect();
    let p = g
        .object(spell)
        .unwrap()
        .spell_effect
        .as_deref()
        .unwrap()
        .clone();
    aim(g, e, &p, vec![target]);
    spell
}
fn aura(c: &Case) {
    let mut g = game();
    let bestow = c.scenario == "bestow";
    let vehicle = c.scenario == "vehicle";
    let host = if matches!(c.id, 26786 | 39144 | 45072 | 45975 | 57308 | 72697) {
        let d = CardDefinitionBuilder::new(CardId::new(), "Land")
            .card_types(vec![CardType::Land])
            .build();
        g.create_object_from_definition(&d, A, Zone::Battlefield)
    } else if vehicle {
        let d = CardDefinitionBuilder::new(CardId::new(), "Vehicle")
            .card_types(vec![CardType::Artifact])
            .subtypes(vec![Subtype::Vehicle])
            .power_toughness(PowerToughness::fixed(3, 3))
            .build();
        g.create_object_from_definition(&d, A, Zone::Battlefield)
    } else {
        body(&mut g, if bestow { B } else { A })
    };
    g.tap(host);
    g.create_object_from_definition(&c.def, A, Zone::Library);
    let spell = cast(&mut g, &c.def, Target::Object(host), bestow);
    let key = g.object(spell).unwrap().stable_id;
    for legal in [true, false] {
        let mut t = g.clone();
        if !legal {
            if c.id == 27221 {
                t.untap(host);
            } else {
                shroud(&mut t, host)
            }
        }
        assert_eq!(
            validate_stack_entry_targets(&t, &t.stack[0]).unwrap().2,
            !legal
        );
        resolve(&mut t);
        sba(&mut t);
        let now = t.find_object_by_stable_id(key).unwrap();
        if legal {
            assert!(t.battlefield.contains(&now));
            assert_eq!(t.current_controller(now), Some(A));
            assert_eq!(t.object(now).unwrap().attached_to, Some(Object(host)));
        } else if !bestow {
            assert_eq!(t.object(now).unwrap().zone, Zone::Graveyard);
            trigger(&mut t);
            assert!(t.stack.is_empty(), "no Aura trigger on illegal target");
            assert!(t.player(A).unwrap().hand.is_empty());
        }
        if bestow {
            if legal {
                assert_eq!(t.current_controller(host), Some(B));
                assert!(!t.current_is_creature(now));
                t.move_object_by_effect(host, Zone::Exile).unwrap();
                sba(&mut t);
            }
            assert!(t.battlefield.contains(&now));
            assert!(t.current_is_creature(now));
            assert_eq!(t.current_controller(now), Some(A));
            assert!(!t.current_has_subtype(now, Subtype::Aura));
            assert!(t.object(now).unwrap().attached_to.is_none());
        }
        if legal && vehicle {
            trigger(&mut t);
            assert_eq!(t.stack.len(), 1);
            resolve(&mut t);
            assert_eq!(t.player(A).unwrap().hand.len(), 1);
            let k = match c.name.as_str() {
                "Rune of Speed" => K::Haste,
                "Rune of Mortality" => K::Deathtouch,
                "Rune of Flight" => K::Flying,
                "Rune of Might" => K::Trample,
                _ => K::Lifelink,
            };
            assert!(!t.current_has_static_ability_id(host, k));
            change(
                &mut t,
                host,
                Modification::AddCardTypes(vec![CardType::Creature]),
            );
            assert!(t.current_has_static_ability_id(host, k));
        }
        if legal && c.scenario == "cartouche" {
            for mode in 0..4 {
                let mut x = t.clone();
                if mode & 1 != 0 {
                    x.set_current_controller(now, B).unwrap();
                }
                if mode & 2 != 0 {
                    x.set_current_controller(host, B).unwrap();
                }
                sba(&mut x);
                assert_eq!(x.battlefield.contains(&now), matches!(mode, 0 | 3));
            }
        }
    }
}
fn curse(c: &Case) {
    for p in [A, B] {
        let mut g = game();
        let spell = cast(&mut g, &c.def, Target::Player(p), false);
        let stable = g.object(spell).unwrap().stable_id;
        resolve(&mut g);
        let aura = g.find_object_by_stable_id(stable).unwrap();
        assert_eq!(g.object(aura).unwrap().attached_to, Some(Player(p)));
        assert!(g.current_has_subtype(aura, Subtype::Curse));
        let coffin = fixture("The Stasis Coffin");
        let src = g.create_object_from_definition(&coffin, p, Zone::Exile);
        g.push_to_stack(StackEntry::ability(src, p, ability(&coffin, 0)));
        resolve(&mut g);
        sba(&mut g);
        assert_eq!(
            g.object(g.find_object_by_stable_id(stable).unwrap())
                .unwrap()
                .zone,
            Zone::Graveyard
        );
    }
}

fn equipment(c: &Case) {
    for with in [true, false] {
        let mut g = game();
        g.turn.active_player = B;
        g.turn.priority_player = Some(B);
        let host = with.then(|| body(&mut g, A));
        if let Some(x) = host {
            g.tap(x);
        }
        let card = g.create_object_from_definition(&c.def, A, Zone::Hand);
        let equip = g.move_object_by_effect(card, Zone::Battlefield).unwrap();
        trigger(&mut g);
        assert!(g.object(equip).unwrap().attached_to.is_none());
        if let Some(x) = host {
            assert!(
                g.stack
                    .iter()
                    .any(|e| e.object_id == equip && e.targets == [Target::Object(x)])
            );
            let mut bad = g.clone();
            shroud(&mut bad, x);
            while !bad.stack.is_empty() {
                resolve(&mut bad);
            }
            assert!(bad.battlefield.contains(&equip));
            assert!(bad.object(equip).unwrap().attached_to.is_none());
            assert!(bad.is_tapped(x));
            while !g.stack.is_empty() {
                resolve(&mut g);
            }
            assert_eq!(g.object(equip).unwrap().attached_to, Some(Object(x)));
            if c.name == "Galadhrim Bow" {
                assert!(!g.is_tapped(x))
            }
            assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
        } else {
            while !g.stack.is_empty() {
                resolve(&mut g);
            }
            assert!(g.battlefield.contains(&equip));
            assert!(g.object(equip).unwrap().attached_to.is_none());
        }
    }
}
fn tribal(c: &Case) {
    let mut g = game();
    let equip = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    for p in [B, A] {
        let d = CardDefinitionBuilder::new(CardId::new(), "Tribal")
            .card_types(vec![CardType::Creature])
            .subtypes(vec![
                Subtype::Rogue,
                Subtype::Wizard,
                Subtype::Soldier,
                Subtype::Warrior,
                Subtype::Shaman,
            ])
            .power_toughness(PowerToughness::fixed(3, 8))
            .shroud()
            .build();
        let id = g.create_object_from_definition(&d, p, Zone::Hand);
        let host = g.move_object_by_effect(id, Zone::Battlefield).unwrap();
        trigger(&mut g);
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].controller, A);
        assert!(g.stack[0].targets.is_empty());
        resolve(&mut g);
        assert_eq!(g.object(equip).unwrap().attached_to, Some(Object(host)));
        assert_eq!(g.current_controller(host), Some(p));
        assert_eq!(g.current_controller(equip), Some(A));
    }
}
struct Equip {
    source: ObjectId,
    index: usize,
    target: ObjectId,
    chosen: bool,
}
impl DecisionMaker for Equip {
    fn decide_priority(&mut self, _: &GameState, ctx: &PriorityContext) -> LegalAction {
        if ctx.player == A && !self.chosen {
            self.chosen = true;
            return ctx.actions.iter().find(|a|matches!(a,LegalAction::ActivateAbility{source,ability_index} if *source==self.source&&*ability_index==self.index)).expect("legal equip").clone();
        }
        LegalAction::PassPriority
    }
    fn decide_targets(&mut self, _: &GameState, _: &TargetsContext) -> Vec<Target> {
        vec![Target::Object(self.target)]
    }
}
fn movement(c: &Case) {
    let mut g = game();
    let gear = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let old = creature(&mut g, "Old", 2, 5);
    assert!(g.attach_object_to_target(gear, Object(old)));
    if c.id == 28242 {
        let index = c
            .def
            .abilities
            .iter()
            .rposition(|a| matches!(a.kind, AbilityKind::Activated(_)))
            .unwrap();
        for _ in 0..2 {
            g.turn.priority_player = Some(A);
            let mut dm = Equip {
                source: gear,
                index,
                target: old,
                chosen: false,
            };
            ironsmith::game_loop::run_priority_loop_with(&mut g, &mut TriggerQueue::new(), &mut dm)
                .unwrap()
                .expect_complete();
            assert!(dm.chosen);
            assert_eq!(g.object(gear).unwrap().attached_to, Some(Object(old)));
            assert!(g.battlefield.contains(&old));
            assert!(g.stack.is_empty());
        }
        return;
    }
    let new = creature(&mut g, "New", 2, 5);
    for route in ["same", "move", "leave", "type", "host", "theft", "gone"] {
        let mut t = g.clone();
        match route {
            "same" | "move" | "theft" => {
                assert!(t.attach_object_to_target(
                    gear,
                    Object(if route == "same" { old } else { new })
                ));
            }
            "leave" => {
                t.move_object_by_effect(gear, Zone::Exile).unwrap();
            }
            "type" => change(
                &mut t,
                gear,
                Modification::RemoveSubtypes(vec![Subtype::Equipment]),
            ),
            "host" => change(
                &mut t,
                old,
                Modification::SetCardTypes(vec![CardType::Artifact]),
            ),
            _ => {
                t.move_object_by_effect(old, Zone::Exile).unwrap();
            }
        }
        sba(&mut t);
        trigger(&mut t);
        if route == "same" {
            assert!(t.stack.is_empty());
            assert_eq!(t.object(gear).unwrap().attached_to, Some(Object(old)));
            continue;
        }
        assert_eq!(t.stack.len(), 1, "unattached by {route}");
        if route == "theft" {
            t.set_current_controller(old, B).unwrap();
        }
        resolve(&mut t);
        let remains = route == "theft" && c.name != "Captain's Hook";
        assert_eq!(t.battlefield.contains(&old), remains, "{route}");
        if t.battlefield.contains(&gear) {
            assert_eq!(
                t.object(gear).unwrap().attached_to,
                if matches!(route, "move" | "theft") {
                    Some(Object(new))
                } else {
                    None
                }
            );
        }
    }
}
fn retarget(c: &Case) {
    let mut base = game();
    let aura = c.id == 4274;
    let old = creature(&mut base, "Old", 2, 3);
    let new = creature(&mut base, "New", 3, 4);
    let item = base.create_object_from_definition(
        &fixture(if aura { "Pacifism" } else { "Bonesplitter" }),
        A,
        Zone::Battlefield,
    );
    assert!(base.attach_object_to_target(item, Object(old)));
    let src = base.create_object_from_definition(
        &c.def,
        A,
        if aura { Zone::Stack } else { Zone::Battlefield },
    );
    let p = if aura {
        c.def.spell_effect.clone().unwrap()
    } else {
        ability(&c.def, usize::from(c.id == 12157))
    };
    let entry = if aura {
        StackEntry::new(src, A)
    } else {
        StackEntry::ability(src, A, p.clone())
    };
    base.create_object_from_definition(&c.def, A, Zone::Library);
    aim(
        &mut base,
        entry,
        &p,
        vec![Target::Object(item), Target::Object(new)],
    );
    for mask in 0..4 {
        let mut g = base.clone();
        for (id, bit) in [(item, 1), (new, 2)] {
            if mask & bit != 0 {
                if c.id == 8301 {
                    g.set_current_controller(id, B).unwrap();
                } else {
                    shroud(&mut g, id)
                }
            }
        }
        resolve(&mut g);
        assert_eq!(
            g.object(item).unwrap().attached_to,
            Some(Object(if mask == 0 { new } else { old }))
        );
        assert_eq!(
            g.player(A).unwrap().hand.len(),
            usize::from(aura && mask != 3)
        );
    }
}
fn modified(c: &Case) {
    for p in [A, B] {
        let mut g = game();
        let host = body(&mut g, p);
        let prior = if c.id == 15650 {
            let old = g.create_object_from_definition(&fixture("Pacifism"), p, Zone::Battlefield);
            assert!(g.attach_object_to_target(old, Object(host)));
            Some(old)
        } else {
            g.add_counters(host, CounterType::PlusOnePlusOne, 1);
            None
        };
        let aura = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        assert!(g.attach_object_to_target(aura, Object(host)));
        sba(&mut g);
        assert!(g.battlefield.contains(&aura));
        if let Some(old) = prior {
            g.move_object_by_effect(old, Zone::Exile).unwrap();
        } else {
            g.remove_counters(host, CounterType::PlusOnePlusOne, 1, None, None)
                .unwrap();
        }
        sba(&mut g);
        assert_eq!(g.battlefield.contains(&aura), p == A && prior.is_none());
    }
}
fn late(c: &Case) {
    let mut g = game();
    let d = CardDefinitionBuilder::new(CardId::new(), "Flying")
        .card_types(vec![CardType::Creature])
        .flying()
        .power_toughness(PowerToughness::fixed(6, 12))
        .build();
    let host = g.create_object_from_definition(&d, A, Zone::Battlefield);
    if let Some(v) = c.scenario.strip_prefix("damage:") {
        let n = v.parse::<i32>().unwrap();
        g.push_to_stack(StackEntry::ability(
            host,
            A,
            vec![Effect::deal_damage(n, ChooseSpec::SpecificObject(host))],
        ));
        resolve(&mut g);
        sba(&mut g);
        assert!(g.battlefield.contains(&host));
    }
    let aura = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    assert!(g.attach_object_to_target(aura, Object(host)));
    g.refresh_continuous_state().unwrap();
    if c.scenario == "later" {
        assert!(!g.current_has_static_ability_id(host, K::Flying));
        change(
            &mut g,
            host,
            Modification::AddAbility(StaticAbility::flying()),
        );
        assert!(g.current_has_static_ability_id(host, K::Flying));
    } else {
        sba(&mut g);
        assert!(!g.battlefield.contains(&host));
    }
}
fn exile(c: &Case) {
    for legal in [false, true] {
        let mut g = game();
        let old = body(&mut g, B);
        let aura = g.create_object_from_definition(
            &fixture(if c.id == 19223 {
                "Mind Control"
            } else {
                "Pacifism"
            }),
            B,
            Zone::Battlefield,
        );
        let key = g.object(aura).unwrap().stable_id;
        assert!(g.attach_object_to_target(aura, Object(old)));
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let helper = if c.id == 10617 {
            let host = creature(&mut g, "Custodian", 2, 3);
            assert!(g.attach_object_to_target(src, Object(host)));
            Some(host)
        } else {
            None
        };
        let p = ability(&c.def, 0);
        aim(
            &mut g,
            StackEntry::ability(src, A, p.clone()),
            &p,
            vec![Target::Object(aura)],
        );
        resolve(&mut g);
        let exiled = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(g.object(exiled).unwrap().zone, Zone::Exile);
        g.move_object_by_effect(old, Zone::Graveyard).unwrap();
        if let Some(h) = helper {
            g.move_object_by_effect(h, Zone::Graveyard).unwrap();
        }
        let replacement = if legal {
            let id = creature(&mut g, "Replacement", 2, 4);
            shroud(&mut g, id);
            Some(id)
        } else {
            None
        };
        let source = g.new_object_id();
        g.push_to_stack(StackEntry::ability(
            source,
            A,
            vec![Effect::exile(ChooseSpec::SpecificObject(src))],
        ));
        resolve(&mut g);
        // SelectFirst opts out of player choices, so duration-end returns can
        // still be queued when resolution ends. Let the owner choose a host.
        struct OwnerChoice;
        impl ironsmith::DecisionMaker for OwnerChoice {
            fn answers_player_choices(&self) -> bool {
                true
            }
        }
        ironsmith::game_loop::drain_pending_trigger_events_with_dm(
            &mut g,
            &mut TriggerQueue::new(),
            &mut OwnerChoice,
        )
        .unwrap();
        sba(&mut g);
        assert!(!g.battlefield.contains(&src));
        let now = g.find_object_by_stable_id(key).unwrap();
        if legal {
            assert_eq!(g.object(now).unwrap().attached_to, replacement.map(Object));
            assert_eq!(g.current_controller(now), Some(B));
        } else {
            assert_eq!(now, exiled);
            assert_eq!(g.object(now).unwrap().zone, Zone::Exile);
        }
    }
}
fn returned(c: &Case) {
    let genesis = c.name == "Genesis Ultimatum";
    let flicker = c.id == 24414;
    for legal in [true, false] {
        if flicker && !legal {
            continue;
        }
        let mut g = game();
        let zone = if genesis {
            Zone::Library
        } else if flicker {
            Zone::Battlefield
        } else {
            Zone::Graveyard
        };
        let host = if legal {
            let h = body(&mut g, B);
            shroud(&mut g, h);
            Some(h)
        } else {
            None
        };
        let aura = g.create_object_from_definition(&fixture("Pacifism"), A, zone);
        let key = g.object(aura).unwrap().stable_id;
        if flicker {
            assert!(g.attach_object_to_target(aura, Object(host.unwrap())));
        }
        let coming = if genesis || c.name == "Eerie Ultimatum" {
            let d = CardDefinitionBuilder::new(CardId::new(), "Arriving")
                .card_types(vec![CardType::Creature])
                .power_toughness(PowerToughness::fixed(2, 3))
                .build();
            let h = g.create_object_from_definition(&d, A, zone);
            Some(g.object(h).unwrap().stable_id)
        } else {
            None
        };
        if genesis {
            for _ in 0..3 {
                g.create_object_from_definition(&c.def, A, Zone::Library);
            }
        }
        let d = if c.id == 19604 { &c.faces[1] } else { &c.def };
        let ab = matches!(c.id, 3241 | 8835 | 9344);
        let src = g.create_object_from_definition(
            d,
            A,
            if !ab {
                Zone::Stack
            } else if c.id == 3241 {
                Zone::Graveyard
            } else {
                Zone::Battlefield
            },
        );
        let p = if ab {
            ability(d, if c.id == 9344 { 2 } else { 0 })
        } else {
            d.spell_effect.clone().unwrap()
        };
        let mut entry = if ab {
            StackEntry::ability(src, A, p.clone())
        } else {
            StackEntry::new(src, A)
        };
        if matches!(c.id, 8835 | 54206) {
            entry = entry.with_chosen_modes(Some(vec![usize::from(c.id == 54206)]))
        }
        if matches!(c.id, 3241 | 8835 | 24414 | 54206) {
            aim(&mut g, entry, &p, vec![Target::Object(aura)]);
        } else {
            g.push_to_stack(entry);
        }
        if c.id == 8835 {
            // The Outcast leaves while its trigger waits.
            g.move_object_by_effect(src, Zone::Exile).unwrap();
        }
        resolve(&mut g);
        let now = g.find_object_by_stable_id(key).unwrap();
        if legal {
            assert_eq!(g.object(now).unwrap().zone, Zone::Battlefield);
            assert_eq!(g.object(now).unwrap().attached_to, host.map(Object));
        } else {
            assert_eq!(
                g.object(now).unwrap().zone,
                if genesis { Zone::Hand } else { Zone::Graveyard }
            );
        }
        if let Some(k) = coming {
            assert!(
                g.battlefield
                    .contains(&g.find_object_by_stable_id(k).unwrap())
            );
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "illegal" | "bestow" | "vehicle" | "cartouche" => aura(c),
        "equipment" => equipment(c),
        "tribal" => tribal(c),
        "move" => movement(c),
        "curse" => curse(c),
        "modified" => modified(c),
        "retarget" => retarget(c),
        "exile" => exile(c),
        "return" => returned(c),
        "later" => late(c),
        s if s.starts_with("damage:") => late(c),
        _ => unreachable!(),
    }
}
