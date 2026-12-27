//! Control may change without moving the object. Contrast effects fixed on
//! resolution with continuous requirements, activations, and enchant legality.
use super::*;
use ironsmith::{
    LegalAction, ManaSymbol, StackEntry, Subtype, Target,
    decision::SelectFirstDecisionMaker,
    game_loop::{
        build_target_assignments, extract_target_requirements_from_program_with_modes,
        resolve_stack_entry_with,
    },
    object::AttachmentTarget,
    static_abilities::StaticAbilityId as Keyword,
    turn::execute_cleanup_step,
};

fn body(g: &mut GameState, player: PlayerId) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Subject")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(3, 4))
        .build();
    g.create_object_from_definition(&d, player, Zone::Battlefield)
}

fn resolve(g: &mut GameState, id: usize, targets: &[ObjectId]) {
    let d = card(id);
    let spell = g.create_object_from_definition(&d, A, Zone::Stack);
    let mut e = StackEntry::new(spell, A);
    if matches!(id, 20988 | 39874) {
        // Casting publishes X on the spell for target selection and on the entry for resolution.
        g.object_mut(spell).unwrap().x_value = Some(0);
        e.x_value = Some(0);
    }
    g.refresh_continuous_state().unwrap();
    e.targets = targets.iter().copied().map(Target::Object).collect();
    let reqs = extract_target_requirements_from_program_with_modes(
        g,
        d.spell_effect.as_ref().unwrap(),
        A,
        Some(spell),
        None,
    );
    e.target_assignments = build_target_assignments(&reqs, &e.targets, 0).unwrap();
    g.push_to_stack(e);
    resolve_stack_entry_with(g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
    g.refresh_continuous_state().unwrap();
}

fn fixed_set(id: usize, p: i32, t: i32, keyword: Option<Keyword>) {
    let mut g = game();
    let (affected, other) = if p < 0 { (B, A) } else { (A, B) };
    let original = body(&mut g, affected);
    let late = body(&mut g, other);
    resolve(&mut g, id, &[]);
    let check = |state: &GameState, obj: ObjectId, bonus: bool| {
        let (dp, dt) = if bonus { (p, t) } else { (0, 0) };
        assert_eq!(
            (state.calculated_power(obj), state.calculated_toughness(obj)),
            (Some(3 + dp), Some(4 + dt))
        );
        if let Some(k) = keyword {
            assert_eq!(state.current_has_static_ability_id(obj, k), bonus);
        }
    };
    check(&g, original, true);
    check(&g, late, false);
    g.set_current_controller(original, other).unwrap();
    g.set_current_controller(late, affected).unwrap();
    assert_eq!(g.current_controller(original), Some(other));
    assert_eq!(g.current_controller(late), Some(affected));
    let new = body(&mut g, affected);
    g.refresh_continuous_state().unwrap();
    check(&g, original, true);
    check(&g, late, false);
    check(&g, new, false);
    execute_cleanup_step(&mut g);
    check(&g, original, false);
}

fn attach(g: &mut GameState, source: ObjectId, host: ObjectId) {
    assert!(g.attach_object_to_target(source, AttachmentTarget::Object(host)));
    g.refresh_continuous_state().unwrap();
}
fn attached(g: &GameState, source: ObjectId, host: ObjectId, player: PlayerId) {
    assert_eq!(g.current_controller(source), Some(player));
    assert_eq!(
        g.object(source).unwrap().attached_to,
        Some(AttachmentTarget::Object(host))
    );
}

fn illegal_aura(id: usize) {
    let mut base = game();
    let opponent = id == 15714;
    let host = body(&mut base, if opponent { B } else { A });
    let aura = base.create_object_from_definition(&card(id), A, Zone::Battlefield);
    attach(&mut base, aura, host);
    for change in [0, 1, 2, 3] {
        let mut g = base.clone();
        if change & 1 != 0 {
            g.set_current_controller(host, if opponent { A } else { B })
                .unwrap();
        }
        if change & 2 != 0 {
            g.set_current_controller(aura, B).unwrap();
        }
        ironsmith::apply_state_based_actions(&mut g).unwrap();
        if change == 1 || change == 2 {
            assert!(!g.battlefield.contains(&aura));
            let grave = &g.player(A).unwrap().graveyard;
            assert_eq!(grave.len(), 1, "aura must go to its owner");
            assert!(g.battlefield.contains(&host));
        } else {
            attached(&g, aura, host, if change == 0 { A } else { B });
        }
    }
}

fn available(g: &mut GameState, player: PlayerId, source: ObjectId) -> usize {
    g.turn.priority_player = Some(player);
    ironsmith::compute_legal_actions(g, player)
        .unwrap()
        .iter()
        .filter(|action| matches!(action,LegalAction::ActivateAbility{source:id,..} if *id==source))
        .count()
}
fn activation(id: usize, granted: bool) {
    let mut g = game();
    let host = body(&mut g, A);
    let aura = g.create_object_from_definition(&card(id), A, Zone::Battlefield);
    attach(&mut g, aura, host);
    g.set_current_controller(host, B).unwrap();
    attached(&g, aura, host, A);
    for player in [A, B] {
        for color in [ManaSymbol::Blue, ManaSymbol::Green, ManaSymbol::Red] {
            g.player_mut(player).unwrap().mana_pool.add(color, 5);
        }
        let n = if id == 25066 { 2 } else { 1 };
        assert_eq!(
            available(&mut g, player, aura),
            if !granted && player == A { n } else { 0 },
            "aura actions for {player:?}"
        );
        assert_eq!(
            available(&mut g, player, host),
            if granted && player == B { n } else { 0 },
            "host actions for {player:?}"
        );
    }
}

// Include both an unrestricted Aura and an Equipment. Neither automatically
// changes controller or detaches when the host changes hands.
fn dressed(g: &mut GameState) -> (ObjectId, ObjectId, ObjectId) {
    let d = CardDefinitionBuilder::new(CardId::new(), "Healer")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(3, 4))
        .with_tap_ability(vec![ironsmith::Effect::gain_life(1)])
        .build();
    let host = g.create_object_from_definition(&d, B, Zone::Battlefield);
    let aura = g.create_object_from_definition(&card(23927), B, Zone::Battlefield);
    let equipment = CardDefinitionBuilder::new(CardId::new(), "Equipment")
        .card_types(vec![CardType::Artifact])
        .subtypes(vec![Subtype::Equipment])
        .build();
    let eq = g.create_object_from_definition(&equipment, B, Zone::Battlefield);
    attach(g, aura, host);
    attach(g, eq, host);
    (host, aura, eq)
}
fn control_aura(id: usize) {
    let mut g = game();
    let (host, aura, eq) = dressed(&mut g);
    if matches!(id, 18482 | 20962) {
        g.tap(host);
    }
    let target = if matches!(id, 12767 | 62577) {
        aura
    } else {
        host
    };
    let source = g.create_object_from_definition(&card(id), A, Zone::Battlefield);
    attach(&mut g, source, target);
    assert_eq!(g.current_controller(target), Some(A));
    if id == 18482 {
        g.untap(host);
    }
    ironsmith::apply_state_based_actions(&mut g).unwrap();
    attached(&g, source, target, A);
    assert_eq!(
        g.current_controller(host),
        Some(if target == host { A } else { B })
    );
    attached(&g, aura, host, if target == host { B } else { A });
    attached(&g, eq, host, B);
    if matches!(id, 18481 | 18482) {
        assert!(!g.is_tapped(host));
    }
}

