//! CR 508–509. Probe proposed declarations, including legal controls,
//! rather than just asking whether the compiled definition has a keyword.
use super::*;
use ironsmith::{
    Ability, AttackTarget, AttackerDeclaration, AttackerInfo, BlockerDeclaration, CombatState,
    ManaCost, ManaSymbol, StaticAbility, Step, Supertype, TriggerQueue,
    game_loop::{apply_blocker_declarations, preview_attack_cost_needs_mana_window},
    object::AttachmentTarget,
};

fn combat_game(step: Step) -> GameState {
    let mut g = game();
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(step);
    g
}

fn attach(g: &mut GameState, source: ObjectId, host: ObjectId) {
    assert!(g.attach_object_to_target(source, AttachmentTarget::Object(host)));
}

fn required_attack(id: usize) {
    let mut g = combat_game(Step::DeclareAttackers);
    let source = g.create_object_from_definition(&card(id), A, Zone::Battlefield);
    let attacker = match id {
        25468 | 29324 | 32934 | 40022 | 69206 => {
            let host = creature(&mut g, "Host", 3, 3);
            attach(&mut g, source, host);
            host
        }
        _ => source,
    };
    g.remove_summoning_sickness(attacker);
    g.refresh_continuous_state().unwrap();
    let combat = CombatState::default();
    let attack = [AttackerDeclaration {
        creature: attacker,
        target: AttackTarget::Player(B),
    }];
    let preview = |state: &GameState, declarations: &[AttackerDeclaration]| {
        preview_attack_cost_needs_mana_window(state, &combat, declarations)
    };

    assert!(!preview(&g, &attack).expect("ordinary attack must be legal"));
    assert!(
        preview(&g, &[]).is_err(),
        "a free attack cannot be declined"
    );
    g.tap(attacker);
    g.refresh_continuous_state().unwrap();
    assert!(
        preview(&g, &attack).is_err(),
        "a tapped creature cannot attack"
    );
    preview(&g, &[]).expect("a tapped creature need not attack");

    // Make payment possible: omitting the attacker is optional even if the
    // active player already has the necessary mana in their pool.
    g.untap(attacker);
    let tax = ironsmith_compiler_runtime::compile_to_runtime_definition(
        "Propaganda",
        "Mana cost: {2}{U}\nType: Enchantment\nCreatures can't attack you unless their controller pays {2} for each creature they control that's attacking you.",
        false,
    ).unwrap();
    g.create_object_from_definition(&tax, B, Zone::Battlefield);
    g.player_mut(A)
        .unwrap()
        .mana_pool
        .add(ManaSymbol::Colorless, 2);
    g.refresh_continuous_state().unwrap();
    assert!(
        preview(&g, &attack).expect("taxed attack should be legal"),
        "attack must incur a cost"
    );
    preview(&g, &[]).expect("payment to satisfy a requirement is optional");
}

fn legal_blocks(g: &GameState, attackers: &[ObjectId], pairs: &[(ObjectId, ObjectId)]) -> bool {
    let mut combat = CombatState::default();
    combat
        .attackers
        .extend(attackers.iter().map(|&creature| AttackerInfo {
            creature,
            target: AttackTarget::Player(B),
        }));
    let blocks = pairs
        .iter()
        .map(|&(blocker, blocking)| BlockerDeclaration { blocker, blocking })
        .collect::<Vec<_>>();
    let mut state = g.clone();
    state.refresh_continuous_state().unwrap();
    apply_blocker_declarations(
        &mut state,
        &mut combat,
        &mut TriggerQueue::new(),
        &blocks,
        B,
    )
    .is_ok()
}

fn vanilla(g: &mut GameState) -> ObjectId {
    let def = CardDefinitionBuilder::new(CardId::new(), "Blocker")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    g.create_object_from_definition(&def, B, Zone::Battlefield)
}

