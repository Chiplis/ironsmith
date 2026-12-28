//! Completed cast events preserve the original targets. Responses are
//! inserted between the cast trigger going on the stack and its resolution.
use super::*;
use ironsmith::{
    AttackTarget, AttackerDeclaration, ChooseSpec, CombatState, DecisionMaker, Effect, LegalAction,
    ManaCost, StackEntry, StaticAbility, Step, Subtype, Target, TriggerQueue, Until,
    check_triggers,
    continuous::{ContinuousEffect, EffectTarget, Modification},
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, TargetsContext},
    events::SpellCastEvent,
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes,
        generate_and_queue_step_triggers, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    triggers::TriggerEvent,
};
const P: CounterType = CounterType::PlusOnePlusOne;
struct Pick(ObjectId);
impl DecisionMaker for Pick {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        if c.requirements.len() == 1
            && c.requirements[0]
                .legal_targets
                .contains(&Target::Object(self.0))
        {
            vec![Target::Object(self.0)]
        } else {
            First.decide_targets(g, c)
        }
    }
}
fn unit() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 3))
        .build()
}
fn field(g: &mut GameState, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(&unit(), p, Zone::Battlefield)
}
fn support(name: &str, route: &str) -> CardDefinition {
    subject(&json!({"route":route,"faces":[name]})).remove(0)
}
fn resolve(g: &mut GameState) {
    let witness = g.new_object_id();
    resolve_stack_entry_with(g, &mut Pick(witness))
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn change(g: &mut GameState, id: ObjectId, m: Modification) {
    let src = g.new_object_id();
    g.effect_store.continuous_effects.add_effect(
        ContinuousEffect::new(src, A, EffectTarget::Specific(id), m).until(Until::EndOfTurn),
    );
    g.refresh_continuous_state().unwrap();
}
// Identical references in consecutive effects can denote one target.
// Give the second occurrence a distinct, overlapping target requirement.
// Every candidate in these scenarios is a nonland creature.
fn second_target() -> Effect {
    let filter = ironsmith::ObjectFilter::creature().without_type(CardType::Land);
    Effect::untap(ChooseSpec::target(ChooseSpec::Object(filter)))
}
fn cast(
    g: &mut GameState,
    src: ObjectId,
    who: PlayerId,
    targets: &[ObjectId],
    pick: ObjectId,
    expected: bool,
) -> ObjectId {
    let mut effects = vec![Effect::tap(ChooseSpec::target(ChooseSpec::creature()))];
    if targets.len() == 2 {
        effects.push(second_target());
    }
    if targets.is_empty() {
        effects = vec![Effect::gain_life(1)];
    }
    let d = CardDefinitionBuilder::new(CardId::new(), "Test instant")
        .card_types(vec![CardType::Instant])
        .mana_cost(ManaCost::from_generic(1))
        .with_spell_effect(effects)
        .build();
    let id = g.create_object_from_definition(&d, who, Zone::Stack);
    let req = extract_target_requirements_from_program_with_modes(
        g,
        d.spell_effect.as_ref().unwrap(),
        who,
        Some(id),
        None,
    );
    let mut entry = StackEntry::new(id, who)
        .with_targets(targets.iter().copied().map(Target::Object).collect());
    entry.target_assignments = build_target_assignments(&req, &entry.targets, 0).unwrap();
    g.push_to_stack(entry);
    // Ordinary casting retains the spell and its stack entry for copies
    // made after it leaves the stack, including when it is countered.
    let cast_entry = g.stack.last().unwrap().clone();
    g.record_resolving_spell_lki(&cast_entry);
    let event = TriggerEvent::new_with_provenance(
        SpellCastEvent::from_completed_cast(id, who, Zone::Hand, g),
        Default::default(),
    );
    let mut q = TriggerQueue::new();
    for e in check_triggers(g, &event) {
        if e.source == src {
            q.add(e);
        }
    }
    assert_eq!(
        q.entries.len(),
        usize::from(expected),
        "qualifying spell must trigger exactly once"
    );
    put_triggers_on_stack_with_dm(g, &mut q, &mut Pick(pick)).unwrap();
    assert_eq!(g.stack.len(), 1 + usize::from(expected));
    id
}
fn repartee(c: &Case, leave: bool) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let friend = field(&mut g, A);
    let friend_key = g.object(friend).unwrap().stable_id;
    let enemy = field(&mut g, B);
    let dead = g.create_object_from_definition(&unit(), A, Zone::Graveyard);
    let dead_key = g.object(dead).unwrap().stable_id;
    g.create_object_from_definition(&unit(), A, Zone::Library);
    let mut control = g.clone();
    cast(&mut control, src, A, &[], friend, false);
    let power = g.current_power(src);
    let tough = g.current_toughness(src);
    let spell = cast(
        &mut g,
        src,
        A,
        &[enemy],
        if c.name == "Forum Necroscribe" {
            dead
        } else {
            friend
        },
        true,
    );
    if leave {
        g.move_object_by_effect(enemy, Zone::Exile).unwrap();
    } else {
        change(
            &mut g,
            enemy,
            Modification::SetCardTypes(vec![CardType::Artifact]),
        );
        assert!(!g.current_is_creature(enemy));
    }
    resolve(&mut g);
    assert_eq!(g.stack.len(), 1);
    assert_eq!(g.stack[0].object_id, spell);
    match c.name.as_str() {
        "Conciliator's Duelist" => assert_eq!(
            g.object(g.find_object_by_stable_id(friend_key).unwrap())
                .unwrap()
                .zone,
            Zone::Exile
        ),
        "Forum Necroscribe" => assert!(
            g.battlefield
                .contains(&g.find_object_by_stable_id(dead_key).unwrap())
        ),
        "Graduation Day" => assert_eq!(g.counter_count(friend, P), 1),
        "Informed Inkwright" => assert_eq!(
            g.battlefield
                .iter()
                .filter(|&&id| g.current_has_subtype(id, Subtype::Inkling))
                .count(),
            1
        ),
        "Inkling Mascot" => assert!(g.object_has_ability(src, &StaticAbility::flying())),
        "Inkshape Demonstrator" => {
            assert_eq!(g.current_power(src), Some(power.unwrap() + 1));
            assert!(g.object_has_ability(src, &StaticAbility::lifelink()));
        }
        "Melancholic Poet" => assert_eq!(
            (g.player(A).unwrap().life, g.player(B).unwrap().life),
            (21, 19)
        ),
        "Rehearsed Debater" => {
            assert_eq!(g.current_power(src), Some(power.unwrap() + 1));
            assert_eq!(g.current_toughness(src), Some(tough.unwrap() + 1));
        }
        "Scolding Administrator" | "Lecturing Scornmage" => assert_eq!(g.counter_count(src, P), 1),
        "Snooping Page" => assert!(!g.can_be_blocked(src)),
        "Stirring Hopesinger" => {
            assert_eq!(g.counter_count(src, P), 1);
            assert_eq!(g.counter_count(friend, P), 1);
        }
        _ => panic!(),
    }
    resolve(&mut g);
    assert!(g.stack.is_empty());
    if !leave {
        assert!(!g.is_tapped(enemy));
    }
}
fn arrive(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Zone::Hand);
    g.move_object_by_effect(x, Zone::Battlefield).unwrap()
}
fn step(g: &mut GameState, end: bool, target: ObjectId) {
    g.turn.phase = if end { Phase::Ending } else { Phase::Combat };
    g.turn.step = Some(if end { Step::End } else { Step::BeginCombat });
    let mut q = TriggerQueue::new();
    generate_and_queue_step_triggers(g, &mut q);
    put_triggers_on_stack_with_dm(g, &mut q, &mut Pick(target)).unwrap();
}
fn party(c: &Case, on: bool) {
    let mut g = game();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let name = c.name.as_str();
    let static_card = matches!(
        name,
        "Armory Mice"
            | "Gallant Pie-Wielder"
            | "Goddric, Cloaked Reveler"
            | "Grand Ball Guest"
            | "Tuinvale Guide"
    );
    // Pair each printed example with the opposite type of celebration. Both
    // see exactly the same arrivals, including a land and an opponent's card.
    let passive = if static_card {
        id
    } else {
        g.create_object_from_definition(
            &support("Armory Mice", "armory-mice"),
            A,
            Zone::Battlefield,
        )
    };
    let triggered = if static_card {
        g.create_object_from_definition(
            &support("Pests of Honor", "pests-of-honor"),
            A,
            Zone::Battlefield,
        )
    } else {
        id
    };
    let friend = field(&mut g, A);
    g.create_object_from_definition(&unit(), A, Zone::Library);
    let power = g.current_power(passive).unwrap();
    let tough = g.current_toughness(passive).unwrap();
    let artifact = CardDefinitionBuilder::new(CardId::new(), "Rock")
        .card_types(vec![CardType::Artifact])
        .build();
    let land = CardDefinitionBuilder::new(CardId::new(), "Land")
        .card_types(vec![CardType::Land])
        .build();
    arrive(&mut g, &artifact, B);
    arrive(&mut g, &land, A);
    arrive(&mut g, &artifact, A);
    if on {
        arrive(&mut g, &artifact, A);
    }
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    assert!(q.entries.is_empty());
    g.refresh_continuous_state().unwrap();
    let n = i32::from(on);
    match if static_card { name } else { "Armory Mice" } {
        "Armory Mice" => assert_eq!(g.current_toughness(passive), Some(tough + 2 * n)),
        "Gallant Pie-Wielder" => assert_eq!(
            g.object_has_ability(id, &StaticAbility::double_strike()),
            on
        ),
        "Grand Ball Guest" | "Tuinvale Guide" => {
            let guest = name == "Grand Ball Guest";
            assert_eq!(g.current_power(id), Some(power + n));
            assert_eq!(
                g.current_toughness(id),
                Some(tough + if guest { n } else { 0 })
            );
            let keyword = if guest {
                StaticAbility::trample()
            } else {
                StaticAbility::lifelink()
            };
            assert_eq!(g.object_has_ability(id, &keyword), on);
        }
        "Goddric, Cloaked Reveler" => {
            assert_eq!(g.current_power(id), Some(3 + n));
            assert_eq!(g.current_toughness(id), Some(3 + n));
            assert_eq!(g.current_has_subtype(id, Subtype::Dragon), on);
            assert_eq!(g.object_has_ability(id, &StaticAbility::flying()), on);
        }
        _ => unreachable!(),
    }
    let which = if static_card { "Pests of Honor" } else { name };
    if which == "Ash, Party Crasher" {
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        g.mark_combat_phase_started();
        let mut combat = CombatState::default();
        ironsmith::apply_attacker_declarations(
            &mut g,
            &mut combat,
            &mut q,
            &[AttackerDeclaration {
                creature: id,
                target: AttackTarget::Player(B),
            }],
        )
        .unwrap();
        g.combat = Some(combat);
        ironsmith::put_triggers_on_stack(&mut g, &mut q).unwrap();
    } else {
        step(&mut g, which == "Lady of Laughter", friend);
    }
    assert_eq!(g.stack.len(), usize::from(on));
    if on {
        assert_eq!(g.stack[0].object_id, triggered);
        resolve(&mut g);
        match which {
            "Lady of Laughter" => assert_eq!(g.player(A).unwrap().hand.len(), 1),
            "Ash, Party Crasher" | "Pests of Honor" => assert_eq!(g.counter_count(triggered, P), 1),
            "Bespoke Battlegarb" => assert_eq!(
                g.object(id).unwrap().attached_to,
                Some(AttachmentTarget::Object(friend))
            ),
            "Belligerent of the Ball" | "Raging Battle Mouse" => {
                assert_eq!(g.current_power(friend), Some(3));
                if which == "Belligerent of the Ball" {
                    assert!(g.object_has_ability(friend, &StaticAbility::menace()));
                }
            }
            _ => unreachable!(),
        }
    } else {
        // A later entry cannot retroactively create the skipped trigger.
        arrive(&mut g, &artifact, A);
        try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        assert!(!q.entries.iter().any(|e| e.source == triggered));
    }
}
fn goddric(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let dragon = CardDefinitionBuilder::new(CardId::new(), "Dragon")
        .card_types(vec![CardType::Creature])
        .subtypes(vec![Subtype::Dragon])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    let x = arrive(&mut g, &dragon, A);
    let ally = arrive(&mut g, &unit(), A);
    g.refresh_continuous_state().unwrap();
    assert!(g.current_has_subtype(src, Subtype::Dragon));
    assert!(g.object_has_ability(src, &StaticAbility::flying()));
    if c.scenario == "lose" {
        change(&mut g, src, Modification::RemoveAllAbilities);
        assert!(!g.object_has_ability(src, &StaticAbility::flying()));
        assert!(g.current_has_subtype(src, Subtype::Dragon));
        assert_eq!(
            (g.current_power(src), g.current_toughness(src)),
            (Some(4), Some(4))
        );
    } else {
        super::myriad::fund(&mut g, "r");
        let action = ironsmith::compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==src))
            .unwrap();
        super::myriad::act(&mut g, A, action, &mut First).unwrap();
        let mid = arrive(&mut g, &dragon, A);
        resolve(&mut g);
        let late = arrive(&mut g, &dragon, A);
        assert_eq!(g.current_power(src), Some(5));
        for d in [x, mid] {
            assert_eq!(g.current_power(d), Some(3));
        }
        for d in [ally, late] {
            assert_eq!(g.current_power(d), Some(2));
        }
    }
}
fn counter(g: &mut GameState, source: ObjectId, id: ObjectId) {
    g.push_to_stack(StackEntry::ability(
        source,
        A,
        vec![Effect::counter(ChooseSpec::SpecificObject(id))],
    ));
    resolve(g);
    assert!(!g.stack.iter().any(|e| e.object_id == id && !e.is_ability));
}
fn copies(c: &Case, k: &str, opponent: bool) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let ivy = c.name.starts_with("Ivy,");
    let beam = c.name == "Beamsplitter Mage";
    let p = if opponent && !beam { B } else { A };
    let first = field(&mut g, p);
    let other = field(&mut g, if p == A { B } else { A });
    let victim = if ivy { first } else { src };
    let dest = if ivy { src } else { first };
    let mut expected = vec![dest];
    if !ivy && !beam {
        expected.push(field(&mut g, p));
    }
    let shroud = Modification::AddAbilityGeneric(ironsmith::Ability::static_ability(
        StaticAbility::shroud(),
    ));
    if k == "shroud" {
        if ivy {
            change(&mut g, src, shroud.clone());
            expected.clear();
        } else {
            let blocked = field(&mut g, p);
            change(&mut g, blocked, shroud.clone());
        }
    }
    if k == "only" || k == "twice" {
        let mut ctl = g.clone();
        cast(
            &mut ctl,
            src,
            p,
            &[victim, if victim == first { other } else { first }],
            dest,
            false,
        );
        if beam {
            let mut no = g.clone();
            no.move_object_by_effect(first, Zone::Graveyard).unwrap();
            cast(&mut no, src, p, &[victim], dest, false);
        }
    }
    let n = if k == "twice" { 2 } else { 1 };
    let spell = cast(&mut g, src, p, &vec![victim; n], dest, true);
    if k == "left" {
        if opponent {
            change(&mut g, src, shroud);
        } else {
            g.move_object_by_effect(src, Zone::Exile).unwrap();
        }
    }
    if k == "alone" {
        g.move_object_by_effect(first, Zone::Exile).unwrap();
        expected.clear();
    }
    if ivy && k == "shroud" {
        let legal = ironsmith::compute_legal_targets(
            &g,
            &ChooseSpec::target(ChooseSpec::creature()),
            A,
            Some(spell),
        );
        assert!(legal.contains(&Target::Object(victim)));
        assert!(
            !legal.contains(&Target::Object(src)),
            "Ivy must be an illegal target for the copy"
        );
    }
    if k == "countered" {
        counter(&mut g, src, spell);
    }
    let original = usize::from(k != "countered");
    let before = g.turn_store.turn_history.total_spells_cast_this_turn();
    resolve_stack_entry_with(&mut g, &mut Pick(dest))
        .unwrap()
        .expect_complete();
    assert_eq!(
        g.stack.len(),
        original + expected.len(),
        "legal copy recipients"
    );
    if original > 0 {
        assert_eq!(g.stack[0].object_id, spell);
    }
    for e in &g.stack[original..] {
        assert!(!e.is_ability);
        assert_eq!(
            g.object(e.object_id).unwrap().kind,
            ironsmith::ObjectKind::SpellCopy
        );
        assert_eq!(e.controller, if ivy { A } else { p });
        let i = expected
            .iter()
            .position(|&x| e.targets == vec![Target::Object(x); n])
            .expect("copy must target just its own creature");
        expected.remove(i);
    }
    assert!(expected.is_empty());
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    assert_eq!(
        before,
        g.turn_store.turn_history.total_spells_cast_this_turn()
    );
    assert!(!q.entries.iter().any(|e| e.source == src));
}
fn feather(c: &Case, invalid: bool) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let friend = field(&mut g, A);
    let enemy = field(&mut g, B);
    let targets = if c.scenario == "feather:multi" {
        vec![friend, enemy]
    } else {
        vec![friend]
    };
    let spell = cast(&mut g, src, A, &targets, friend, true);
    let stable = g.object(spell).unwrap().stable_id;
    if c.scenario == "feather:gone" {
        g.move_object_by_effect(src, Zone::Exile).unwrap();
    }
    resolve(&mut g);
    let stopped = c.scenario == "feather:countered";
    if stopped && !invalid {
        counter(&mut g, friend, spell);
    } else {
        if invalid {
            g.move_object_by_effect(friend, Zone::Exile).unwrap();
        }
        resolve(&mut g);
    }
    let zone = |g: &GameState| {
        g.object(g.find_object_by_stable_id(stable).unwrap())
            .unwrap()
            .zone
    };
    assert_eq!(
        zone(&g),
        if stopped {
            Zone::Graveyard
        } else {
            Zone::Exile
        }
    );
    step(&mut g, true, enemy);
    assert_eq!(g.stack.len(), usize::from(!stopped));
    if !stopped {
        resolve(&mut g);
    }
    assert_eq!(zone(&g), if stopped { Zone::Graveyard } else { Zone::Hand });
}
fn season(c: &Case) {
    for i in 0..4 {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let x = field(&mut g, A);
        let y = field(&mut g, A);
        let z = field(&mut g, B);
        g.create_object_from_definition(&unit(), A, Zone::Library);
        let targets = [[x, x], [x, y], [x, z], [z, z]];
        cast(&mut g, src, A, &targets[i], x, i != 3);
        if i != 3 {
            resolve(&mut g);
        }
        assert_eq!(g.player(A).unwrap().hand.len(), usize::from(i != 3));
    }
}
fn swarm(c: &Case) {
    struct Repeated(ObjectId);
    impl DecisionMaker for Repeated {
        fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
            c.requirements
                .iter()
                .map(|r| {
                    assert!(r.legal_targets.contains(&Target::Object(self.0)));
                    Target::Object(self.0)
                })
                .collect()
        }
    }
    for has_counter in [false, true] {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        let x = field(&mut g, A);
        if has_counter {
            g.add_counters(x, P, 1).unwrap();
        }
        let d = CardDefinitionBuilder::new(CardId::new(), "Double target")
            .card_types(vec![CardType::Instant])
            .mana_cost(ManaCost::from_generic(1))
            .with_spell_effect(vec![
                Effect::tap(ChooseSpec::target(ChooseSpec::creature())),
                second_target(),
            ])
            .build();
        let spell = g.create_object_from_definition(&d, B, Zone::Hand);
        g.turn.priority_player = Some(B);
        g.player_mut(B).unwrap().mana_pool.colorless = 1;
        let act = ironsmith::compute_legal_actions(&g, B)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==spell))
            .unwrap();
        super::myriad::act(&mut g, B, act, &mut Repeated(x)).unwrap();
        assert_eq!(g.stack[0].targets, vec![Target::Object(x); 2]);
        assert_eq!(
            g.stack.iter().filter(|e| e.object_id == src).count(),
            usize::from(has_counter)
        );
        if has_counter {
            resolve(&mut g);
            assert_eq!(
                g.battlefield
                    .iter()
                    .filter(|&&o| g.current_has_subtype(o, Subtype::Insect))
                    .count(),
                1
            );
        }
    }
}
fn balmor(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let friend = field(&mut g, A);
    let rock = field(&mut g, A);
    change(
        &mut g,
        rock,
        Modification::SetCardTypes(vec![CardType::Artifact]),
    );
    assert!(!g.current_is_creature(rock));
    let old = g.current_power(src).unwrap();
    cast(&mut g, src, A, &[], src, true);
    let mid = arrive(&mut g, &unit(), A);
    resolve(&mut g);
    let late = arrive(&mut g, &unit(), A);
    change(
        &mut g,
        rock,
        Modification::SetCardTypes(vec![CardType::Creature]),
    );
    assert!(g.current_is_creature(rock));
    for (id, base, yes) in [
        (src, old, true),
        (friend, 2, true),
        (mid, 2, true),
        (late, 2, false),
        (rock, 2, false),
    ] {
        assert_eq!(g.current_power(id), Some(base + i32::from(yes)));
        assert_eq!(g.object_has_ability(id, &StaticAbility::trample()), yes);
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "repartee" => {
            repartee(c, true);
            repartee(c, false);
        }
        "static" | "trigger" => {
            party(c, false);
            party(c, true);
        }
        "dragons" | "lose" => goddric(c),
        "season" => season(c),
        "swarm" => swarm(c),
        "balmor" => balmor(c),
        "feather:countered" => {
            feather(c, false);
            feather(c, true);
        }
        "feather:gone" | "feather:multi" => feather(c, false),
        k if k.starts_with("copy:") => {
            let k = &k[5..];
            copies(c, k, false);
            if k == "left" || c.name == "Mirrorwing Dragon" || c.name.starts_with("Ivy,") {
                copies(c, k, true);
            }
        }
        _ => panic!(),
    }
}
