use ironsmith::decision::SelectFirstDecisionMaker;
use ironsmith::events::cause::EventCause;
use ironsmith::{AbilityKind, GameState, ManaSymbol, PlayerId, StackEntry, Target, Zone};
use ironsmith_compiler_runtime::compile_to_runtime_definition as compile;

const A: PlayerId = PlayerId(0);
const B: PlayerId = PlayerId(1);

fn resolve(game: &mut GameState) {
    ironsmith::game_loop::resolve_stack_entry_with(game, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
}

fn bears_on_stack(g: &mut GameState) -> ironsmith::ObjectId {
    let bears = compile(
        "Grizzly Bears",
        "Mana cost: {1}{G}\nType: Creature — Bear\nPower/Toughness: 2/2",
        false,
    )
    .unwrap();
    let id = g.create_object_from_definition(&bears, B, Zone::Stack);
    g.push_to_stack(StackEntry::new(id, B));
    id
}

#[test]
fn phase_rules_syncopate_exiles_only_on_unpaid_counter() {
    let counter = compile(
        "Syncopate",
        "Mana cost: {X}{U}\nType: Instant\nCounter target spell unless its controller pays {X}. If that spell is countered this way, exile it instead of putting it into its owner's graveyard.",
        false,
    )
    .unwrap();
    for pay in [true, false] {
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let id = bears_on_stack(&mut g);
        let x = g.create_object_from_definition(&counter, A, Zone::Stack);
        g.object_mut(x).unwrap().x_value = Some(3);
        g.push_to_stack(
            StackEntry::new(x, A)
                .with_x(3)
                .with_targets(vec![Target::Object(id)]),
        );
        if pay {
            g.player_mut(B)
                .unwrap()
                .mana_pool
                .add(ManaSymbol::Colorless, 3);
        }
        resolve(&mut g);
        if pay {
            assert_eq!(g.stack.last().unwrap().object_id, id);
            assert!(g.exile.is_empty());
        } else {
            assert!(g.stack.is_empty());
            assert_eq!(g.exile.len(), 1);
            assert_eq!(g.object(g.exile[0]).unwrap().name, "Grizzly Bears");
            assert!(g.players[1].graveyard.is_empty());
        }
    }
}

#[test]
fn phase_rules_mirror_mad_requires_source_to_shuffle() {
    let phantasm = compile(
        "Mirror-Mad Phantasm",
        "Mana cost: {3}{U}{U}\nType: Creature — Spirit\nPower/Toughness: 5/1\nFlying\n{1}{U}: This creature's owner shuffles it into their library. If that player does, they reveal cards from the top of that library until a card named Mirror-Mad Phantasm is revealed. The player puts that card onto the battlefield and all other cards revealed this way into their graveyard.",
        false,
    )
    .unwrap();
    let island = compile("Island", "Type: Basic Land — Island", false).unwrap();
    for remove in [false, true] {
        let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
        let card = g.create_object_from_definition(&island, A, Zone::Library);
        let id = g.create_object_from_definition(&phantasm, A, Zone::Battlefield);
        let effects = g
            .object(id)
            .unwrap()
            .abilities
            .iter()
            .find_map(|a| match &a.kind {
                AbilityKind::Activated(a) => Some(a.effects.clone()),
                _ => None,
            })
            .unwrap();
        g.push_to_stack(StackEntry::ability(id, A, effects));
        if remove {
            let exiled = g
                .move_object(id, Zone::Exile, EventCause::from_game_rule())
                .unwrap();
            resolve(&mut g);
            assert_eq!(g.exile, vec![exiled]);
            assert_eq!(g.players[0].library, vec![card]);
            assert!(g.players[0].graveyard.is_empty());
        } else {
            resolve(&mut g);
            assert_eq!(g.battlefield.len(), 1);
            assert_ne!(g.battlefield[0], id);
            assert_eq!(
                g.object(g.battlefield[0]).unwrap().name,
                "Mirror-Mad Phantasm"
            );
        }
    }
}

#[test]
fn phase_rules_kheru_exiles_and_grants_cast_permission() {
    let kheru = compile(
        "Kheru Spellsnatcher",
        "Mana cost: {3}{U}\nType: Creature — Snake Wizard\nPower/Toughness: 3/3\nMorph {4}{U}{U}\nWhen this creature is turned face up, counter target spell. If that spell is countered this way, exile it instead of putting it into its owner's graveyard. You may cast that card without paying its mana cost for as long as it remains exiled.",
        false,
    )
    .unwrap();
    let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
    let id = bears_on_stack(&mut g);
    let source = g.create_object_from_definition(&kheru, A, Zone::Battlefield);
    let trigger = g
        .object(source)
        .unwrap()
        .abilities
        .iter()
        .find_map(|a| match &a.kind {
            AbilityKind::Triggered(t) => Some(t.effects.clone()),
            _ => None,
        })
        .unwrap();
    g.push_to_stack(StackEntry::ability(source, A, trigger).with_targets(vec![Target::Object(id)]));
    resolve(&mut g);
    assert_eq!(g.exile.len(), 1);
    assert_eq!(g.object(g.exile[0]).unwrap().name, "Grizzly Bears");
    assert_eq!(
        g.effect_store
            .grant_registry
            .granted_alternative_casts_for_card(&g, g.exile[0], Zone::Exile, A)
            .len(),
        1
    );
}
