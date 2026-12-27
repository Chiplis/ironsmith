use super::*;
use Subtype::{Desert, Forest, Island, Mountain, Plains, Swamp};
use ironsmith::{
    ChooseSpec, Effect, EffectContext, LegalAction, ObjectFilter, Subtype, Supertype,
    compute_legal_actions,
    decision::SelectFirstDecisionMaker,
    game_state::StackEntry,
    special_actions::{SpecialAction, perform},
};

fn land(name: &str, types: &[Subtype]) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .card_types(vec![CardType::Land])
        .subtypes(types.to_vec())
        .build()
}

fn can_play(g: &GameState, land_id: ObjectId) -> bool {
    compute_legal_actions(g, A)
        .unwrap()
        .contains(&LegalAction::PlayLand { land_id })
}

fn play(g: &mut GameState, card_id: ObjectId) -> ObjectId {
    let stable = g.object(card_id).unwrap().stable_id;
    perform(
        SpecialAction::PlayLand { card_id },
        g,
        A,
        &mut SelectFirstDecisionMaker,
    )
    .unwrap();
    let entered = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(entered).unwrap().zone, Zone::Battlefield);
    entered
}

// Test both sides of the boundary with a land play still available.
// A grant must not allow plays during combat or in response to a spell.
fn check_timing(g: &mut GameState, source: ObjectId, target: ObjectId, allowance: u32) {
    g.refresh_continuous_state().unwrap();
    g.player_mut(A).unwrap().lands_played_this_turn = allowance - 1;
    assert!(can_play(g, target), "last permitted land must be playable");
    g.turn.priority_player = Some(B);
    assert!(!can_play(g, target), "opponent has priority");
    g.turn.priority_player = Some(A);
    g.turn.active_player = B;
    assert!(!can_play(g, target), "opponent's turn");
    g.turn.active_player = A;
    g.turn.phase = Phase::Combat;
    assert!(!can_play(g, target), "combat");
    g.turn.phase = Phase::NextMain;
    g.stack
        .push(StackEntry::ability(source, A, vec![Effect::gain_life(1)]));
    assert!(!can_play(g, target), "stack occupied");
    g.stack.pop();
    assert!(can_play(g, target), "second main phase");
    g.player_mut(A).unwrap().lands_played_this_turn = allowance;
    assert!(!can_play(g, target), "limit of {allowance} exhausted");
}

fn cumulative(id: usize, second: usize, allowance: u32) {
    let mut g = game();
    let target = g.create_object_from_definition(&land("Probe", &[]), A, Zone::Hand);
    let source = g.create_object_from_definition(&card(id), A, Zone::Battlefield);
    g.refresh_continuous_state().unwrap();
    g.player_mut(A).unwrap().lands_played_this_turn = allowance - 1;
    assert!(!can_play(&g, target), "second grant required");
    g.create_object_from_definition(&card(second), A, Zone::Battlefield);
    check_timing(&mut g, source, target, allowance);
}

#[test]
fn r26420() {
    let mut g = game();
    let target = g.create_object_from_definition(&land("Probe", &[]), A, Zone::Hand);
    let source = g.create_object_from_definition(&card(26420), B, Zone::Battlefield);
    check_timing(&mut g, source, target, 2);
}
#[test]
fn r740() {
    cumulative(740, 22068, 3);
}
#[test]
fn r4787() {
    cumulative(4787, 60703, 4);
}
#[test]
fn r9733() {
    cumulative(9733, 22068, 3);
}
#[test]
fn r10025() {
    cumulative(10025, 10025, 3);
}
#[test]
fn r18776() {
    cumulative(18776, 18776, 3);
}
#[test]
fn r22068() {
    cumulative(22068, 22068, 3);
}
#[test]
fn r31719() {
    cumulative(31719, 22068, 3);
}
#[test]
fn r32140() {
    cumulative(32140, 22068, 3);
}
#[test]
fn r39552() {
    cumulative(39552, 22068, 3);
}
#[test]
fn r60703() {
    cumulative(60703, 60703, 3);
}
#[test]
fn r62963() {
    cumulative(62963, 62963, 3);
}
#[test]
fn r66392() {
    cumulative(66392, 22068, 3);
}
#[test]
fn r74675() {
    cumulative(74675, 74675, 3);
}
#[test]
fn r76691() {
    cumulative(76691, 22068, 3);
}

