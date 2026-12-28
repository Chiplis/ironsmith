//! Resolve each printed copying instruction against known donors. Activated
//! abilities start after payment. Triggered entries use a real ETB event for
//! Renegade Doppelganger and Infinite Reflection.
use super::*;
use ironsmith::{
    AbilityKind, ColorSet, DecisionMaker, StackEntry, Subtype, Target, TriggerQueue,
    UnifiedObjectSnapshot,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectObjectsContext, SelectOptionsContext},
    game_loop::{resolve_stack_entry_with, try_drain_pending_trigger_events},
    object::{AttachmentTarget, ObjectKind},
    rules::state_based::apply_state_based_actions_with,
    turn::execute_cleanup_step,
};
struct Pick(ObjectId, bool);
impl DecisionMaker for Pick {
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
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        if !self.1 && c.min == 0 {
            return vec![];
        }
        assert!(c.candidates.iter().any(|o| o.legal && o.id == self.0));
        vec![self.0]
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
fn resolve(g: &mut GameState, id: ObjectId, yes: bool) {
    resolve_stack_entry_with(g, &mut Pick(id, yes))
        .unwrap()
        .expect_complete();
}
fn spell(g: &mut GameState, d: &CardDefinition, targets: &[ObjectId]) -> StackEntry {
    let mut e = StackEntry::new(g.create_object_from_definition(d, A, Zone::Stack), A);
    e.targets = targets.iter().copied().map(Target::Object).collect();
    e
}
fn growth(g: &mut GameState, id: ObjectId) {
    let e = spell(g, &card("Giant Growth"), &[id]);
    g.push_to_stack(e);
    resolve(g, id, true);
}
// Resolve actual entries so the trigger matcher sees event-time snapshots and
// the attached creature on Infinite Reflection. A bare event omits both.
fn permanent_spell(
    g: &mut GameState,
    d: &CardDefinition,
    targets: &[ObjectId],
    pick: ObjectId,
) -> ObjectId {
    let e = spell(g, d, targets);
    let stable = g.object(e.object_id).unwrap().stable_id;
    g.push_to_stack(e);
    resolve(g, pick, true);
    let entered = g.find_object_by_stable_id(stable).unwrap();
    assert!(g.battlefield.contains(&entered));
    entered
}
fn etb(g: &mut GameState, source: ObjectId) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|entry| entry.source == source);
    assert_eq!(q.entries.len(), 1, "actual copy trigger");
    ironsmith::put_triggers_on_stack(g, &mut q).unwrap();
}
fn ability(g: &GameState, src: ObjectId, activated: bool) -> StackEntry {
    let (i, p) = g
        .current_abilities(src)
        .unwrap()
        .iter()
        .enumerate()
        .find_map(|(i, a)| match &a.kind {
            AbilityKind::Activated(t) if activated && !t.is_mana_ability() => {
                Some((i, t.effects.clone()))
            }
            AbilityKind::Triggered(t) if !activated => Some((i, t.effects.clone())),
            _ => None,
        })
        .expect("copy ability");
    StackEntry::ability(src, A, p).with_ability_index(i)
}
fn count(g: &GameState, id: ObjectId, activated: bool) -> usize {
    g.current_abilities(id)
        .unwrap()
        .iter()
        .filter(|a| match &a.kind {
            AbilityKind::Activated(_) => activated,
            AbilityKind::Triggered(_) => !activated,
            _ => false,
        })
        .count()
}
fn mana(g: &GameState, id: ObjectId) -> u32 {
    UnifiedObjectSnapshot::from_object_with_calculated_characteristics(g.object(id).unwrap(), g)
        .mana_value()
}
fn stats(g: &GameState, id: ObjectId, p: i32, t: i32) {
    assert_eq!(
        (g.current_power(id), g.current_toughness(id)),
        (Some(p), Some(t))
    );
}
fn face(g: &GameState, id: ObjectId, blue: bool, vol: bool) {
    assert!(!g.is_face_down(id));
    assert_eq!(mana(g, id), 0);
    // Mirror the rules engine's name_is_nameless predicate. The display
    // label is a sentinel even when the copying permanent itself is face up.
    let name = g.current_name(id).unwrap();
    assert!(
        name.trim().is_empty() || name == ironsmith::object::FACE_DOWN_DISPLAY_NAME,
        "{name}"
    );
    assert_eq!(
        g.current_colors(id),
        Some(if blue {
            ColorSet::BLUE
        } else {
            ColorSet::COLORLESS
        })
    );
    assert!(!g.current_has_subtype(id, Subtype::Bear));
    assert!(!g.current_has_subtype(id, Subtype::Shapeshifter));
    if vol {
        stats(g, id, 7, 5)
    } else {
        stats(g, id, 2, 2)
    }
    assert_eq!(count(g, id, false), usize::from(blue));
    assert_eq!(count(g, id, true), usize::from(vol));
}
fn giant(g: &mut GameState, c: &Case, k: &str, donor: ObjectId) {
    let id = enter(g, &c.def, donor, k != "none");
    if k == "none" {
        stats(g, id, 0, 0);
        assert!(g.current_has_subtype(id, Subtype::Shapeshifter));
        let s = g.object(id).unwrap().stable_id;
        apply_state_based_actions_with(g, &mut First).unwrap();
        assert!(
            g.player(A)
                .unwrap()
                .graveyard
                .contains(&g.find_object_by_stable_id(s).unwrap())
        );
        return;
    }
    assert_eq!(g.current_name(id), g.current_name(donor));
    assert_eq!(count(g, id, true), 1);
    if k == "boost" {
        g.add_counters(id, CounterType::PlusOnePlusOne, 1);
        growth(g, id);
        stats(g, id, 6, 6);
    }
    for x in [4, 6] {
        let mut e = ability(g, id, true);
        e.x_value = Some(x);
        g.push_to_stack(e);
        resolve(g, id, true);
        let n = x as i32 + if k == "boost" { 4 } else { 0 };
        stats(g, id, n, n);
        if k == "x" {
            assert_eq!(mana(g, id), 2);
            assert_eq!(mana(g, donor), 2);
        }
        if x == 4 && matches!(k, "base" | "ability") {
            let new = enter(g, &card("Clone"), id, true);
            stats(g, new, 2, 2);
            assert_eq!(count(g, new, true), 1);
            let mut e = ability(g, new, true);
            e.x_value = Some(5);
            g.push_to_stack(e);
            resolve(g, new, true);
            stats(g, new, 5, 5);
            stats(g, id, 4, 4);
        }
    }
}
fn vesuvan(g: &mut GameState, c: &Case, k: &str, donor: ObjectId) {
    let id = enter(g, &c.def, donor, true);
    if k == "face" {
        face(g, id, true, false);
        return;
    }
    assert_eq!(g.current_name(id), g.current_name(donor));
    assert_eq!(g.current_colors(id), Some(ColorSet::BLUE));
    assert_eq!(mana(g, id), mana(g, donor));
    assert!(!g.current_has_subtype(id, Subtype::Shapeshifter));
    assert_eq!(count(g, id, false), 1);
    if k == "ability" {
        let copy = enter(g, &card("Clone"), id, true);
        assert_eq!(g.current_name(copy), g.current_name(id));
        assert_eq!(count(g, copy, false), 1);
        assert_eq!(g.current_colors(copy), Some(ColorSet::BLUE));
    }
    let alt = creature(g, "Second", 3, 4);
    let target = match k {
        "same" => donor,
        "self" => id,
        _ => alt,
    };
    let mut e = ability(g, id, false);
    let p = g
        .current_abilities(id)
        .unwrap()
        .iter()
        .find_map(|a| {
            if let AbilityKind::Triggered(t) = &a.kind {
                Some(t.effects.clone())
            } else {
                None
            }
        })
        .unwrap();
    let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
        g,
        &p,
        A,
        Some(id),
        None,
    );
    assert_eq!(req.len(), 1);
    assert!(req[0].legal_targets.contains(&Target::Object(target)));
    if k == "shroud" {
        assert!(!req[0].legal_targets.contains(&Target::Object(donor)));
    }
    g.mark_damage(id, 1);
    e.targets.push(Target::Object(target));
    g.push_to_stack(e);
    resolve(g, target, k != "decline");
    assert_eq!(g.damage_on(id), 1);
    assert!(g.battlefield.contains(&id));
    assert_eq!(
        g.current_name(id),
        g.current_name(if k == "decline" { donor } else { target })
    );
    assert_eq!(count(g, id, false), if k == "self" { 2 } else { 1 });
    assert_eq!(g.current_colors(id), Some(ColorSet::BLUE));
}
fn reflection(g: &mut GameState, c: &Case, k: &str, donor: ObjectId) {
    let old = creature(g, "Old", 1, 1);
    let alt = g.create_object_from_definition(&card("Serra Angel"), B, Zone::Battlefield);
    let untouched =
        g.create_token_object_from_definition(&card("Llanowar Elves"), A, Zone::Battlefield);
    let src = permanent_spell(g, &c.def, &[donor], donor);
    assert!(g.object(donor).unwrap().attachments.contains(&src));
    assert_eq!(g.current_controller(donor), Some(B));
    etb(g, src);
    if k == "switch" {
        assert!(g.attach_object_to_target(src, AttachmentTarget::Object(alt)));
    }
    resolve(g, donor, true);
    assert_eq!(g.current_name(old), g.current_name(donor));
    assert_eq!(g.object(old).unwrap().kind, ObjectKind::Card);
    assert_eq!(g.current_name(untouched).as_deref(), Some("Llanowar Elves"));
    if k == "printed" {
        stats(g, old, 2, 2);
        assert!(!g.is_tapped(old));
        assert_eq!(g.counter_count(old, CounterType::PlusOnePlusOne), 0);
    }
    if k == "remove" {
        g.move_object_by_effect(src, Zone::Graveyard).unwrap();
        assert_eq!(g.current_name(old), g.current_name(donor));
    }
    let new = permanent_spell(
        g,
        &card(if k == "counters" {
            "Phantom Nishoba"
        } else if k == "etb" {
            "Gray Merchant of Asphodel"
        } else {
            "Wall of Blossoms"
        }),
        &[],
        donor,
    );
    let expected = match k {
        "switch" => Some("Serra Angel".to_owned()),
        "remove" => Some("Wall of Blossoms".to_owned()),
        _ => g.current_name(donor),
    };
    assert_eq!(g.current_name(new), expected);
    if k == "counters" {
        stats(g, new, 2, 2);
        assert_eq!(g.counter_count(new, CounterType::PlusOnePlusOne), 0);
    }
    if k == "etb" {
        let mut q = TriggerQueue::new();
        try_drain_pending_trigger_events(g, &mut q).unwrap();
        assert_eq!(q.entries.iter().filter(|e| e.source == new).count(), 1);
        assert!(!q.entries.iter().any(|e| e.source == old));
        g.create_object_from_definition(&card("Forest"), A, Zone::Library);
        ironsmith::put_triggers_on_stack(g, &mut q).unwrap();
        resolve(g, new, true);
        assert_eq!(g.player(A).unwrap().hand.len(), 1);
        assert_eq!(g.player(B).unwrap().life, 20);
    }
}
fn setup(g: &mut GameState, c: &Case, k: &str) -> ObjectId {
    let mut d = match k {
        "x" => CardDefinitionBuilder::new(CardId::new(), "Variable")
            .mana_cost(ironsmith::ManaCost::from_symbols(vec![
                ironsmith::ManaSymbol::X,
                ironsmith::ManaSymbol::Green,
                ironsmith::ManaSymbol::Green,
            ]))
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build(),
        "legend" => CardDefinitionBuilder::new(CardId::new(), "Unique")
            .supertypes(vec![ironsmith::Supertype::Legendary])
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(3, 3))
            .build(),
        _ => card(match k {
            "cda" => "Maro",
            "walker" => "Jace Beleren",
            "aura" => "Giant Strength",
            "shroud" => "Deadly Insect",
            "etb" => "Elvish Visionary",
            "sick" => "Llanowar Elves",
            _ => "Runeclaw Bear",
        }),
    };
    let p = if c.name == "Infinite Reflection" {
        B
    } else {
        A
    };
    if k == "cda" {
        for _ in 0..3 {
            g.create_object_from_definition(&d, A, Zone::Hand);
        }
    }
    if c.name == "Renegade Doppelganger" {
        let src = g.battlefield[0];
        return match k {
            "nested" => {
                let original = g.create_object_from_definition(&d, A, Zone::Battlefield);
                let clone = permanent_spell(g, &card("Clone"), &[], original);
                assert_eq!(g.current_name(clone), g.current_name(original));
                clone
            }
            "token" => {
                let old = g.battlefield.clone();
                g.push_to_stack(StackEntry::ability(
                    src,
                    A,
                    vec![ironsmith::Effect::create_tokens(d, 1)],
                ));
                resolve(g, src, true);
                let token = *g.battlefield.iter().find(|x| !old.contains(x)).unwrap();
                assert_eq!(g.object(token).unwrap().kind, ObjectKind::Token);
                g.add_counters(token, CounterType::PlusOnePlusOne, 2);
                g.tap(token);
                token
            }
            _ => permanent_spell(g, &d, &[], src),
        };
    }
    let mut id = if k == "token" {
        g.create_token_object_from_definition(&d, p, Zone::Battlefield)
    } else {
        g.create_object_from_definition(&d, p, Zone::Battlefield)
    };
    match k {
        "nested" => {
            d = card("Clone");
            let next = enter(g, &d, id, true);
            g.move_object_by_effect(id, Zone::Exile).unwrap();
            id = next;
            assert_eq!(g.current_name(id).as_deref(), Some("Runeclaw Bear"));
        }
        "printed" | "token" => {
            g.tap(id);
            g.add_counters(id, CounterType::PlusOnePlusOne, 2);
            growth(g, id);
            stats(g, id, 7, 7);
        }
        "face" => {
            assert!(g.set_face_down(id));
        }
        "aura" => {
            let host = creature(g, "Host", 2, 2);
            assert!(g.attach_object_to_target(id, AttachmentTarget::Object(host)));
        }
        _ => {}
    }
    if c.name.starts_with("Volrath") {
        g.add_counters(id, CounterType::PlusOnePlusOne, 1);
    }
    id
}
// The stored activated abilities expose a broad donor role and a narrow
// recipient role. Use the engine's own priority action, including payment,
// announcement and target retention, to exercise the same path as game play.
struct CopyRoles {
    recipient: ObjectId,
    donor: ObjectId,
}
impl DecisionMaker for CopyRoles {
    fn decide_targets(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::TargetsContext,
    ) -> Vec<Target> {
        let recipient = Target::Object(self.recipient);
        let donor = Target::Object(self.donor);
        assert_eq!(c.requirements.len(), 2);
        // A Bear or Llanowar Elves is never the artifact or Shapeshifter.
        let mut choices = vec![];
        for req in &c.requirements {
            let target = if req.legal_targets.contains(&donor) {
                donor.clone()
            } else {
                recipient.clone()
            };
            assert!(req.legal_targets.contains(&target));
            choices.push(target);
        }
        assert!(choices.contains(&recipient) && choices.contains(&donor));
        choices
    }
}
fn activate_copy(g: &mut GameState, src: ObjectId, id: ObjectId, donor: ObjectId, loyalty: bool) {
    g.turn.priority_player = Some(A);
    if !loyalty {
        super::myriad::fund(g, "2u");
    }
    let before = g.counter_count(src, CounterType::Loyalty);
    let action = ironsmith::compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,ironsmith::LegalAction::ActivateAbility{source,..} if *source==src))
        .expect("legal two-target copy ability");
    super::myriad::act(
        g,
        A,
        action,
        &mut CopyRoles {
            recipient: id,
            donor,
        },
    )
    .unwrap();
    let entry = g.stack.last().unwrap();
    assert_eq!(entry.object_id, src);
    assert_eq!(entry.targets.len(), 2);
    assert!(
        entry.targets.contains(&Target::Object(id))
            && entry.targets.contains(&Target::Object(donor))
    );
    assert_eq!(entry.target_assignments.len(), 2);
    if loyalty {
        assert_eq!(g.counter_count(src, CounterType::Loyalty) + 2, before);
    } else {
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    }
}
fn push(g: &mut GameState, c: &Case, src: ObjectId, id: ObjectId, donor: ObjectId) {
    let name = c.name.as_str();
    let mut e = match name {
        "Saheeli, Sublime Artificer" | "Shapesharer" => {
            activate_copy(g, src, id, donor, name.starts_with("Saheeli"));
            return;
        }
        "Renegade Doppelganger" => {
            etb(g, src);
            return;
        }
        "True Polymorph" => spell(g, &c.def, &[id, donor]),
        "Cytoshape" | "Metamorphic Alteration" => spell(g, &c.def, &[id]),
        _ => {
            let mut e = ability(
                g,
                src,
                matches!(name, "Volrath, the Shapestealer" | "Mirage Mirror"),
            );
            e.targets.push(Target::Object(donor));
            e
        }
    };
    if e.targets.len() == 2 {
        let program = e
            .ability_effects
            .as_ref()
            .or(c.def.spell_effect.as_ref())
            .unwrap();
        let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
            g,
            program,
            A,
            Some(e.object_id),
            None,
        );
        e.target_assignments = ironsmith::game_loop::build_target_assignments(&req, &e.targets, 0)
            .unwrap_or_else(|error| {
                panic!(
                    "copy assignments {error:?}, requested {:?}, legal sets {:?}",
                    e.targets,
                    req.iter().map(|r| &r.legal_targets).collect::<Vec<_>>()
                )
            });
    }
    if name == "Cytoshape" {
        assert_eq!(e.targets, [Target::Object(id)]);
    }
    g.push_to_stack(e);
}
pub(super) fn run(c: &Case) {
    let mut g = game();
    let k = c.scenario.as_str();
    let name = c.name.as_str();
    let observer = (name == "Renegade Doppelganger")
        .then(|| g.create_object_from_definition(&c.def, A, Zone::Battlefield));
    let mut donor = setup(&mut g, c, k);
    match name {
        "Gigantoplasm" => return giant(&mut g, c, k, donor),
        "Vesuvan Doppelganger" => return vesuvan(&mut g, c, k, donor),
        "Infinite Reflection" => return reflection(&mut g, c, k, donor),
        _ => {}
    }
    let vol = name.starts_with("Volrath");
    let src = if let Some(observer) = observer {
        observer
    } else if matches!(
        name,
        "True Polymorph" | "Cytoshape" | "Metamorphic Alteration"
    ) {
        creature(&mut g, "Source", 1, 1)
    } else {
        g.create_object_from_definition(&c.def, A, Zone::Battlefield)
    };
    let id = if name.starts_with("Saheeli") {
        g.create_object_from_definition(&card("Ornithopter"), A, Zone::Battlefield)
    } else {
        src
    };
    let before = g.current_name(id);
    if k == "self" {
        donor = id;
    }
    if k == "cancel" {
        g.add_counters(donor, CounterType::MinusOneMinusOne, 1);
        apply_state_based_actions_with(&mut g, &mut First).unwrap();
        assert_eq!(g.counter_count(donor, CounterType::PlusOnePlusOne), 0);
        assert_eq!(g.counter_count(donor, CounterType::MinusOneMinusOne), 0);
        let p = c
            .def
            .abilities
            .iter()
            .find_map(|a| {
                if let AbilityKind::Activated(t) = &a.kind {
                    Some(&t.effects)
                } else {
                    None
                }
            })
            .unwrap();
        for valid in [false, true] {
            if valid {
                g.add_counters(donor, CounterType::PlusOnePlusOne, 1);
            }
            let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                &g,
                p,
                A,
                Some(src),
                None,
            );
            assert_eq!(req[0].legal_targets.contains(&Target::Object(donor)), valid);
        }
        return;
    }
    if k == "sick" {
        g.set_summoning_sick(id);
    }
    if k == "boost" {
        g.add_counters(id, CounterType::PlusOnePlusOne, 2);
        if g.current_is_creature(id) {
            growth(&mut g, id);
        }
    }
    let bonus = if k == "boost" {
        if g.current_is_creature(id) { 5 } else { 2 }
    } else {
        0
    };
    let expected = g.current_name(donor);
    push(&mut g, c, src, id, donor);
    if k == "repeat" || k == "cleanup" && name == "Cytoshape" {
        let second = creature(&mut g, "Second", 3, 3);
        push(&mut g, c, src, id, second);
        resolve(&mut g, second, true);
        assert_eq!(g.current_name(id), g.current_name(second));
    }
    if matches!(k, "illegal" | "lki") {
        g.move_object_by_effect(donor, Zone::Exile).unwrap();
    }
    if k == "decline" && name == "Artisan of Forms" {
        assert_eq!(g.stack.last().unwrap().targets, [Target::Object(donor)]);
    }
    resolve(&mut g, donor, k != "decline");
    if matches!(k, "illegal" | "decline") {
        assert_eq!(g.current_name(id), before);
        assert!(g.battlefield.contains(&id));
        if name == "Renegade Doppelganger" {
            stats(&g, id, 0, 1);
            assert_eq!(count(&g, id, false), 1);
        }
        return;
    }
    if k == "face" {
        face(&g, id, false, vol);
        return;
    }
    assert_eq!(g.current_name(id), expected, "copy characteristics");
    if vol {
        stats(&g, id, 7 + bonus, 5 + bonus);
    } else if matches!(k, "boost" | "token" | "printed" | "nested" | "lki") {
        stats(&g, id, 2 + bonus, 2 + bonus);
    }
    match k {
        "printed" | "token" => {
            assert!(!g.is_tapped(id));
            assert_eq!(g.counter_count(id, CounterType::PlusOnePlusOne), 0);
            assert_eq!(g.object(id).unwrap().kind, ObjectKind::Card);
        }
        "legend" | "walker" | "aura" => {
            let s = g.object(id).unwrap().stable_id;
            if k == "walker" {
                assert_eq!(g.counter_count(id, CounterType::Loyalty), 0);
            }
            if k == "legend" {
                // The low-level SBA helper skips legend decisions.
                let specs = ironsmith::rules::state_based::get_legend_rule_specs(&g);
                assert_eq!(specs.len(), 1);
                assert_eq!(specs[0].0, A);
                assert!(specs[0].1.legends.contains(&id) && specs[0].1.legends.contains(&donor));
                ironsmith::rules::state_based::apply_legend_rule_choice(&mut g, donor).unwrap();
            } else {
                apply_state_based_actions_with(&mut g, &mut First).unwrap();
            }
            if k == "legend" {
                assert_eq!(
                    [id, donor]
                        .iter()
                        .filter(|x| g.battlefield.contains(x))
                        .count(),
                    1
                );
                assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            } else {
                assert!(
                    g.player(A)
                        .unwrap()
                        .graveyard
                        .contains(&g.find_object_by_stable_id(s).unwrap())
                );
            }
        }
        "loss" => {
            assert_eq!(count(&g, id, true), 0);
            assert!(!g.current_has_subtype(id, Subtype::Shapeshifter));
        }
        "ability" | "artifact" => {
            let copy = enter(&mut g, &card("Clone"), id, true);
            assert_eq!(g.current_name(copy), expected);
            if k == "artifact" {
                for x in [id, copy] {
                    assert!(g.current_has_card_type(x, CardType::Artifact));
                }
            } else {
                assert_eq!(count(&g, copy, vol), 1);
                if vol {
                    stats(&g, copy, 7, 5);
                }
            }
        }
        "etb" => {
            let mut q = TriggerQueue::new();
            try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
            assert_eq!(
                count(&g, id, false),
                if name == "Artisan of Forms" { 2 } else { 1 }
            );
            assert!(!q.entries.iter().any(|e| e.source == id));
        }
        "lasting" | "locked" => {
            let other = creature(&mut g, "Replacement", 3, 4);
            let d = card("True Polymorph");
            let mut e = spell(&mut g, &d, &[donor, other]);
            let req = ironsmith::game_loop::extract_target_requirements_from_program_with_modes(
                &g,
                d.spell_effect.as_ref().unwrap(),
                A,
                Some(e.object_id),
                None,
            );
            e.target_assignments =
                ironsmith::game_loop::build_target_assignments(&req, &e.targets, 0).unwrap();
            g.push_to_stack(e);
            resolve(&mut g, other, true);
            assert_eq!(g.current_name(donor), g.current_name(other));
            assert_eq!(g.current_name(id), expected);
            g.move_object_by_effect(donor, Zone::Exile).unwrap();
            execute_cleanup_step(&mut g);
            assert_eq!(g.current_name(id), expected);
        }
        "repeat" | "cleanup" => {
            if name == "Renegade Doppelganger" {
                g.mark_damage(id, 1);
            }
            execute_cleanup_step(&mut g);
            if name == "Crystalline Resonance" {
                assert_eq!(g.current_name(id), expected);
                g.next_turn();
                assert_eq!(g.current_name(id), expected);
                g.next_turn();
            }
            assert_eq!(g.current_name(id), before);
            if name == "Renegade Doppelganger" {
                assert_eq!(g.damage_on(id), 0);
                stats(&g, id, 0, 1);
                assert_eq!(count(&g, id, false), 1);
            }
        }
        "sick" => {
            let tap = |g: &GameState| {
                ironsmith::compute_legal_actions(g,A).unwrap().iter().any(|a|matches!(a,ironsmith::LegalAction::ActivateManaAbility{source,..} if *source==id))
            };
            assert!(!tap(&g));
            assert!(!ironsmith::can_attack(g.object(id).unwrap(), &g));
            g.remove_summoning_sickness(id);
            assert!(tap(&g));
            assert!(ironsmith::can_attack(g.object(id).unwrap(), &g));
        }
        _ => {}
    }
}