fn exchange(id: usize) {
    for same in [false, true] {
        let mut g = GameState::new(vec!["Alice".into(), "Bob".into(), "Carol".into()], 20);
        g.turn.active_player = A;
        g.turn.phase = Phase::FirstMain;
        g.turn.priority_player = Some(A);
        let other = if same { B } else { PlayerId(2) };
        let first = body(&mut g, B);
        let second = body(&mut g, other);
        let third = body(&mut g, A);
        let before = g.all_continuous_effects().len();
        resolve(&mut g, id, &[first, second]);
        if same {
            assert_eq!(
                g.all_continuous_effects().len(),
                before,
                "an impossible exchange should not create control effects"
            );
        }
        assert_eq!(g.current_controller(first), Some(other));
        assert_eq!(g.current_controller(second), Some(B));
        assert_eq!(g.current_controller(third), Some(A));
    }
}

fn theft(id: usize) {
    let mut g = game();
    let (host, aura, eq) = dressed(&mut g);
    let temporary = matches!(id, 472 | 40539 | 40968);
    g.remove_summoning_sickness(host);
    if temporary || matches!(id, 34316 | 34317) {
        g.tap(host);
    }
    resolve(&mut g, id, &[host]);
    assert_eq!(g.current_controller(host), Some(A));
    attached(&g, aura, host, B);
    attached(&g, eq, host, B);
    if temporary || matches!(id, 34316 | 34317) {
        assert!(!g.is_tapped(host));
        assert_eq!(
            ironsmith::can_attack(g.object(host).unwrap(), &g),
            temporary
        );
    }
    if id == 34317 {
        assert_eq!(available(&mut g, A, host), 0);
        g.add_counters(host, CounterType::Haste, 1).unwrap();
        g.refresh_continuous_state().unwrap();
        assert!(ironsmith::can_attack(g.object(host).unwrap(), &g));
        assert_eq!(available(&mut g, A, host), 1);
    }
    if id == 40968 {
        assert_eq!(g.calculated_power(host), Some(4));
    }
    execute_cleanup_step(&mut g);
    assert_eq!(
        g.current_controller(host),
        Some(if temporary { B } else { A })
    );
    if id == 40968 {
        assert_eq!(
            g.object(host)
                .unwrap()
                .counters
                .get(&CounterType::PlusOnePlusOne),
            Some(&1)
        );
    }
    if temporary {
        assert!(!g.current_has_static_ability_id(host, Keyword::Haste));
    }
}

