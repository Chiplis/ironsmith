//! Compare order of private and battlefield choices. The first selected
//! creature watches each other death in the simultaneous sacrifice.
use super::*;
use ironsmith::{
    Ability, AbilityKind, AttackTarget, AttackerDeclaration, AttackerInfo,
    CardType::*,
    CombatState, DecisionMaker, Effect, LegalAction, ManaCost, ObjectFilter, StackEntry,
    StaticAbility, Step, Subtype, Target, TriggerQueue,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, NumberContext, SelectObjectsContext},
    game_loop::{
        execute_combat_damage_step, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
    triggers::Trigger,
};
const C: PlayerId = PlayerId(2);
const D: PlayerId = PlayerId(3);
const BF: Zone = Zone::Battlefield;
const SEATS: [PlayerId; 4] = [A, B, C, D];
fn table(team: bool) -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into(), "D".into()], 20);
    if team {
        g.enable_two_headed_giant(vec![vec![A, B], vec![C, PlayerId(3)]])
            .unwrap();
    }
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn resolve(g: &mut GameState) {
    resolve_stack_entry_with(g, &mut First)
        .unwrap()
        .expect_complete();
}
fn play(g: &mut GameState, e: StackEntry) {
    g.push_to_stack(e);
    resolve(g);
}
fn act(g: &mut GameState, p: PlayerId, es: Vec<Effect>) {
    let src = g.create_object_from_definition(&body(), p, Zone::Exile);
    play(g, StackEntry::ability(src, p, es));
}
fn body() -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Guard")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(4, 9))
        .build()
}
fn put(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    g.create_object_from_definition(d, p, Zone::Battlefield)
}
fn drain(g: &mut GameState, id: ObjectId) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|e| e.source == id);
    q
}
fn named(n: &str, route: &str) -> CardDefinition {
    super::subject(&json!({"route":route,"faces":[n]})).remove(0)
}
fn entry(c: &Case, id: ObjectId, trigger: bool, index: usize) -> StackEntry {
    let (i, es) = c
        .def
        .abilities
        .iter()
        .enumerate()
        .filter_map(|(i, a)| match &a.kind {
            AbilityKind::Triggered(t) if trigger => Some((i, t.effects.clone())),
            AbilityKind::Activated(t) if !trigger && !t.is_mana_ability() => {
                Some((i, t.effects.clone()))
            }
            _ => None,
        })
        .nth(index)
        .unwrap();
    StackEntry::ability(id, A, es).with_ability_index(i)
}
#[derive(Default)]
struct Trace {
    choose: Vec<ObjectId>,
    watched: Vec<ObjectId>,
    // No earlier discard may have happened while later players still choose.
    hands_intact: Vec<(PlayerId, ObjectId)>,
    gone_before_discard: Vec<ObjectId>,
    board: Vec<PlayerId>,
    hands: Vec<PlayerId>,
    returns: Vec<PlayerId>,
    offers: Vec<Vec<ObjectId>>,
}
impl DecisionMaker for Trace {
    fn decide_number(&mut self, _: &GameState, c: &NumberContext) -> u32 {
        2u32.clamp(c.min, c.max)
    }
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        false
    }
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let legal = c
            .candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .collect::<Vec<_>>();
        let zone = legal.first().and_then(|&x| g.object(x)).map(|o| o.zone);
        match zone {
            Some(Zone::Battlefield) => {
                assert!(
                    self.watched.iter().all(|x| g.battlefield.contains(x)),
                    "a permanent left before all players chose"
                );
                self.board.push(c.player);
                self.offers.push(legal.clone());
            }
            Some(Zone::Hand) => {
                assert!(
                    self.hands_intact
                        .iter()
                        .all(|(p, x)| g.player(*p).unwrap().hand.contains(x))
                );
                assert!(
                    self.gone_before_discard
                        .iter()
                        .all(|x| !g.battlefield.contains(x))
                );
                self.hands.push(c.player);
            }
            Some(Zone::Graveyard) => self.returns.push(c.player),
            _ => {}
        }
        let mut selected = self
            .choose
            .iter()
            .copied()
            .filter(|x| legal.contains(x))
            .take(c.max.unwrap_or(usize::MAX))
            .collect::<Vec<_>>();
        for x in legal {
            if selected.len() >= c.min {
                break;
            }
            if !selected.contains(&x) {
                selected.push(x);
            }
        }
        selected
    }
}
fn finish(g: &mut GameState, dm: &mut Trace) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn order(active: PlayerId) -> Vec<PlayerId> {
    let mut v = SEATS.to_vec();
    v.rotate_left(SEATS.iter().position(|&p| p == active).unwrap());
    v
}
fn watch(ty: CardType, mv: u32, power: i32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![ty])
        .mana_cost(ManaCost::from_generic(mv))
        .power_toughness(PowerToughness::fixed(power, 6))
        .with_trigger(
            Trigger::dies(ObjectFilter::creature()),
            vec![Effect::gain_life(1)],
        )
        .build()
}
fn stage(c: &Case, g: &mut GameState) -> StackEntry {
    if c.def.card.is_sorcery() || c.def.card.is_instant() {
        let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let e = StackEntry::new(id, A);
        return match c.id {
            52001 => e.with_chosen_modes(Some(vec![2])),
            57161 => e.with_chosen_modes(Some(vec![0])),
            _ => e,
        };
    }
    let id = put(g, &c.def, A);
    let mut e = match c.id {
        21132 | 47910 => entry(c, id, false, 0),
        38998 | 50353 => entry(c, id, false, 1),
        51879 => entry(c, id, true, 1),
        4979 => entry(c, id, true, 0).with_chosen_modes(Some(vec![0])),
        _ => entry(c, id, true, 0),
    };
    if c.id == 270 || c.id == 47910 {
        let o = g.object(id).unwrap();
        e = e.with_source_info(o.stable_id, o.name.to_string());
        g.move_object_by_effect(id, Zone::Graveyard).unwrap();
    }
    e
}
fn observe(g: &mut GameState, witness: ObjectId, count: usize) {
    let q = drain(g, witness);
    assert_eq!(
        q.entries.len(),
        count,
        "a sacrificed observer sees every simultaneous death"
    );
}
fn group(c: &Case) {
    let enemy = c.scenario == "enemy";
    let land = matches!(c.id, 16776 | 20232 | 76393);
    let ty = if land {
        Land
    } else if c.id == 4979 {
        Enchantment
    } else {
        Creature
    };
    let keep = matches!(c.id, 13753 | 16766 | 59374 | 59963);
    let n = match c.id {
        5364 | 9177 | 13753 | 16766 | 38998 | 52001 | 59963 | 66033 | 76897 => 2,
        6676 => 13,
        16776 => 5,
        20232 | 65419 => 3,
        44774 => 6,
        _ => 1,
    };
    let active = if enemy && !matches!(c.id, 19039 | 21132 | 47910 | 50353 | 75619) {
        C
    } else {
        A
    };
    let mut g = table(false);
    g.turn.active_player = active;
    g.turn.priority_player = Some(active);
    let mut expected = order(active);
    expected.retain(|&p| (!enemy || p != A) && (c.id != 47910 || p != B));
    if c.id == 47910 {
        for p in [C, D] {
            act(&mut g, p, vec![Effect::lose_life(1)]);
        }
    }
    if c.id == 75619 {
        act(&mut g, A, vec![Effect::gain_life(1)]);
    }
    let mut dm = Trace::default();
    let mut observer = None;
    let mut dead = vec![];
    let mut alive = vec![];
    let greatest = matches!(c.id, 13808 | 24244 | 47910 | 50353 | 58046 | 60937);
    for p in SEATS {
        let eligible = expected.contains(&p);
        let population = if c.id == 76897 { 5 } else { n + 1 };
        for i in 0..population {
            let casualty = eligible && ((i < n) != keep);
            let observing = casualty && expected[0] == p && observer.is_none();
            let mut d = watch(ty, 3, 2);
            if !observing {
                d.abilities.clear();
            }
            let id = put(&mut g, &d, p);
            if observing {
                observer = Some(id);
            }
            dm.watched.push(id);
            if eligible && i < n {
                dm.choose.push(id);
            }
            if eligible && ((i < n) != keep) {
                dead.push(id);
            } else {
                alive.push(id);
            }
        }
        if greatest {
            alive.push(put(&mut g, &watch(Creature, 1, 1), p));
        }
        if c.id == 19039 && eligible {
            for _ in 0..2 {
                g.create_object_from_definition(&body(), p, Zone::Hand);
            }
        }
    }
    let test = if c.id == 16776 {
        Some(put(&mut g, &body(), A))
    } else {
        None
    };
    let e = stage(c, &mut g);
    if matches!(c.id, 270 | 47910) {
        // Gatekeeper dying or Papalymo paying its activation cost is a
        // separate death before this ability resolves.
        assert_eq!(drain(&mut g, observer.unwrap()).entries.len(), 1);
    }
    g.push_to_stack(e);
    finish(&mut g, &mut dm);
    dm.board.dedup();
    assert_eq!(dm.board, expected, "order of players selecting permanents");
    for x in &dead {
        assert!(!g.battlefield.contains(x), "chosen casualty {x:?} survived");
    }
    for x in &alive {
        assert!(g.battlefield.contains(x), "wrong casualty {x:?}");
    }
    if greatest {
        assert!(
            dm.offers.iter().all(|v| v.len() == 2),
            "only the tied maxima may be sacrificed"
        );
    }
    if let Some(x) = test {
        assert_eq!(g.damage_on(x), 5);
    }
    if c.id == 19039 {
        assert_eq!(dm.hands, expected);
        for p in [B, C, D] {
            assert_eq!(g.player(p).unwrap().life, 16);
            assert_eq!(g.player(p).unwrap().hand.len(), 1);
        }
    }
    if c.id == 58046 {
        assert_eq!(g.player(A).unwrap().life, 22);
    }
    if c.id == 13808 {
        for p in [B, C, D] {
            assert_eq!(g.player(p).unwrap().life, 18);
        }
    }
    if ty == Creature {
        observe(&mut g, observer.unwrap(), dead.len());
    }
}
fn planeswalker(kind: Subtype) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Walker")
        .card_types(vec![Planeswalker])
        .subtypes(vec![kind])
        .build()
}
fn dark(c: &Case) {
    let plague = matches!(c.id, 49308 | 49309);
    let liliana = c.id == 38993;
    for scarce in [false, true] {
        let mut g = table(false);
        let mut dm = Trace::default();
        let mut casualty = vec![];
        let mut safe = vec![];
        let mut discards = vec![];
        let mut chooser = vec![];
        let mut discarded = vec![];
        let active = if plague { A } else { C };
        g.turn.active_player = active;
        if liliana {
            put(&mut g, &planeswalker(Subtype::Liliana), A);
        }
        for p in order(active) {
            if p == A && !plague {
                continue;
            }
            let can = !scarce || liliana || plague && (p == A || p == B);
            if can {
                let creature = put(&mut g, &watch(Creature, 2, 2), p);
                let other = if liliana {
                    put(&mut g, &body(), p)
                } else {
                    put(&mut g, &planeswalker(Subtype::Gideon), p)
                };
                let (pick, spare) = if p == B && !liliana {
                    (other, creature)
                } else {
                    (creature, other)
                };
                dm.choose.push(pick);
                dm.watched.extend([pick, spare]);
                chooser.push(p);
                casualty.push(pick);
                safe.push(spare);
            }
            if !plague || !can {
                let card = g.create_object_from_definition(&body(), p, Zone::Hand);
                g.create_object_from_definition(&body(), p, Zone::Hand);
                dm.choose.push(card);
                discards.push(p);
                discarded.push((p, card));
            }
        }
        let di = !plague && !liliana;
        let grave = if di && !scarce {
            let x = g.create_object_from_definition(&body(), A, Zone::Graveyard);
            g.create_object_from_definition(&planeswalker(Subtype::Gideon), A, Zone::Graveyard);
            dm.choose.push(x);
            Some(g.object(x).unwrap().stable_id)
        } else {
            None
        };
        if di {
            g.create_object_from_definition(&body(), A, Zone::Library);
        }
        dm.hands_intact = discarded.clone();
        dm.gone_before_discard = casualty.clone();
        let e = stage(c, &mut g);
        assert!(e.targets.is_empty());
        g.push_to_stack(e);
        finish(&mut g, &mut dm);
        assert_eq!(dm.board, chooser);
        assert_eq!(dm.hands, discards);
        for x in casualty {
            assert!(!g.battlefield.contains(&x));
        }
        for x in safe {
            assert!(g.battlefield.contains(&x));
        }
        for (p, x) in discarded {
            let hand = &g.player(p).unwrap().hand;
            assert_eq!(hand.len(), 1);
            assert!(!hand.contains(&x));
        }
        if di {
            assert_eq!(
                g.player(A).unwrap().hand.len(),
                1 + usize::from(grave.is_some())
            );
            if let Some(k) = grave {
                assert_eq!(dm.returns, vec![A]);
                assert!(
                    g.player(A)
                        .unwrap()
                        .hand
                        .contains(&g.find_object_by_stable_id(k).unwrap())
                );
            }
        }
    }
    if c.id == 15361 {
        let mut g = table(false);
        let x = g.create_object_from_definition(&body(), A, Zone::Graveyard);
        let k = g.object(x).unwrap().stable_id;
        g.create_object_from_definition(&body(), A, Zone::Library);
        let e = stage(c, &mut g);
        play(&mut g, e);
        assert_eq!(g.player(A).unwrap().hand.len(), 2);
        assert!(
            g.player(A)
                .unwrap()
                .hand
                .contains(&g.find_object_by_stable_id(k).unwrap())
        );
    }
}
fn save(c: &Case) {
    let mut g = table(false);
    let mut dm = Trace::default();
    let mut spare = vec![];
    let mut dead = vec![];
    let razia = c.id == 52318;
    let myth = (44284..=44289).contains(&c.id);
    let br = c.id == 44288;
    for p in SEATS {
        let mut both = watch(Creature, 2, 2);
        both.card.card_types.push(Artifact);
        let together = put(&mut g, &both, p);
        dm.choose.push(together);
        spare.push(together);
        let artifact = CardDefinitionBuilder::new(CardId::new(), "Relic")
            .card_types(vec![Artifact])
            .build();
        let other = put(&mut g, &artifact, p);
        dead.push(other);
        if c.id != 44287 {
            let artifact_two = put(&mut g, &artifact, p);
            dm.choose.insert(0, artifact_two);
            spare.push(artifact_two);
        }
        let x = put(&mut g, &watch(Creature, 2, 2), p);
        dead.push(x);
        let mut d = CardDefinitionBuilder::new(CardId::new(), "Field")
            .card_types(vec![Land])
            .build();
        if myth {
            d.card.card_types.push(Creature);
            d.card.power_toughness = Some(PowerToughness::fixed(1, 2));
        }
        let l = put(&mut g, &d, p);
        if c.id == 10155 || razia {
            dm.choose.push(l);
        }
        spare.push(l);
        if c.id == 10155 {
            dead.push(put(&mut g, &d, p));
        }
    }
    dm.watched.extend(dead.iter().copied());
    let e = stage(c, &mut g);
    let src = e.object_id;
    if br {
        let mana = &mut g.object_mut(src).unwrap().mana_spent_to_cast;
        mana.red = 1;
        mana.black = 1;
        mana.white = 2;
    }
    g.push_to_stack(e);
    finish(&mut g, &mut dm);
    if br {
        assert!(!dm.board.is_empty());
        assert!(dm.board.iter().all(|&p| p == A));
    } else {
        dm.board.dedup();
        assert_eq!(dm.board, SEATS);
    }
    for x in spare {
        assert!(
            g.battlefield.contains(&x),
            "chosen or exempt permanent {x:?} disappeared"
        );
    }
    for x in &dead {
        assert!(
            !g.battlefield.contains(x),
            "unchosen permanent {x:?} survived"
        );
    }
    if myth {
        for offered in dm.offers {
            assert!(
                !offered.iter().any(|&x| g.battlefield.contains(&x)
                    && g.current_card_types(x).unwrap().contains(&Land))
            );
        }
    }
    observe(&mut g, dead[1], 4 + usize::from(c.id == 10160));
}
fn chain(c: &Case) {
    let same = matches!(c.id, 9161 | 16977);
    let mut g = game();
    let a = put(&mut g, &c.def, A);
    let b = put(&mut g, &c.def, if same { A } else { B });
    let first = put(&mut g, &body(), A);
    let second = put(&mut g, &body(), B);
    let third = put(&mut g, &body(), if same { B } else { A });
    play(
        &mut g,
        StackEntry::ability(first, A, vec![Effect::sacrifice_source()]),
    );
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(&mut g, &mut q).unwrap();
    assert_eq!(q.entries.len(), 1 + usize::from(same));
    assert!(q.entries.iter().any(|e| e.source == a));
    put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    let mut dm = Trace::default();
    dm.choose.extend([second, third]);
    finish(&mut g, &mut dm);
    assert!(!g.battlefield.contains(&second));
    assert!(g.battlefield.contains(&third));
    if !same {
        let mut q = drain(&mut g, b);
        assert_eq!(q.entries.len(), 1);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    }
    assert_eq!(g.stack.len(), 1);
    finish(&mut g, &mut dm);
    assert!(!g.battlefield.contains(&third));
    if !same {
        let q = drain(&mut g, a);
        assert_eq!(q.entries.len(), 1);
    }
}
fn gideon(c: &Case) {
    for mode in 0..3 {
        let mut g = game();
        g.turn.active_player = B;
        g.turn.phase = Phase::Combat;
        g.turn.step = Some(Step::DeclareAttackers);
        let mut d = body();
        d.abilities
            .push(Ability::static_ability(StaticAbility::hexproof()));
        let actual = [put(&mut g, &d, B), put(&mut g, &d, B), put(&mut g, &d, B)];
        let idle = put(&mut g, &d, B);
        let mut state = CombatState::default();
        let mut q = TriggerQueue::new();
        let declared = actual.map(|creature| {
            g.remove_summoning_sickness(creature);
            AttackerDeclaration {
                creature,
                target: AttackTarget::Player(A),
            }
        });
        ironsmith::apply_attacker_declarations(&mut g, &mut state, &mut q, &declared).unwrap();
        let late = put(&mut g, &d, B);
        state.attackers.push(AttackerInfo {
            creature: late,
            target: AttackTarget::Player(A),
        });
        if c.id == 26739 {
            state.attackers.retain(|a| a.creature != actual[0]);
        }
        if c.id == 26742 || c.id == 26743 && mode != 0 {
            g.turn.step = Some(Step::DeclareBlockers);
            ironsmith::apply_blocker_declarations(&mut g, &mut state, &mut q, &[], A).unwrap();
        }
        if c.id == 26742 {
            g.turn.step = Some(Step::CombatDamage);
            let _ = execute_combat_damage_step(&mut g, &state, false);
            assert_eq!(g.player(A).unwrap().life, 4);
        }
        g.combat = Some(state);
        g.turn.priority_player = Some(A);
        let gideon = planeswalker(Subtype::Gideon);
        let walker = if mode == 0 || mode == 2 {
            let id = put(&mut g, &gideon, A);
            g.add_counters(id, CounterType::Loyalty, 4);
            Some(id)
        } else {
            None
        };
        let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
        super::myriad::fund(&mut g, "1w");
        super::myriad::act(
            &mut g,
            A,
            LegalAction::CastSpell {
                spell_id: id,
                casting_method: ironsmith::CastingMethod::Normal,
                from_zone: Zone::Hand,
            },
            &mut First,
        )
        .unwrap();
        assert_eq!(g.stack.len(), 1);
        assert_eq!(g.stack[0].targets, vec![Target::Player(B)]);
        if mode == 0 {
            g.move_object_by_effect(walker.unwrap(), Zone::Exile)
                .unwrap();
        } else {
            let x = put(&mut g, &gideon, A);
            g.add_counters(x, CounterType::Loyalty, 3);
        }
        let mut dm = Trace::default();
        dm.choose.extend([actual[0], actual[1]]);
        finish(&mut g, &mut dm);
        assert_eq!(dm.board, vec![B]);
        let choices = &dm.offers[0];
        assert_eq!(choices.len(), 3);
        assert!(actual.iter().all(|x| choices.contains(x)));
        assert!(g.battlefield.contains(&idle) && g.battlefield.contains(&late));
        assert!(!g.battlefield.contains(&actual[0]));
        assert_eq!(g.battlefield.contains(&actual[1]), mode == 0);
        assert!(g.battlefield.contains(&actual[2]));
    }
}
fn betray(c: &Case) {
    let mut g = game();
    let src = put(&mut g, &c.def, A);
    let aura = c.id == 34562;
    let cost = c.id == 34561;
    let mut d = body();
    if aura {
        d = named("Pacifism", "pacifism");
    }
    if cost {
        d = named("Sakura-Tribe Elder", "sakura-tribe-elder");
    }
    let x = put(&mut g, &d, if c.id == 34564 { A } else { B });
    let key = g.object(x).unwrap().stable_id;
    if c.id == 34564 {
        g.stage_initial_controller_for_assembly(x, B);
        g.refresh_continuous_state().unwrap();
        assert_eq!(g.current_controller(x), Some(B));
    }
    let mut dm = Trace::default();
    if aura {
        assert!(g.attach_object_to_target(x, AttachmentTarget::Object(src)));
        let mut shroud = body();
        shroud
            .abilities
            .push(Ability::static_ability(StaticAbility::shroud()));
        dm.choose.push(put(&mut g, &shroud, A));
    }
    if cost {
        g.turn.priority_player = Some(B);
        let index = d
            .abilities
            .iter()
            .position(|a| matches!(a.kind, AbilityKind::Activated(_)))
            .unwrap();
        super::myriad::act(
            &mut g,
            B,
            LegalAction::ActivateAbility {
                source: x,
                ability_index: index,
            },
            &mut First,
        )
        .unwrap();
        assert_eq!(g.stack.len(), 2);
        assert_eq!(g.stack[0].object_id, x);
    } else {
        let token = g.create_token_object_from_definition(&body(), B, BF);
        play(
            &mut g,
            StackEntry::ability(token, B, vec![Effect::sacrifice_source()]),
        );
        assert!(drain(&mut g, src).entries.is_empty());
        play(
            &mut g,
            StackEntry::ability(x, B, vec![Effect::sacrifice_source()]),
        );
        let mut q = drain(&mut g, src);
        assert_eq!(q.entries.len(), 1);
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut First).unwrap();
    }
    let e = g.stack.last().unwrap();
    assert_eq!(e.object_id, src);
    assert!(e.targets.is_empty());
    let grave = g.find_object_by_stable_id(key).unwrap();
    assert!(
        g.player(if c.id == 34564 { A } else { B })
            .unwrap()
            .graveyard
            .contains(&grave)
    );
    if c.id == 34563 {
        g.move_object_by_effect(grave, Zone::Hand).unwrap();
        let hand = g.find_object_by_stable_id(key).unwrap();
        g.move_object_by_effect(hand, Zone::Graveyard).unwrap();
    }
    finish(&mut g, &mut dm);
    let next = g.find_object_by_stable_id(key).unwrap();
    if c.id == 34563 {
        assert!(g.player(B).unwrap().graveyard.contains(&next));
    } else {
        assert!(g.battlefield.contains(&next));
        assert_eq!(g.current_controller(next), Some(A));
        if aura {
            assert_eq!(
                g.object(next).unwrap().attached_to,
                Some(AttachmentTarget::Object(dm.choose[0]))
            );
        }
        if cost {
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g);
            assert!(g.battlefield.contains(&next));
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "all" | "enemy" => group(c),
        "save" => save(c),
        "dark" => dark(c),
        "chain" => chain(c),
        "gideon" => gideon(c),
        "betray" => betray(c),
        _ => unreachable!(),
    }
}
