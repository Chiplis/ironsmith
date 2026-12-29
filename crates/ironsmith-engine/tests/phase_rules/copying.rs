use ironsmith::{
    decision::DecisionMaker, game_loop::resolve_stack_entry_with, game_state::StackEntry, *,
};
use ironsmith_compiler_runtime::compile_to_runtime_definition;

const A: PlayerId = PlayerId(0);
const B: PlayerId = PlayerId(1);
const C: PlayerId = PlayerId(2);
const BEAR: &str = "Mana cost: {1}{G}\nType: Creature — Bear\nPower/Toughness: 2/2";

fn table() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}

fn put(g: &mut GameState, name: &str, text: &str, p: PlayerId, z: Zone) -> ObjectId {
    let def = compile_to_runtime_definition(name, text, false).unwrap();
    g.create_object_from_definition(&def, p, z)
}

#[derive(Default)]
struct Choices {
    replacement_offered: bool,
}
impl DecisionMaker for Choices {
    fn decide_options(&mut self, _: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        self.replacement_offered |= c
            .options
            .iter()
            .any(|o| o.legal && o.description.contains("Esix"));
        c.options
            .iter()
            .filter(|o| o.legal)
            .take(c.min.max(1))
            .map(|o| o.index)
            .collect()
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|o| o.legal)
            .take(c.min)
            .map(|o| o.id)
            .collect()
    }
}

fn resolve(g: &mut GameState, entry: StackEntry) -> Choices {
    let mut dm = Choices::default();
    g.refresh_continuous_state().unwrap();
    g.push_to_stack(entry);
    resolve_stack_entry_with(g, &mut dm)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
    dm
}

#[test]
fn phase_rules_optional_copy_requires_a_legal_choice() {
    for other in [true, false] {
        let mut g = table();
        put(
            &mut g,
            "Esix, Fractal Bloom",
            "Mana cost: {4}{G}{U}\nType: Legendary Creature — Fractal\nPower/Toughness: 4/4\nFlying\nThe first time you would create one or more tokens during each of your turns, you may instead choose a creature other than Esix and create that many tokens that are copies of that creature.",
            A,
            Zone::Battlefield,
        );
        if other {
            put(&mut g, "Grizzly Bears", BEAR, B, Zone::Battlefield);
        }
        let spell = put(
            &mut g,
            "Mint",
            "Type: Sorcery\nCreate two Treasure tokens.",
            A,
            Zone::Stack,
        );
        let choices = resolve(&mut g, StackEntry::new(spell, A));
        assert_eq!(choices.replacement_offered, other);
        assert_eq!(g.battlefield.len(), 3 + usize::from(other));
    }
}

#[test]
fn phase_rules_phased_out_source_cannot_gain_characteristics() {
    for phased in [false, true] {
        let mut g = table();
        let id = put(
            &mut g,
            "Figure of Destiny",
            "Mana cost: {R/W}\nType: Creature — Kithkin\nPower/Toughness: 1/1\n{R/W}: This creature becomes a Kithkin Spirit with base power and toughness 2/2.",
            A,
            Zone::Battlefield,
        );
        let ab = g.current_activated_ability(id, 0).unwrap();
        if phased {
            g.phase_out(id);
        }
        resolve(
            &mut g,
            StackEntry::ability(id, A, ab.effects).with_ability_index(0),
        );
        if phased {
            g.phase_in(id);
        }
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.current_power(id), Some(if phased { 1 } else { 2 }));
    }
}

#[test]
fn phase_rules_copy_a_merged_permanent_once() {
    for top in [false, true] {
        let mut g = table();
        let host = put(&mut g, "Grizzly Bears", BEAR, B, Zone::Battlefield);
        let gem = put(
            &mut g,
            "Gemrazer",
            "Mana cost: {3}{G}\nType: Creature — Beast\nPower/Toughness: 4/4\nMutate {1}{G}{G}\nTrample",
            B,
            Zone::Stack,
        );
        let merged = g.merge_mutating_creature_spell(gem, host, top).unwrap();
        let spell = put(
            &mut g,
            "Fractured Identity",
            "Mana cost: {3}{W}{U}\nType: Sorcery\nExile target nonland permanent. Each player other than its controller creates a token that's a copy of it.",
            A,
            Zone::Stack,
        );
        resolve(
            &mut g,
            StackEntry::new(spell, A).with_targets(vec![Target::Object(merged)]),
        );
        assert_eq!(g.battlefield.len(), 1);
        let token = g.battlefield[0];
        assert_eq!(
            g.current_name(token).as_deref(),
            Some(if top { "Gemrazer" } else { "Grizzly Bears" })
        );
        assert!(!g.current_abilities(token).unwrap().is_empty());
    }
}