fn menace(id: usize) {
    let mut g = combat_game(Step::DeclareBlockers);
    let source = g.create_object_from_definition(&card(id), A, Zone::Battlefield);
    let attacker = match id {
        54877 | 75812 => {
            let host = creature(&mut g, "Host", 2, 2);
            attach(&mut g, source, host);
            host
        }
        _ => source,
    };
    let one = [(vanilla(&mut g), attacker)];
    let two = [one[0], (vanilla(&mut g), attacker)];
    assert!(
        legal_blocks(&g, &[attacker], &one),
        "single block before menace"
    );
    assert!(!legal_blocks(&g, &[attacker], &two), "at most one blocker");
    g.add_counters(attacker, CounterType::Menace, 1).unwrap();
    assert!(!legal_blocks(&g, &[attacker], &one), "menace rules out one");
    assert!(
        !legal_blocks(&g, &[attacker], &two),
        "restriction still rules out two"
    );
    assert!(
        legal_blocks(&g, &[attacker], &[]),
        "leaving it unblocked is legal"
    );
}

fn cumulative(id: usize) {
    let mut g = combat_game(Step::DeclareBlockers);
    let blocker = if id == 24809 {
        g.create_object_from_definition(&card(id), B, Zone::Battlefield)
    } else {
        vanilla(&mut g)
    };
    let attackers = [1, 2, 3, 4].map(|_| creature(&mut g, "Attacker", 2, 2));
    let blocks = attackers.map(|attacker| (blocker, attacker));
    if id == 10493 {
        g.add_counters(blocker, CounterType::PlusOnePlusOne, 2)
            .unwrap();
    }
    for copies in 1..=2 {
        match id {
            24809 if copies == 1 => (), // The Interceptor's own ability.
            24809 => {
                g.create_object_from_definition(&card(31039), B, Zone::Battlefield);
            }
            _ => {
                let source = g.create_object_from_definition(&card(id), B, Zone::Battlefield);
                if matches!(id, 19385 | 34326 | 72135) {
                    attach(&mut g, source, blocker);
                }
            }
        }
        assert!(
            legal_blocks(&g, &attackers, &blocks[..copies + 1]),
            "{copies} abilities should grant {copies} extra blocks"
        );
        assert!(
            !legal_blocks(&g, &attackers, &blocks[..copies + 2]),
            "one block beyond the limit"
        );
    }
}

// Test the blocking clause specifically. Both candidate blockers can fly,
// isolating protection from Horizon Drake's own flying restriction.
fn protection(id: usize) {
    let mut g = combat_game(Step::DeclareBlockers);
    let attacker = g.create_object_from_definition(&card(id), A, Zone::Battlefield);
    for protected in [false, true] {
        let mut types = vec![CardType::Creature];
        let mut supertypes = vec![];
        let mut mana = 2;
        if protected {
            match id {
                31464 => types.push(CardType::Land),
                42915 => mana = 3,
                44312 | 65712 => types.push(CardType::Artifact),
                49511 => types.push(CardType::Enchantment),
                54789 => supertypes.push(Supertype::Snow),
                _ => unreachable!(),
            }
        }
        let def = CardDefinitionBuilder::new(CardId::new(), "Flying blocker")
            .card_types(types)
            .supertypes(supertypes)
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Generic(mana)]]))
            .power_toughness(PowerToughness::fixed(2, 2))
            .with_ability(Ability::static_ability(StaticAbility::flying()))
            .build();
        let blocker = g.create_object_from_definition(&def, B, Zone::Battlefield);
        assert_eq!(
            legal_blocks(&g, &[attacker], &[(blocker, attacker)]),
            !protected,
            "protection applies: {protected}"
        );
    }
}

#[test]
fn r1391() {
    // Akoum Firebird
    required_attack(1391);
}

#[test]
fn r1783() {
    // Alpine Guide
    required_attack(1783);
}

#[test]
fn r1902() {
    // Amarant Coral
    required_attack(1902);
}

#[test]
fn r2494() {
    // Anje's Ravager
    required_attack(2494);
}

#[test]
fn r5319() {
    // Barricade Breaker
    required_attack(5319);
}

#[test]
fn r6141() {
    // Berserkers of Blood Ridge
    required_attack(6141);
}

