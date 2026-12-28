//! Attachment, token entry timing and destruction replacements.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo, ChooseSpec, CombatState, Comparison, DecisionMaker,
    Effect, EffectContext, EffectExecutor, LegalAction, ManaCost, ManaSymbol, ObjectFilter,
    StackEntry, Step, Subtype, Target, TriggerQueue, Until,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{PriorityContext, TargetsContext},
    effects::{AttachToEffect, DealDamageEffect, DestroyEffect, permanents::ReconfigureEffect},
    events::{CauseType, ZoneChangeEvent},
    game_loop::{
        resolve_stack_entry_with, run_priority_loop_with, try_drain_pending_trigger_events,
    },
    object::{AttachmentTarget::Object, ObjectKind},
    rules::state_based::apply_state_based_actions_with,
    triggers::Trigger,
};
fn fixture(name: &str, route: &str) -> CardDefinition {
    super::subject(&serde_json::json!({"route":route,"faces":[name]})).remove(0)
}
thread_local! {
    static DOUBLE:CardDefinition=fixture("Doubling Season","doubling-season");
    static SHIKARI:CardDefinition=fixture("Leonin Shikari","leonin-shikari");
    static HUSK:CardDefinition=fixture("Flayer Husk","flayer-husk");
    static UMBRA:CardDefinition=fixture("Hyena Umbra","hyena-umbra");
    static AURA:CardDefinition=fixture("Holy Strength","holy-strength");
}
fn resolve(g: &mut GameState, e: StackEntry) {
    g.push_to_stack(e);
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn sba(g: &mut GameState) {
    for _ in 0..6 {
        if !apply_state_based_actions_with(g, &mut First).unwrap() {
            return;
        }
    }
    panic!("state-based actions did not stabilize")
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
fn destroy(g: &mut GameState, id: ObjectId, source: ObjectId) {
    DestroyEffect::with_spec(ChooseSpec::SpecificObject(id))
        .execute(g, &mut EffectContext::new_default(source, A))
        .unwrap();
}
fn drain(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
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
fn move_equipment(c: &Case, g: &mut GameState, id: ObjectId) -> ObjectId {
    let target = creature(g, "New wielder", 3, 4);
    let index = c
        .def
        .abilities
        .iter()
        .rposition(|a| matches!(&a.kind, AbilityKind::Activated(_)))
        .unwrap();
    let pool = &mut g.player_mut(A).unwrap().mana_pool;
    pool.add(ManaSymbol::Colorless, 6);
    match c.name.as_str() {
        "Bladehold War-Whip" => {
            pool.add(ManaSymbol::Red, 1);
            pool.add(ManaSymbol::White, 1);
        }
        "Colossal Dreadmask" | "Sylvok Battle-Chair" => pool.add(ManaSymbol::Green, 2),
        "Dragonwing Glider" | "Hexgold Halberd" | "Hexplate Wallbreaker" | "Vulshok Splitter" => {
            pool.add(ManaSymbol::Red, 2)
        }
        "Glimmer Lens" | "Goldwarden's Helm" | "Hexgold Hoverwings" | "Kemba's Banner"
        | "Mandibular Kite" | "Mirran Bardiche" => pool.add(ManaSymbol::White, 1),
        "Lashwrithe" => pool.add(ManaSymbol::Black, 2),
        _ => (),
    };
    let mut dm = Equip {
        source: id,
        index,
        target,
        chosen: false,
    };
    run_priority_loop_with(g, &mut TriggerQueue::new(), &mut dm)
        .unwrap()
        .expect_complete();
    assert!(dm.chosen);
    assert_eq!(g.object(id).unwrap().attached_to, Some(Object(target)));
    target
}
fn support_germ(c: &Case, g: &mut GameState) {
    match c.name.as_str() {
        "Lashwrithe" => {
            let swamp = CardDefinitionBuilder::new(CardId::new(), "Swamp")
                .card_types(vec![CardType::Land])
                .subtypes(vec![Subtype::Swamp])
                .build();
            g.create_object_from_definition(&swamp, A, Zone::Battlefield);
        }
        "Bonehoard" | "Tangleweave Armor" => {
            let d = CardDefinitionBuilder::new(CardId::new(), "Captain")
                .card_types(vec![CardType::Creature])
                .supertypes(vec![ironsmith::Supertype::Legendary])
                .mana_cost(ManaCost::from_symbols(vec![ManaSymbol::Generic(3)]))
                .power_toughness(PowerToughness::fixed(2, 2))
                .build();
            if c.name == "Bonehoard" {
                g.create_object_from_definition(&d, A, Zone::Graveyard);
            } else {
                let id = g.create_object_from_definition(&d, A, Zone::Command);
                g.set_as_commander(id, A);
                assert!(g.is_commander(id) && g.command_zone.contains(&id));
                assert_eq!(
                    ironsmith::UnifiedObjectSnapshot::from_object_id(g, id)
                        .unwrap()
                        .mana_value(),
                    3
                );
            }
        }
        _ => (),
    }
}
fn token(c: &Case, kind: &str, key: &str) {
    let (sub, power) = match kind {
        "hero" => (Subtype::Hero, 1),
        "rebel" => (Subtype::Rebel, 2),
        "germ" => (Subtype::Germ, 0),
        _ => unreachable!(),
    };
    let mut g = game();
    support_germ(c, &mut g);
    if key == "double" {
        DOUBLE.with(|d| g.create_object_from_definition(d, A, Zone::Battlefield));
    }
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let observe = |g: &mut GameState, n| {
        let d = CardDefinitionBuilder::new(CardId::new(), "Entry witness")
            .card_types(vec![CardType::Enchantment])
            .with_trigger(
                Trigger::enters_battlefield(
                    ObjectFilter::creature()
                        .with_power(Comparison::Equal(n))
                        .with_toughness(Comparison::Equal(n)),
                    None,
                ),
                vec![Effect::gain_life(1)],
            )
            .build();
        g.create_object_from_definition(&d, A, Zone::Battlefield)
    };
    let yes = observe(&mut g, power);
    let no = observe(&mut g, power + 1);
    // All three keywords are the printed first triggered ability.
    let trigger = c
        .def
        .abilities
        .iter()
        .find_map(|a| match &a.kind {
            AbilityKind::Triggered(x) => Some(x.effects.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(g.object(id).unwrap().attached_to, None);
    resolve(&mut g, StackEntry::ability(id, A, trigger));
    let tokens: Vec<_> = g
        .battlefield
        .iter()
        .copied()
        .filter(|&x| {
            g.object(x).unwrap().kind == ObjectKind::Token && g.current_has_subtype(x, sub)
        })
        .collect();
    assert_eq!(tokens.len(), if key == "double" { 2 } else { 1 });
    let attached: Vec<_> = tokens
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().attachments.contains(&id))
        .collect();
    assert_eq!(attached.len(), 1);
    let host = attached[0];
    assert_eq!(g.object(id).unwrap().attached_to, Some(Object(host)));
    if c.name == "Tangleweave Armor" {
        assert_eq!(
            g.calculated_toughness(host),
            Some(3),
            "commander mana value bonus"
        );
    }
    let q = drain(&mut g);
    if key == "entry" {
        assert_eq!(
            q.entries.iter().filter(|t| t.source == yes).count(),
            1,
            "entry size"
        );
        assert!(!q.entries.iter().any(|t| t.source == no));
    }
    sba(&mut g);
    assert!(g.battlefield.contains(&host));
    if key == "double" {
        let spare = *tokens.iter().find(|&&x| x != host).unwrap();
        assert_eq!(g.battlefield.contains(&spare), kind != "germ");
        if kind == "germ" {
            assert!(g.object(spare).is_none());
        }
    }
    if key == "move" || (key == "destroy" && kind == "rebel") {
        let mut trial = g.clone();
        move_equipment(c, &mut trial, id);
        sba(&mut trial);
        assert_eq!(trial.battlefield.contains(&host), kind != "germ");
        if kind == "germ" {
            assert!(trial.object(host).is_none());
        } else {
            assert!(!trial.object(host).unwrap().attachments.contains(&id));
        }
    }
    if key == "destroy" {
        destroy(&mut g, host, yes);
        sba(&mut g);
        assert!(!g.battlefield.contains(&host));
        assert!(g.battlefield.contains(&id));
        assert_eq!(g.object(id).unwrap().attached_to, None);
    }
}
fn reconfigure(c: &Case, key: &str) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let host = creature(&mut g, "Host", 2, 3);
    assert!(g.current_is_creature(id));
    if key == "timing" {
        let equip = HUSK.with(|d| g.create_object_from_definition(d, A, Zone::Battlefield));
        g.player_mut(A)
            .unwrap()
            .mana_pool
            .add(ManaSymbol::Colorless, 6);
        let pool = &mut g.player_mut(A).unwrap().mana_pool;
        match c.name.as_str() {
            "Blade of the Oni" => pool.add(ManaSymbol::Black, 2),
            "Rabbit Battery" => pool.add(ManaSymbol::Red, 1),
            "The Reality Chip" => pool.add(ManaSymbol::Blue, 1),
            _ => (),
        }
        let indices: Vec<_> = c
            .def
            .abilities
            .iter()
            .enumerate()
            .filter_map(|(i, a)| {
                let AbilityKind::Activated(x) = &a.kind else {
                    return None;
                };
                x.effects
                    .flattened_default_effects()
                    .iter()
                    .any(|e| e.downcast_ref::<ReconfigureEffect>().is_some())
                    .then_some(i)
            })
            .collect();
        assert_eq!(indices.len(), 2);
        let available = |g: &GameState, card: ObjectId| {
            ironsmith::compute_legal_actions(g,A).unwrap().iter().any(|a|
         matches!(a,LegalAction::ActivateAbility{source,ability_index} if *source==card && (card==equip || indices.contains(ability_index))))
        };
        assert!(available(&g, id) && available(&g, equip));
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::BeginCombat);
        assert!(!available(&g, id) && !available(&g, equip));
        SHIKARI.with(|d| g.create_object_from_definition(d, A, Zone::Battlefield));
        assert!(
            available(&g, equip),
            "Leonin Shikari allows equip in combat"
        );
        assert!(!available(&g, id), "reconfigure remains sorcery speed");
        return;
    }
    AttachToEffect::new(ChooseSpec::SpecificObject(host))
        .execute(&mut g, &mut EffectContext::new_default(id, A))
        .unwrap();
    g.refresh_continuous_state().unwrap();
    assert_eq!(g.object(id).unwrap().attached_to, Some(Object(host)));
    assert!(!g.current_is_creature(id));
    if key == "lose" {
        change(&mut g, id, Modification::RemoveAllAbilities);
        assert!(g.current_abilities(id).unwrap().is_empty());
        sba(&mut g);
        assert!(!g.current_is_creature(id));
        assert_eq!(g.object(id).unwrap().attached_to, Some(Object(host)));
        assert!(g.detach_object_from_current_target(id));
    } else {
        // A later layer-four animation wins over the timestamp of attachment.
        change(
            &mut g,
            id,
            Modification::AddCardTypes(vec![CardType::Creature]),
        );
        assert!(
            g.current_is_creature(id),
            "later animation makes Equipment a creature"
        );
        sba(&mut g);
    }
    g.refresh_continuous_state().unwrap();
    assert!(g.current_is_creature(id));
    assert_eq!(g.object(id).unwrap().attached_to, None);
    assert!(!g.object(host).unwrap().attachments.contains(&id));
}

fn enchant(c: &Case, g: &mut GameState, host: ObjectId, key: &str) -> ObjectId {
    let aura = match c.name.as_str() {
        "Estrid, the Masked" => {
            let estrid = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            let effects = c
                .def
                .abilities
                .iter()
                .filter_map(|a| match &a.kind {
                    AbilityKind::Activated(x) => Some(x.effects.clone()),
                    _ => None,
                })
                .nth(1)
                .unwrap();
            let before = g.battlefield.clone();
            resolve(
                g,
                StackEntry::ability(estrid, A, effects).with_targets(vec![Target::Object(host)]),
            );
            *g.battlefield
                .iter()
                .find(|&&x| !before.contains(&x) && g.current_has_subtype(x, Subtype::Aura))
                .expect("Mask created")
        }
        "Umbra Mystic" => {
            let controller = if key == "control" && g.current_controller(host) == Some(B) {
                A
            } else {
                B
            };
            let aura = if key == "redundant" {
                UMBRA.with(|d| g.create_object_from_definition(d, controller, Zone::Battlefield))
            } else {
                AURA.with(|d| g.create_object_from_definition(d, controller, Zone::Battlefield))
            };
            assert!(g.attach_object_to_target(aura, Object(host)));
            aura
        }
        _ => {
            let aura = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            assert!(g.attach_object_to_target(aura, Object(host)));
            aura
        }
    };
    g.refresh_continuous_state().unwrap();
    assert_eq!(g.object(aura).unwrap().attached_to, Some(Object(host)));
    aura
}
fn armor(c: &Case, key: &str, alternate: bool) {
    let mut g = game();
    let def = CardDefinitionBuilder::new(CardId::new(), "Armored")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(4, 4));
    let d = if key == "indestructible" {
        def.indestructible()
    } else {
        def
    }
    .build();
    let host = g.create_object_from_definition(
        &d,
        if key == "control" && alternate { B } else { A },
        Zone::Battlefield,
    );
    g.add_counters(host, CounterType::PlusOnePlusOne, 1)
        .unwrap();
    if c.name == "Umbra Mystic" {
        g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    }
    let aura = enchant(c, &mut g, host, key);
    let watcher = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Artifact])
        .with_trigger(
            Trigger::put_into_graveyard(ObjectFilter::enchantment().with_subtype(Subtype::Aura)),
            vec![Effect::gain_life(1)],
        )
        .build();
    let witness = g.create_object_from_definition(&watcher, A, Zone::Battlefield);
    let src = CardDefinitionBuilder::new(CardId::new(), "Venom")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(4, 4));
    let src = if key == "both_sbas" {
        src.deathtouch()
    } else {
        src
    }
    .build();
    let source = g.create_object_from_definition(&src, A, Zone::Battlefield);
    let tough = g.calculated_toughness(host).unwrap();
    assert!(tough > 1);
    match key {
        "chain" | "multiple" => {
            let second = enchant(c, &mut g, if key == "chain" { aura } else { host }, key);
            g.mark_damage(host, 1);
            destroy(
                &mut g,
                if key == "chain" && alternate {
                    aura
                } else {
                    host
                },
                source,
            );
            assert!(g.battlefield.contains(&host));
            assert_ne!(
                g.battlefield.contains(&aura),
                g.battlefield.contains(&second)
            );
            if key == "chain" {
                assert!(g.battlefield.contains(&aura));
            }
            if key != "chain" || !alternate {
                assert_eq!(g.damage_on(host), 0);
            }
            return;
        }
        "sacrifice" => {
            if alternate {
                change(
                    &mut g,
                    host,
                    Modification::ModifyPowerToughness {
                        power: 0,
                        toughness: -tough,
                    },
                );
                sba(&mut g);
            } else {
                resolve(
                    &mut g,
                    StackEntry::ability(host, A, vec![Effect::sacrifice_source()]),
                );
                assert!(g.battlefield.contains(&aura));
            }
            assert!(!g.battlefield.contains(&host));
            return;
        }
        "indestructible" => {
            destroy(&mut g, host, source);
            assert!(g.battlefield.contains(&aura));
            g.mark_damage(host, tough as u32);
            sba(&mut g);
            assert!(g.battlefield.contains(&host) && g.battlefield.contains(&aura));
            assert_eq!(g.damage_on(host), tough as u32);
            return;
        }
        "simultaneous" => {
            g.mark_damage(host, 1);
            // All permanents are part of a single destruction event.
            let filter = ObjectFilter::permanent();
            resolve(
                &mut g,
                StackEntry::ability(source, A, vec![Effect::destroy_all(filter)]),
            );
        }
        "both_sbas" | "cause" | "lethal" if alternate || key == "both_sbas" => {
            resolve(
                &mut g,
                StackEntry::ability(
                    source,
                    A,
                    vec![Effect::new(DealDamageEffect::new(
                        tough,
                        ChooseSpec::SpecificObject(host),
                    ))],
                ),
            );
            assert_eq!(g.damage_on(host), tough as u32);
            if key == "both_sbas" {
                assert!(g.has_deathtouch_damage_since_sba(host));
                // Only the game loop clears the deathtouch mark between SBA
                // checks. Repeating the single-pass helper incorrectly
                // destroys the survivor a second time after armor is gone.
                ironsmith::game_loop::check_and_apply_sbas_with(
                    &mut g,
                    &mut TriggerQueue::new(),
                    &mut First,
                )
                .unwrap();
                assert!(!g.has_deathtouch_damage_since_sba(host));
            } else {
                sba(&mut g);
            }
        }
        _ => {
            if key == "combat" {
                let mut combat = CombatState::default();
                combat.attackers.push(AttackerInfo {
                    creature: host,
                    target: AttackTarget::Player(B),
                });
                g.combat = Some(combat);
                g.effect_store.cant_effects.cant_be_regenerated.insert(host);
                assert!(!g.can_be_regenerated(host));
            }
            g.mark_damage(host, 1);
            resolve(
                &mut g,
                StackEntry::ability(
                    source,
                    A,
                    vec![Effect::new(DestroyEffect::with_spec(
                        ChooseSpec::SpecificObject(host),
                    ))],
                ),
            );
            if key == "control" && alternate {
                assert!(!g.battlefield.contains(&host));
                assert!(g.battlefield.contains(&aura));
                return;
            }
            if key == "combat" {
                assert!(!g.is_tapped(host));
                assert_eq!(g.regenerated_this_turn_count(host), 0);
                assert!(
                    g.combat
                        .as_ref()
                        .unwrap()
                        .attackers
                        .iter()
                        .any(|x| x.creature == host)
                );
            }
        }
    }
    assert!(
        g.battlefield.contains(&host),
        "protected permanent survives"
    );
    assert!(!g.battlefield.contains(&aura), "armor consumed");
    assert_eq!(g.damage_on(host), 0);
    if key == "cause" {
        let q = drain(&mut g);
        let event = q
            .entries
            .iter()
            .filter(|t| t.source == witness)
            .filter_map(|t| t.triggering_event.downcast::<ZoneChangeEvent>())
            .find(|e| e.objects.contains(&aura))
            .expect("Aura graveyard event");
        if alternate {
            assert_eq!(event.cause.cause_type, CauseType::StateBasedAction);
            assert_ne!(event.cause.source, Some(source));
        } else {
            assert_eq!(event.cause.cause_type, CauseType::Effect);
            assert_eq!(event.cause.source, Some(source));
        }
    }
}
pub(super) fn run(c: &Case) {
    let (kind, key) = c.scenario.split_once(':').unwrap();
    match kind {
        "armor" => {
            armor(c, key, false);
            if matches!(key, "cause" | "lethal" | "control" | "chain" | "sacrifice") {
                armor(c, key, true);
            }
        }
        "reconfigure" => reconfigure(c, key),
        _ => token(c, kind, key),
    }
}