#[test]
fn r5137() {
    // Banners Raised
    fixed_set(5137, 1, 0, None);
}

#[test]
fn r10992() {
    // Charge
    fixed_set(10992, 1, 1, None);
}

#[test]
fn r27373() {
    // Glorious Charge
    fixed_set(27373, 1, 1, None);
}

#[test]
fn r51844() {
    // Rallying Roar
    fixed_set(51844, 1, 1, None);
}

#[test]
fn r13761() {
    // Cower in Fear
    fixed_set(13761, -1, -1, None);
}

#[test]
fn r40450() {
    // Make Obsolete
    fixed_set(40450, -1, -1, None);
}

#[test]
fn r63650() {
    // Suffocating Fumes
    fixed_set(63650, -1, -1, None);
}

#[test]
fn r21560() {
    // Ethereal Guidance
    fixed_set(21560, 2, 1, None);
}

#[test]
fn r47516() {
    // Overcome
    fixed_set(47516, 2, 2, Some(Keyword::Trample));
}

#[test]
fn r47577() {
    // Overrun
    fixed_set(47577, 3, 3, Some(Keyword::Trample));
}

#[test]
fn r49952() {
    // Preposterous Proportions
    fixed_set(49952, 10, 10, Some(Keyword::Vigilance));
}

#[test]
fn r51834() {
    // Rally the Peasants
    fixed_set(51834, 2, 0, None);
}

#[test]
fn r54006() {
    // Righteous Charge
    fixed_set(54006, 2, 2, None);
}

#[test]
fn r65977() {
    // Tenacity
    fixed_set(65977, 1, 1, Some(Keyword::Lifelink));
}

#[test]
fn r69309() {
    // Tower Defense
    fixed_set(69309, 0, 5, Some(Keyword::Reach));
}

#[test]
fn r9930() {
    // Cartouche of Ambition
    illegal_aura(9930);
}

#[test]
fn r15714() {
    // Dead Man's Chest
    illegal_aura(15714);
}

#[test]
fn r16469() {
    // Demonic Appetite
    illegal_aura(16469);
}

#[test]
fn r19160() {
    // Dying Wish
    illegal_aura(19160);
}

#[test]
fn r24179() {
    // Flamespeaker's Will
    illegal_aura(24179);
}

#[test]
fn r32973() {
    // Inferno Fist
    illegal_aura(32973);
}

#[test]
fn r43681() {
    // Mortal Obstinacy
    illegal_aura(43681);
}

#[test]
fn r43934() {
    // Murder Investigation
    illegal_aura(43934);
}

#[test]
fn r13762() {
    // Crab Umbra
    activation(13762, false);
}

#[test]
fn r16862() {
    // Deviant Glee
    activation(16862, true);
}

#[test]
fn r23927() {
    // Firebreathing
    activation(23927, false);
}

#[test]
fn r25066() {
    // Freed from the Real
    activation(25066, false);
}

#[test]
fn r50901() {
    // Pursuit of Flight
    activation(50901, true);
}

#[test]
fn r56357() {
    // Savage Silhouette
    activation(56357, true);
}

#[test]
fn r58636() {
    // Shiv's Embrace
    activation(58636, false);
}

#[test]
fn r12766() {
    // Confiscate
    control_aura(12766);
}

#[test]
fn r12767() {
    // Confiscate
    control_aura(12767);
}

#[test]
fn r18481() {
    // Dream Leash
    control_aura(18481);
}

#[test]
fn r18482() {
    // Dream Leash
    control_aura(18482);
}

#[test]
fn r20902() {
    // Enslave
    control_aura(20902);
}

#[test]
fn r20962() {
    // Enthralling Hold
    control_aura(20962);
}

#[test]
fn r62577() {
    // Steal Enchantment
    control_aura(62577);
}

#[test]
fn r54715() {
    // Role Reversal
    exchange(54715);
}

#[test]
fn r54718() {
    // Role Reversal
    exchange(54718);
}

#[test]
fn r58527() {
    // Shifting Loyalties
    exchange(58527);
}

#[test]
fn r64641() {
    // Switcheroo
    exchange(64641);
}

#[test]
fn r472() {
    // Act of Aggression
    theft(472);
}

#[test]
fn r20988() {
    // Entrancing Melody
    theft(20988);
}

#[test]
fn r34316() {
    // Invoke the Winds
    theft(34316);
}

#[test]
fn r34317() {
    // Invoke the Winds
    theft(34317);
}

#[test]
fn r36389() {
    // Kefnet's Last Word
    theft(36389);
}

#[test]
fn r36394() {
    // Kefnet's Last Word
    theft(36394);
}

#[test]
fn r39874() {
    // Lullmage's Domination
    theft(39874);
}

#[test]
fn r40539() {
    // Malevolent Whispers
    theft(40539);
}

#[test]
fn r40968() {
    // Mark of Mutiny
    theft(40968);
}