// Test an actual land play from the alternate zone, including consumption
// of the ordinary land allowance, separately from action discovery.
fn permission(id: usize, zone: Zone, subtype: Subtype, allowance: u32) {
    let mut g = game();
    if id == 72728 {
        g.create_object_from_definition(&land("Opponent land", &[]), B, Zone::Battlefield);
    }
    let target = g.create_object_from_definition(&land("Probe", &[subtype]), A, zone);
    assert!(!can_play(&g, target), "no permission yet");
    let source = g.create_object_from_definition(&card(id), A, Zone::Battlefield);
    check_timing(&mut g, source, target, allowance);
    g.player_mut(A).unwrap().lands_played_this_turn = allowance - 1;
    play(&mut g, target);
    assert_eq!(g.player(A).unwrap().lands_played_this_turn, allowance);
}
#[test]
fn r2195() {
    permission(2195, Zone::Graveyard, Forest, 1);
}
#[test]
fn r4247() {
    permission(4247, Zone::Library, Forest, 1);
}
#[test]
fn r7618() {
    permission(7618, Zone::Library, Forest, 1);
}
#[test]
fn r12749() {
    permission(12749, Zone::Graveyard, Forest, 1);
}
#[test]
fn r13597() {
    permission(13597, Zone::Library, Forest, 1);
}
#[test]
fn r14166() {
    permission(14166, Zone::Graveyard, Forest, 1);
}
#[test]
fn r22022() {
    permission(22022, Zone::Library, Forest, 1);
}
#[test]
fn r25521() {
    permission(25521, Zone::Library, Forest, 1);
}
#[test]
fn r30145() {
    permission(30145, Zone::Graveyard, Desert, 1);
}
#[test]
fn r32139() {
    permission(32139, Zone::Graveyard, Forest, 2);
}
#[test]
fn r43884() {
    permission(43884, Zone::Graveyard, Forest, 1);
}
#[test]
fn r47028() {
    permission(47028, Zone::Library, Forest, 2);
}
#[test]
fn r48459() {
    permission(48459, Zone::Graveyard, Forest, 1);
}
#[test]
fn r51921() {
    permission(51921, Zone::Graveyard, Forest, 1);
}
#[test]
fn r64951() {
    permission(64951, Zone::Graveyard, Forest, 1);
}
#[test]
fn r68786() {
    permission(68786, Zone::Graveyard, Forest, 1);
}
#[test]
fn r72728() {
    permission(72728, Zone::Library, Forest, 1);
}
#[test]
fn r76666() {
    permission(76666, Zone::Graveyard, Forest, 1);
}

// Resolve actual object selections, distinguishing a basic land type
// from the Basic supertype. Both candidates share the first subtype.
fn dual(id: usize, first: Subtype, second: Subtype) {
    let mut g = game();
    let basic = CardDefinitionBuilder::new(CardId::new(), "Basic control")
        .card_types(vec![CardType::Land])
        .supertypes(vec![Supertype::Basic])
        .subtypes(vec![first])
        .build();
    let basic = g.create_object_from_definition(&basic, A, Zone::Battlefield);
    let dual = g.create_object_from_definition(&card(id), A, Zone::Battlefield);
    let select = |filter| {
        ironsmith::effects::helpers::resolve_objects_from_spec(
            &g,
            &ChooseSpec::All(filter),
            &EffectContext::new_default(dual, A),
        )
        .unwrap()
    };
    let both = select(ObjectFilter::land().with_subtype(first));
    assert!(both.contains(&dual) && both.contains(&basic));
    assert_eq!(
        select(ObjectFilter::land().with_subtype(second)),
        vec![dual]
    );
    assert_eq!(
        select(ObjectFilter::land().with_supertype(Supertype::Basic)),
        vec![basic]
    );
    assert_eq!(
        select(
            ObjectFilter::land()
                .with_subtype(first)
                .with_supertype(Supertype::Basic)
        ),
        vec![basic]
    );
    assert_eq!(select(ObjectFilter::land().nonbasic()), vec![dual]);
}

#[test]
fn r7050() {
    dual(7050, Swamp, Mountain);
}
#[test]
fn r9647() {
    dual(9647, Forest, Plains);
}
#[test]
fn r12095() {
    dual(12095, Island, Mountain);
}
#[test]
fn r19460() {
    dual(19460, Plains, Swamp);
}
#[test]
fn r23445() {
    dual(23445, Swamp, Forest);
}
#[test]
fn r51467() {
    dual(51467, Mountain, Plains);
}
#[test]
fn r65804() {
    dual(65804, Forest, Plains);
}
#[test]
fn r70089() {
    dual(70089, Swamp, Mountain);
}
#[test]
fn r70095() {
    dual(70095, Plains, Island);
}
#[test]
fn r70099() {
    dual(70099, Mountain, Plains);
}
#[test]
fn r70101() {
    dual(70101, Island, Swamp);
}
#[test]
fn r70103() {
    dual(70103, Forest, Island);
}

// The name alone is insufficient. Each independently matching subtype on
// a nonbasic land suffices, even if the land has a second, unrelated type.
fn check_land(id: usize, first: Subtype, second: Subtype) {
    let def = card(id);
    for (name, types, tapped) in [
        (format!("{first:?}"), vec![Desert], true),
        ("Nonbasic A".into(), vec![first, Desert], false),
        ("Nonbasic B".into(), vec![second, Desert], false),
    ] {
        let mut g = game();
        g.create_object_from_definition(&land(&name, &types), A, Zone::Battlefield);
        let target = g.create_object_from_definition(&def, A, Zone::Hand);
        let entered = play(&mut g, target);
        assert_eq!(
            g.is_tapped(entered),
            tapped,
            "controlled {name} with types {types:?}"
        );
    }
}
#[test]
fn r18259() {
    check_land(18259, Swamp, Mountain);
}
#[test]
fn r18681() {
    check_land(18681, Island, Swamp);
}
#[test]
fn r27007() {
    check_land(27007, Plains, Island);
}
#[test]
fn r54832() {
    check_land(54832, Mountain, Forest);
}
#[test]
fn r64140() {
    check_land(64140, Forest, Plains);
}