#[test]
fn r15303() {
    // Daring Fiendbonder
    required_attack(15303);
}

#[test]
fn r15446() {
    // Darksteel Juggernaut
    required_attack(15446);
}

#[test]
fn r15909() {
    // Deathbellow Raider
    required_attack(15909);
}

#[test]
fn r24119() {
    // Flameborn Hellion
    required_attack(24119);
}

#[test]
fn r24191() {
    // Flamewake Phoenix
    required_attack(24191);
}

#[test]
fn r25275() {
    // Frontline Rebel
    required_attack(25275);
}

#[test]
fn r25468() {
    // Furor of the Bitten
    required_attack(25468);
}

#[test]
fn r29324() {
    // Guise of Fire
    required_attack(29324);
}

#[test]
fn r32583() {
    // Impetuous Sunchaser
    required_attack(32583);
}

#[test]
fn r32934() {
    // Infectious Bloodlust
    required_attack(32934);
}

#[test]
fn r33221() {
    // Insatiable Gorgers
    required_attack(33221);
}

#[test]
fn r35568() {
    // Juggernaut
    required_attack(35568);
}

#[test]
fn r40022() {
    // Lust for War
    required_attack(40022);
}

#[test]
fn r40241() {
    // Mage-Ring Bully
    required_attack(40241);
}

#[test]
fn r40724() {
    // Manticore Eternal
    required_attack(40724);
}

#[test]
fn r42757() {
    // Mishra's Juggernaut
    required_attack(42757);
}

#[test]
fn r51914() {
    // Ramroller
    required_attack(51914);
}

#[test]
fn r52586() {
    // Reckless Brute
    required_attack(52586);
}

#[test]
fn r52712() {
    // Red Herring
    required_attack(52712);
}

#[test]
fn r55077() {
    // Rubblebelt Recluse
    required_attack(55077);
}

#[test]
fn r55265() {
    // Ruric Thar, the Unbowed
    required_attack(55265);
}

#[test]
fn r69206() {
    // Tormentor's Trident
    required_attack(69206);
}

#[test]
fn r69249() {
    // Toski, Bearer of Secrets
    required_attack(69249);
}

#[test]
fn r70852() {
    // Ulamog's Crusher
    required_attack(70852);
}

#[test]
fn r72036() {
    // Valley Dasher
    required_attack(72036);
}

#[test]
fn r8690() {
    // Bristling Boar
    menace(8690);
}

#[test]
fn r55526() {
    // Safewright Cavalry
    menace(55526);
}

#[test]
fn r64049() {
    // Sunder Shaman
    menace(64049);
}

#[test]
fn r65021() {
    // Tahngarth, First Mate
    menace(65021);
}

#[test]
fn r73013() {
    // Vigorspore Wurm
    menace(73013);
}

#[test]
fn r75812() {
    // Wolfrider's Saddle
    menace(75812);
}

#[test]
fn r54877() {
    // Rope
    menace(54877);
}

#[test]
fn r10493() {
    // Cenn's Tactician
    cumulative(10493);
}

#[test]
fn r19385() {
    // Echo Circlet
    cumulative(19385);
}

#[test]
fn r24809() {
    // Foriysian Interceptor
    cumulative(24809);
}

#[test]
fn r31039() {
    // High Ground
    cumulative(31039);
}

#[test]
fn r34326() {
    // Iona's Blessing
    cumulative(34326);
}

#[test]
fn r72135() {
    // Vanguard's Shield
    cumulative(72135);
}

#[test]
fn r31464() {
    // Horizon Drake
    protection(31464);
}

#[test]
fn r42915() {
    // Mistmeadow Skulk
    protection(42915);
}

#[test]
fn r44312() {
    // Nacatl Savage
    protection(44312);
}

#[test]
fn r49511() {
    // Polis Crusher
    protection(49511);
}

#[test]
fn r54789() {
    // Ronom Hulk
    protection(54789);
}

#[test]
fn r65712() {
    // Tel-Jilad Fallen
    protection(65712);
}