#[test]
fn phase_rules_repeated_modes_have_distinct_object_choices() {
    let mut g = table();
    put(&mut g, "Grizzly Bears", BEAR, A, Zone::Battlefield);
    put(
        &mut g,
        "Island",
        "Type: Basic Land — Island",
        A,
        Zone::Library,
    );
    let spell = put(
        &mut g,
        "Season of Weaving",
        "Mana cost: {4}{U}{U}\nType: Sorcery\nChoose up to five {P} worth of modes. You may choose the same mode more than once.\n{P} — Draw a card.\n{P}{P} — Choose an artifact or creature you control. Create a token that's a copy of it.\n{P}{P}{P} — Return each nonland, nontoken permanent to its owner's hand.",
        A,
        Zone::Stack,
    );
    resolve(
        &mut g,
        StackEntry::new(spell, A).with_chosen_modes(Some(vec![0, 1, 1])),
    );
    assert_eq!(g.players[0].hand.len(), 1);
    assert_eq!(g.battlefield.len(), 3);
}

#[test]
fn phase_rules_copied_player_choice_expires_with_its_abilities() {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    let n = put(
        &mut g,
        "True-Name Nemesis",
        "Mana cost: {1}{U}{U}\nType: Creature — Merfolk Rogue\nPower/Toughness: 3/1\nAs this creature enters, choose a player.\nThis creature has protection from the chosen player.",
        A,
        Zone::Battlefield,
    );
    g.set_chosen_player(n, C);
    let stalker = put(
        &mut g,
        "Triarch Stalker",
        "Mana cost: {4}\nType: Artifact Creature — Necron\nPower/Toughness: 4/5\nAt the beginning of combat on your turn, choose an opponent.\nCreatures attacking the last chosen player have menace.",
        A,
        Zone::Battlefield,
    );
    let spell = put(
        &mut g,
        "Mirrorweave",
        "Mana cost: {2}{W/U}{W/U}\nType: Instant\nEach other creature becomes a copy of target nonlegendary creature until end of turn.",
        A,
        Zone::Stack,
    );
    resolve(
        &mut g,
        StackEntry::new(spell, A).with_targets(vec![Target::Object(stalker)]),
    );
    assert_eq!(g.current_name(n).as_deref(), Some("Triarch Stalker"));
    use ironsmith::game_loop::{put_triggers_on_stack_with_dm, try_drain_pending_trigger_events};
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::BeginCombat);
    let mut triggers = TriggerQueue::new();
    generate_and_queue_step_triggers(&mut g, &mut triggers);
    try_drain_pending_trigger_events(&mut g, &mut triggers).unwrap();
    let mut dm = Choices::default();
    put_triggers_on_stack_with_dm(&mut g, &mut triggers, &mut dm).unwrap();
    while !g.stack.is_empty() {
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
    }
    assert_eq!(g.chosen_player(n), Some(B));
    ironsmith::turn::execute_cleanup_step(&mut g);
    g.next_turn();
    g.refresh_continuous_state().unwrap();
    assert_eq!(g.chosen_player(n), Some(C));
}
#[test]
fn phase_rules_kicked_named_copy_keeps_unconditional_exile() {
    let d = compile_to_runtime_definition("Call Up Emrakul to Help",r#"Mana cost: {2}{U}
Type: Sorcery
Kicker {6} (You may pay an additional {6} as you cast this spell.)
Exile target nonland permanent. Create a 1/1 colorless Eldrazi Scion creature token. It has "Sacrifice this creature: Add {C}." If Call Up Emrakul to Help was kicked, instead create a token that's a copy of Emrakul, the Promised End."#,false).unwrap();
    for kicked in [false, true] {
        let mut g = table();
        let victim = put(&mut g, "Grizzly Bears", BEAR, B, Zone::Battlefield);
        let donor = compile_to_runtime_definition(
            "Emrakul, the Promised End",
            "Mana cost: {13}\nType: Legendary Creature — Eldrazi\nPower/Toughness: 13/13\nFlying",
            false,
        )
        .unwrap();
        g.register_linked_face_definition(&donor);
        let spell = g.create_object_from_definition(&d, A, Zone::Stack);
        let mut entry = StackEntry::new(spell, A).with_targets(vec![Target::Object(victim)]);
        if kicked {
            entry.optional_costs_paid.mark_label_paid("Kicker");
            g.object_mut(spell).unwrap().optional_costs_paid = entry.optional_costs_paid.clone();
        }
        resolve(&mut g, entry);
        assert!(g.object(victim).is_none());
        assert_eq!(g.battlefield.len(), 1);
        let token = g.battlefield[0];
        assert_eq!(
            g.current_name(token).as_deref(),
            Some(if kicked {
                "Emrakul, the Promised End"
            } else {
                "Eldrazi Scion Token"
            })
        );
        assert_eq!(g.current_power(token), Some(if kicked { 13 } else { 1 }));
    }
}
