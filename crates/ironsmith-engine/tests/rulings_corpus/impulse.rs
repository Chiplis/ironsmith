//! Begin at the named spell/ability's resolution, except for conditions on
//! attack declarations, which start with real declarations.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerDeclaration, ChooseSpec, CombatState, Effect, EffectContext,
    LegalAction, ManaCost, ManaSymbol, StackEntry, Step, Subtype, Target, TriggerQueue, Until,
    decision::SelectFirstDecisionMaker as First,
    game_loop::{put_triggers_on_stack_with_dm, resolve_stack_entry_with},
};

fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
    g.turn.priority_player = Some(A);
}
fn stage(g: &mut GameState, src: ObjectId, k: &str) {
    let targets = if matches!(
        k,
        "kanzashi" | "bolas" | "court" | "gonti" | "siphon" | "taste"
    ) {
        vec![Target::Player(B)]
    } else {
        vec![]
    };
    let mut entry = if matches!(k, "wishes" | "escape" | "siphon" | "taste") {
        StackEntry::new(src, A)
    } else {
        let activated = matches!(
            k,
            "caravan"
                | "horn"
                | "oracle"
                | "hedron"
                | "tuskeri"
                | "vault"
                | "kanzashi"
                | "golos"
                | "magus"
                | "bolas"
                | "breya"
                | "bottle"
                | "nivix"
                | "amulet"
        );
        let mut abilities = g
            .current_abilities(src)
            .unwrap()
            .into_iter()
            .enumerate()
            .filter_map(|(i, a)| match a.kind {
                AbilityKind::Triggered(t) if !activated => Some((i, t.effects)),
                AbilityKind::Activated(t) if activated => Some((i, t.effects)),
                _ => None,
            });
        let (i, p) = if matches!(k, "abbot" | "court" | "nivix") {
            abilities.last()
        } else {
            abilities.next()
        }
        .expect("printed exile ability");
        let o = g.object(src).unwrap();
        StackEntry::ability(src, A, p)
            .with_ability_index(i)
            .with_source_info(o.stable_id, o.name.to_string())
    };
    if k == "breya" {
        entry = entry.with_chosen_modes(Some(vec![0]));
    }
    g.push_to_stack(entry.with_targets(targets));
    resolve(g)
}
fn probe(land: bool) -> CardDefinition {
    let b = CardDefinitionBuilder::new(CardId::new(), "Library witness");
    if land {
        b.card_types(vec![CardType::Land]).build()
    } else {
        b.card_types(vec![CardType::Instant])
            .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Blue]]))
            .with_spell_effect(vec![Effect::gain_life(1)])
            .build()
    }
}
fn action(g: &GameState, p: PlayerId, id: ObjectId) -> Option<LegalAction> {
    ironsmith::compute_legal_actions(g, p)
        .unwrap()
        .into_iter()
        .find(|a| {
            matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id)
                || matches!(a,LegalAction::PlayLand{land_id} if *land_id==id)
        })
}
fn legal(g: &GameState, id: ObjectId) -> bool {
    action(g, A, id).is_some()
}
fn play(g: &mut GameState, id: ObjectId, land: bool) {
    let key = g.object(id).unwrap().stable_id;
    if land {
        ironsmith::special_actions::perform(
            ironsmith::special_actions::SpecialAction::PlayLand { card_id: id },
            g,
            A,
            &mut First,
        )
        .unwrap();
    } else {
        let a = action(g, A, id).expect("must be castable");
        act(g, A, a, &mut First).unwrap();
        assert!(!g.exile.contains(&id));
        resolve(g);
    }
    let new = g.find_object_by_stable_id(key).unwrap();
    assert_ne!(new, id);
    assert_eq!(
        g.object(new).unwrap().zone,
        if land {
            Zone::Battlefield
        } else {
            Zone::Graveyard
        }
    );
}
fn next(g: &mut GameState) {
    ironsmith::turn::execute_cleanup_step(g);
    g.next_turn();
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.priority_player = Some(A);
    g.player_mut(A).unwrap().mana_pool.blue = 1;
}
fn step(g: &mut GameState, s: Step) {
    g.turn.phase = if s == Step::End {
        Phase::Ending
    } else {
        Phase::Beginning
    };
    g.turn.step = Some(s);
    let mut q = TriggerQueue::new();
    ironsmith::generate_and_queue_step_triggers(g, &mut q);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn steal(g: &mut GameState, src: ObjectId, id: ObjectId) {
    let other = g.new_object_id();
    ironsmith::execute_effect(
        g,
        &Effect::gain_control_with_duration(ChooseSpec::SpecificObject(src), Until::EndOfTurn),
        &mut EffectContext::new_default(other, B),
    )
    .unwrap();
    g.refresh_continuous_state().unwrap();
    assert_eq!(g.current_controller(src), Some(B));
    assert!(legal(g, id), "permission stays with original player");
    g.turn.priority_player = Some(B);
    g.player_mut(B).unwrap().mana_pool.blue = 1;
    assert!(action(g, B, id).is_none());
    g.turn.priority_player = Some(A);
}
fn timed(c: &Case, k: &str, land: bool) {
    let mut g = game();
    let d = if matches!(k, "horn" | "weird" | "taste") {
        c.faces.last().unwrap()
    } else {
        &c.def
    };
    let spell = matches!(k, "wishes" | "siphon" | "taste");
    let src = g.create_object_from_definition(
        d,
        A,
        if spell {
            Zone::Stack
        } else {
            Zone::Battlefield
        },
    );
    let owner = if matches!(
        k,
        "kanzashi" | "stolen" | "bolas" | "court" | "gonti" | "siphon" | "taste"
    ) {
        B
    } else {
        A
    };
    let count = match k {
        "dustspeaker" | "horn" | "taste" => 2,
        "golos" | "wishes" => 3,
        "narset" | "skalds" => 4,
        _ => 1,
    };
    let size = match k {
        "gonti" => 4,
        "siphon" => 2,
        _ => count + 1,
    };
    for _ in 0..size {
        g.create_object_from_definition(&probe(land), owner, Zone::Library);
    }
    if k == "dustspeaker" {
        g.create_object_from_definition(&probe(false), A, Zone::Graveyard);
    }
    if k == "rise" {
        for _ in 0..3 {
            creature(&mut g, "Large", 5, 4);
        }
    }
    stage(&mut g, src, k);
    if k == "laelia" {
        // Finish the trigger for exiling the top card before offering a cast.
        let mut q = TriggerQueue::new();
        ironsmith::game_loop::try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
        assert_eq!(g.stack.len(), 1);
        resolve(&mut g);
        assert_eq!(g.counter_count(src, CounterType::PlusOnePlusOne), 1);
    }
    assert_eq!(g.exile.len(), count, "number exiled");
    let id = g.exile[0];
    for &ex in g.exile.iter() {
        assert_eq!(g.object(ex).unwrap().owner, owner);
        assert!(g.physical_card_viewable_by(ex, A));
        assert_eq!(
            g.physical_card_viewable_by(ex, B),
            !matches!(k, "siphon" | "taste" | "gonti" | "wishes"),
            "exile visibility"
        );
    }
    match c.id {
        80 | 3320 | 6416 | 70221 | 34350 | 37886 | 47039 | 47224 | 72117 | 8484 | 58752 | 68177
        | 59423 | 59424 => {
            if k == "siphon" {
                let lib = &g.player(B).unwrap().library;
                assert_eq!(lib.len(), 1);
                assert!(!g.physical_card_viewable_by(lib[0], B));
            }
            return;
        }
        47040 => {
            assert_eq!(
                g.object(src).unwrap().counters.get(&CounterType::Brick),
                Some(&1)
            );
            return;
        }
        19980 | 19981 => {
            assert_eq!(g.turn_store.turn_history.cards_drawn_by_player(A), 0);
            assert!(g.player(A).unwrap().hand.is_empty());
            ironsmith::execute_effect(
                &mut g,
                &Effect::discard_hand(),
                &mut EffectContext::new_default(src, A),
            )
            .unwrap();
            assert!(g.exile.contains(&id));
            return;
        }
        25451 | 40384 => return,
        _ => {}
    }
    let free = matches!(k, "magus" | "narset" | "golos" | "bolas");
    if !land {
        if matches!(c.id, 47228 | 45614 | 8483) {
            assert!(!legal(&g, id), "must pay");
        }
        if !free {
            fund(&mut g, if k == "court" { "r" } else { "u" });
        }
    }
    if land && matches!(k, "narset" | "stolen" | "cannons" | "nivix" | "gonti") {
        assert!(!legal(&g, id), "cast permission excludes lands");
        return;
    }
    if matches!(
        c.id,
        82 | 3322 | 6421 | 30371 | 47041 | 45168 | 9787 | 19979 | 46158 | 13664
    ) {
        steal(&mut g.clone(), src, id);
    }
    if matches!(
        c.id,
        82 | 3322
            | 6421
            | 30371
            | 47041
            | 47225
            | 45168
            | 9787
            | 19979
            | 46158
            | 13664
            | 25453
            | 71574
            | 71938
    ) {
        g.move_object_by_effect(src, Zone::Graveyard).unwrap();
        assert!(g.exile.contains(&id));
    }
    if matches!(c.id, 37888 | 71939 | 28093) {
        let key = g.object(id).unwrap().stable_id;
        play(&mut g, id, false);
        let grave = g.find_object_by_stable_id(key).unwrap();
        let fresh = g.move_object_by_effect(grave, Zone::Exile).unwrap();
        fund(&mut g, "u");
        assert_ne!(id, fresh);
        assert!(!legal(&g, fresh), "old permission must not transfer");
        return;
    }
    if land {
        assert!(legal(&g, id), "available land play");
        g.player_mut(A).unwrap().lands_played_this_turn = 1;
        assert!(!legal(&g, id));
        g.player_mut(A).unwrap().lands_played_this_turn = 0;
        let mut end = g.clone();
        end.turn.phase = Phase::Ending;
        end.turn.step = Some(Step::End);
        assert!(!legal(&end, id));
        play(&mut g, id, true);
        return;
    }
    if matches!(c.id, 698 | 19982 | 45614 | 68176) {
        play(&mut g.clone(), id, false);
    }
    let unused = matches!(
        c.id,
        6407 | 15399 | 28057 | 44549 | 72116 | 45164 | 9784 | 45613 | 46153
    );
    if !unused {
        assert!(legal(&g, id), "permission on turn exiled");
    }
    if k == "valakut" || k == "ob" {
        step(&mut g, Step::End);
        assert!(g.stack.is_empty());
        assert!(g.exile.contains(&id));
    }
    next(&mut g);
    if matches!(k, "nivix" | "bottle" | "wishes") {
        assert!(legal(&g, id), "still legal during opponent's turn");
    }
    next(&mut g);
    if matches!(k, "wishes" | "bottle") {
        step(&mut g, Step::Upkeep);
        assert!(g.exile.contains(&id));
        assert!(!legal(&g, id), "expired before upkeep triggers resolve");
        if k == "wishes" {
            resolve(&mut g);
            assert!(g.exile.is_empty());
            return;
        }
    }
    if matches!(k, "weird" | "breya" | "skalds") {
        next(&mut g);
        next(&mut g);
    }
    assert!(g.exile.contains(&id), "unplayed card remains exiled");
    if matches!(k, "rise" | "amulet" | "court" | "valakut" | "gonti") {
        assert!(legal(&g, id), "permission survives departed source");
    } else if !unused {
        assert!(!legal(&g, id), "permission expired");
    }
}
fn extra(c: &Case, k: &str) {
    if k == "dracosaur" {
        for lands in 0..=2 {
            let mut g = game();
            let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            for i in 0..2 {
                g.create_object_from_definition(&probe(i < lands), A, Zone::Library);
            }
            stage(&mut g, src, k);
            assert_eq!(g.exile.len(), 2);
            let mut made = vec![];
            for &x in g.battlefield.iter() {
                if x != src {
                    if g.current_has_subtype(x, Subtype::Dinosaur) {
                        made.push("dino");
                    }
                    if g.current_has_subtype(x, Subtype::Treasure) {
                        made.push("treasure");
                    }
                }
            }
            assert_eq!(
                made,
                match lands {
                    0 => vec!["treasure"],
                    1 => vec!["dino", "treasure"],
                    _ => vec!["dino"],
                }
            );
        }
    } else {
        let mut g = game();
        let src = g.create_object_from_definition(
            &c.def,
            A,
            if k == "escape" {
                Zone::Stack
            } else {
                Zone::Battlefield
            },
        );
        for _ in 0..6 {
            g.create_object_from_definition(&probe(false), A, Zone::Library);
        }
        let n = if k == "escape" { 1 } else { 2 };
        if k == "sword" {
            use ironsmith::{
                TriggerEvent, check_triggers,
                events::{DamageEvent, DamageTarget, EventCause},
                object::AttachmentTarget,
            };
            let wielder = creature(&mut g, "Wielder", 2, 2);
            assert!(g.attach_object_to_target(src, AttachmentTarget::Object(wielder)));
            for _ in 0..n {
                let event = TriggerEvent::new_with_provenance(
                    DamageEvent::with_cause(
                        wielder,
                        DamageTarget::Player(B),
                        4,
                        true,
                        EventCause::combat_damage(wielder),
                    ),
                    Default::default(),
                );
                let mut q = TriggerQueue::new();
                for trigger in check_triggers(&g, &event) {
                    if trigger.source == src {
                        q.add(trigger);
                    }
                }
                assert_eq!(q.entries.len(), 1);
                put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
                resolve(&mut g);
            }
            assert_eq!(g.exile.len(), 4);
        } else {
            stage(&mut g, src, k);
        }
        for i in 0..=n + 1 {
            let land = g.create_object_from_definition(&probe(true), A, Zone::Hand);
            assert_eq!(legal(&g, land), i <= n);
            if i <= n {
                play(&mut g, land, true);
            }
        }
    }
}
fn declare(g: &mut GameState, id: ObjectId, target: AttackTarget) {
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    g.remove_summoning_sickness(id);
    let mut cm = CombatState::default();
    let mut q = TriggerQueue::new();
    ironsmith::apply_attacker_declarations(
        g,
        &mut cm,
        &mut q,
        &[AttackerDeclaration {
            creature: id,
            target,
        }],
    )
    .unwrap();
    g.combat = Some(cm);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
    g.turn.priority_player = Some(A);
}
fn attacker(g: &mut GameState, token: bool) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Raider")
        .card_types(vec![CardType::Creature])
        .subtypes(vec![Subtype::Rogue])
        .power_toughness(PowerToughness::fixed(1, 2))
        .build();
    if token {
        g.create_token_object_from_definition(&d, A, Zone::Battlefield)
    } else {
        g.create_object_from_definition(&d, A, Zone::Battlefield)
    }
}
fn attack(c: &Case, k: &str, land: bool) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let x = if k == "neyali" {
        attacker(&mut g, true)
    } else {
        src
    };
    let owner = if k == "robber" { B } else { A };
    g.create_object_from_definition(&probe(land), owner, Zone::Library);
    let mut target = AttackTarget::Player(B);
    if c.id == 54516 {
        let d = CardDefinitionBuilder::new(CardId::new(), "Defender")
            .card_types(vec![CardType::Planeswalker])
            .loyalty(5)
            .build();
        target =
            AttackTarget::Planeswalker(g.create_object_from_definition(&d, B, Zone::Battlefield));
    }
    if c.id == 54517 {
        let mut same = g.clone();
        declare(&mut same, x, target.clone());
        assert!(same.stack.is_empty());
    }
    if k == "robber" {
        g.create_object_from_definition(&probe(false), B, Zone::Hand);
    }
    if k == "researcher" {
        stage(&mut g, src, k);
        if c.id == 27712 {
            let second = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            g.create_object_from_definition(&probe(false), A, Zone::Library);
            stage(&mut g, second, k);
            assert_eq!(g.exile.len(), 2);
        }
    }
    declare(&mut g, x, target);
    if k != "researcher" {
        assert_eq!(g.stack.len(), 1);
        if c.id == 54517 {
            let hand = g.player(B).unwrap().hand[0];
            g.move_object_by_effect(hand, Zone::Graveyard).unwrap();
            let mut equal = g.clone();
            resolve(&mut equal);
            assert!(equal.exile.is_empty());
            g.create_object_from_definition(&probe(false), B, Zone::Hand);
        }
        resolve(&mut g);
    }
    let ex = g.exile[0];
    assert!(g.physical_card_viewable_by(ex, B) && g.physical_card_viewable_by(ex, A));
    if matches!(c.id, 54521 | 45102 | 27714 | 54516) {
        return;
    }
    if c.id == 54517 {
        let hand = g.player(B).unwrap().hand[0];
        g.move_object_by_effect(hand, Zone::Graveyard).unwrap();
    }
    fund(&mut g, "u");
    if !land {
        assert!(legal(&g, ex), "attacker in combat");
    }
    if c.id == 27712 {
        assert!(!legal(&g, g.exile[1]));
        return;
    }
    if c.id == 45103 {
        steal(&mut g.clone(), src, ex);
    }
    g.move_object_by_effect(x, Zone::Graveyard).unwrap();
    if src != x {
        g.move_object_by_effect(src, Zone::Graveyard).unwrap();
    }
    if !land {
        assert!(legal(&g, ex), "attacker gone");
    }
    g.combat = None;
    g.turn.phase = Phase::NextMain;
    g.turn.step = None;
    assert_eq!(legal(&g, ex), !land, "after combat");
    if matches!(c.id, 54515 | 45103) {
        next(&mut g);
        next(&mut g);
        assert!(!legal(&g, ex));
        let later = attacker(&mut g, k == "neyali");
        declare(&mut g, later, AttackTarget::Player(B));
        fund(&mut g, "u");
        assert!(legal(&g, ex), "later qualifying attack");
    }
}
pub(super) fn run(c: &Case) {
    let k = c.scenario.as_str();
    match k {
        "robber" | "neyali" | "researcher" => {
            attack(c, k, false);
            if c.id == 54513 {
                attack(c, k, true);
            }
        }
        "dracosaur" | "escape" | "sword" => extra(c, k),
        _ => {
            if matches!(
                c.id,
                47035 | 40387 | 59425 | 15977 | 19982 | 68176 | 698 | 44553 | 28092 | 8483 | 47226
            ) {
                timed(c, k, true);
            }
            if !matches!(c.id, 47035 | 40387 | 59425 | 15977 | 47226) {
                timed(c, k, false);
            }
        }
    }
}
