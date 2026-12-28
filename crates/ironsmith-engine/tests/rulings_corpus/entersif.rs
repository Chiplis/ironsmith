//! Intervening-if triggers must test a condition twice. Cast-history checks
//! instead use the origin of the spell that actually produced this object.
use super::*;
use Zone::{Battlefield as BF, Graveyard as GY, Hand, Library};
use ironsmith::{
    AttackTarget, AttackerDeclaration, ChooseSpec, CombatState, DecisionMaker, Effect, LegalAction,
    ManaSymbol, ObjectKind, StackEntry, Step, Subtype, Target, TriggerQueue,
    apply_attacker_declarations,
    decisions::context::{BooleanContext, OrderContext, SelectObjectsContext, TargetsContext},
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
    grant_registry::{GrantSource, PlayFromConstraints},
    object::AttachmentTarget,
};
#[derive(Default)]
struct Plan {
    reverse: bool,
    decline: bool,
    orders: usize,
    options: usize,
    targets: Vec<Target>,
}
impl DecisionMaker for Plan {
    fn decide_order(&mut self, _: &GameState, c: &OrderContext) -> Vec<ObjectId> {
        self.orders += 1;
        let mut v = c.items.iter().map(|o| o.0).collect::<Vec<_>>();
        if self.reverse {
            v.reverse();
        }
        v
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        self.options += 1;
        !self.decline && c.can_accept
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        let mut v = vec![];
        for r in &c.requirements {
            for t in self.targets.iter().chain(r.legal_targets.iter()) {
                if v.len() >= r.min_targets.max(1) {
                    break;
                }
                if r.legal_targets.contains(t) && !v.contains(t) {
                    v.push(*t);
                }
            }
        }
        v
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        c.candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .take(if self.decline { c.min } else { c.min.max(1) })
            .collect()
    }
}
fn resolve(g: &mut GameState, dm: &mut Plan) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
}
fn put(g: &mut GameState, dm: &mut Plan, mut q: TriggerQueue, n: usize) {
    let before = g.stack.len();
    put_triggers_on_stack_with_dm(g, &mut q, dm).unwrap();
    assert_eq!(g.stack.len(), before + n);
}
fn add(g: &mut GameState, name: &str, p: PlayerId, z: Zone) -> ObjectId {
    g.create_object_from_definition(&named(name), p, z)
}
fn play(g: &mut GameState, e: Effect) {
    let y = g.new_object_id();
    g.push_to_stack(StackEntry::ability(y, A, vec![e]));
    resolve(g, &mut Plan::default());
}
fn enter(g: &mut GameState, d: &CardDefinition, p: PlayerId) -> ObjectId {
    let x = g.create_object_from_definition(d, p, Hand);
    let k = g.object(x).unwrap().stable_id;
    play(
        g,
        Effect::move_to_zone(ChooseSpec::SpecificObject(x), BF, false),
    );
    g.find_object_by_stable_id(k).unwrap()
}
fn hand(g: &GameState, p: PlayerId) -> usize {
    g.player(p).unwrap().hand.len()
}
fn tokens(g: &GameState) -> usize {
    g.battlefield
        .iter()
        .filter(|&&x| g.object(x).unwrap().kind == ObjectKind::Token)
        .count()
}
fn named(name: &str) -> CardDefinition {
    super::subject(&json!({"route":name.to_lowercase().replace(' ',"-"),"faces":[name]})).remove(0)
}
fn pending(g: &mut GameState) -> TriggerQueue {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q
}
fn attack(g: &mut GameState, ids: &[ObjectId]) -> TriggerQueue {
    let v = ids
        .iter()
        .map(|&x| {
            g.remove_summoning_sickness(x);
            AttackerDeclaration {
                creature: x,
                target: AttackTarget::Player(B),
            }
        })
        .collect::<Vec<_>>();
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let mut q = TriggerQueue::new();
    let mut state = CombatState::default();
    apply_attacker_declarations(g, &mut state, &mut q, &v).unwrap();
    g.combat = Some(state);
    q
}
fn grant(g: &mut GameState, id: ObjectId, p: PlayerId, zone: Zone) {
    let src = creature(g, "Permission", 1, 2);
    g.effect_store.grant_registry.grant_play_from_to_card(
        id,
        zone,
        p,
        PlayFromConstraints::default(),
        GrantSource::Effect {
            source_id: src,
            expires_end_of_turn: 2,
        },
    );
}
fn fund(g: &mut GameState, p: PlayerId, d: &CardDefinition) {
    for pip in d.card.mana_cost.as_ref().unwrap().pips() {
        let (mana, n) = match pip[0] {
            ManaSymbol::Generic(x) => (ManaSymbol::Colorless, u32::from(x)),
            other => (other, 1),
        };
        g.player_mut(p).unwrap().mana_pool.add(mana, n);
    }
}
fn trigger(g: &mut GameState, dm: &mut Plan, x: ObjectId, n: usize) {
    let mut q = pending(g);
    q.entries.retain(|e| e.source == x);
    assert_eq!(q.entries.len(), n, "ETB trigger count");
    put(g, dm, q, n);
}
fn witness(c: &Case, g: &mut GameState, enemy: ObjectId) -> ObjectId {
    match c.id {
        354 | 18516 | 19152 | 26466 | 26467 | 53353 => {
            let mut d = named("Grizzly Bears");
            d.card.subtypes = vec![match c.id {
                354 => Subtype::Knight,
                18516 => Subtype::Pirate,
                19152 => Subtype::Elf,
                53353 => Subtype::Human,
                _ => Subtype::Wizard,
            }];
            g.create_object_from_definition(&d, A, BF)
        }
        22439 => g.create_object_from_definition(&c.def, A, BF),
        5772 | 25963 | 25965 | 70203 | 70205 => creature(g, "Strong", 4, 4),
        17795 => creature(g, "Colorless", 1, 2),
        17861 | 35873 | 39917 | 43527 | 43528 => add(g, "Bonesplitter", A, BF),
        18886 | 39106 => add(g, "Grizzly Bears", if c.id == 39106 { B } else { A }, BF),
        43529 => {
            let a = add(g, "Pacifism", A, BF);
            assert!(g.attach_object_to_target(a, AttachmentTarget::Object(enemy)));
            a
        }
        48010 | 48011 => add(g, "Walking Corpse", A, BF),
        57322 => add(g, "Merfolk of the Pearl Trident", A, BF),
        64226 => {
            let x = add(g, "Grizzly Bears", A, BF);
            g.tap(x);
            x
        }
        73922 => add(g, "Forest", A, BF),
        _ => unreachable!(),
    }
}
fn condition(c: &Case) {
    for (before, after) in [(false, true), (true, false), (true, true)] {
        let mut g = game();
        let mut dm = Plan::default();
        for _ in 0..5 {
            add(
                &mut g,
                if c.id == 354 {
                    "Bonesplitter"
                } else {
                    "Forest"
                },
                A,
                Library,
            );
        }
        let enemy = if matches!(c.id, 18516 | 39106 | 43527..=43529 | 73922) {
            add(&mut g, "Grizzly Bears", B, BF)
        } else {
            g.new_object_id()
        };
        match c.id {
            18886 => {
                add(&mut g, "Grizzly Bears", A, BF);
                add(&mut g, "Forest", A, GY);
            }
            35873 => {
                add(&mut g, "Glorious Anthem", A, BF);
            }
            39106 => {
                if before {
                    g.player_mut(B).unwrap().life = 21;
                }
            }
            39917 => {
                for _ in 0..2 {
                    add(&mut g, "Bonesplitter", A, BF);
                }
            }
            73922 => {
                for _ in 0..5 {
                    add(&mut g, "Forest", A, BF);
                }
            }
            _ => {}
        }
        let gate = before.then(|| witness(c, &mut g, enemy));
        if before && after && matches!(c.id, 25965 | 26467 | 43527 | 48011 | 70205) {
            witness(c, &mut g, enemy);
        }
        let s = enter(&mut g, &c.def, A);
        if c.id == 57322 {
            dm.targets = vec![Target::Object(s)];
        }
        if c.id == 18516 {
            dm.targets = vec![Target::Object(enemy)];
        }
        if matches!(c.id, 48010 | 48011) {
            dm.targets = vec![Target::Player(B)];
        }
        let n = if c.id == 39106 { 2 } else { 1 };
        trigger(&mut g, &mut dm, s, if before { n } else { 0 });
        if !before {
            witness(c, &mut g, enemy);
            if c.id == 39106 {
                g.player_mut(B).unwrap().life = 21;
            }
            trigger(&mut g, &mut dm, s, 0);
            continue;
        }
        if !after {
            g.move_object_by_effect(gate.unwrap(), Zone::Exile).unwrap();
            if c.id == 39106 {
                g.player_mut(B).unwrap().life = 20;
            }
        }
        if c.id == 39917 {
            assert_eq!(g.stack[0].targets, vec![Target::Object(s)]);
        }
        if c.id == 57322 {
            assert_eq!(g.stack[0].targets.len(), 1);
        }
        for _ in 0..n {
            resolve(&mut g, &mut dm);
        }
        let yes = usize::from(after);
        match c.id {
            354 | 5772 | 17861 | 18886 | 22439 | 25963 | 25965 | 53353 => {
                assert_eq!(hand(&g, A), yes)
            }
            17795 | 26466 | 26467 | 70203 | 70205 => {
                assert_eq!(g.player(B).unwrap().life, 20 - 2 * yes as i32)
            }
            18516 => assert_eq!(g.is_tapped(enemy), after),
            19152 | 64226 => assert_eq!(tokens(&g), yes),
            35873 => {
                assert_eq!(hand(&g, A), yes);
                assert_eq!(g.player(A).unwrap().life, 20 + yes as i32);
            }
            39106 => {
                assert_eq!(tokens(&g), yes);
                assert_eq!(g.player(A).unwrap().life, 20 + 5 * yes as i32);
            }
            39917 => assert_eq!(hand(&g, A), yes),
            43527..=43529 => assert_eq!(hand(&g, B), yes),
            48010 | 48011 => assert_eq!(
                (g.player(A).unwrap().life, g.player(B).unwrap().life),
                (20 + 2 * yes as i32, 20 - 2 * yes as i32)
            ),
            57322 => assert_eq!(hand(&g, A), yes),
            73922 => {
                assert_eq!(tokens(&g), yes);
                assert_eq!(!g.battlefield.contains(&enemy), after);
            }
            _ => unreachable!(),
        }
    }
}
fn others(c: &Case) {
    for flag in if c.id == 11371 {
        [true, false]
    } else {
        [false, true]
    } {
        let mut g = game();
        let mut dm = Plan::default();
        match c.id {
            11371 => {
                for name in ["Grizzly Bears", "Bonesplitter"] {
                    for _ in 0..if flag { 2 } else { 1 } {
                        add(&mut g, name, A, BF);
                    }
                }
                let s = enter(&mut g, &c.def, A);
                trigger(&mut g, &mut dm, s, usize::from(flag));
                if flag {
                    resolve(&mut g, &mut dm);
                }
                assert_eq!(tokens(&g), usize::from(flag));
            }
            25964 => {
                add(&mut g, "Island", A, Library);
                let s = g.create_object_from_definition(&c.def, A, BF);
                let x = enter(&mut g, &named("Craw Wurm"), A);
                trigger(&mut g, &mut dm, s, 1);
                if flag {
                    g.move_object_by_effect(x, GY).unwrap();
                }
                resolve(&mut g, &mut dm);
                assert_eq!(hand(&g, A), 1);
            }
            37528 => {
                for _ in 0..4 {
                    add(&mut g, "Island", A, Library);
                }
                if flag {
                    for _ in 0..4 {
                        add(&mut g, "Island", A, Hand);
                    }
                }
                let s = enter(&mut g, &c.def, A);
                trigger(&mut g, &mut dm, s, usize::from(!flag));
                if !flag {
                    for full in [false, true] {
                        let mut trial = g.clone();
                        if full {
                            for _ in 0..4 {
                                add(&mut trial, "Forest", A, Hand);
                            }
                        }
                        resolve(&mut trial, &mut dm);
                        assert_eq!(hand(&trial, A), 4);
                    }
                }
            }
            64225 => {
                if flag {
                    add(&mut g, "Kismet", B, BF);
                }
                let s = enter(&mut g, &c.def, A);
                assert_eq!(g.is_tapped(s), flag);
                trigger(&mut g, &mut dm, s, usize::from(flag));
                if flag {
                    resolve(&mut g, &mut dm);
                }
                assert_eq!(tokens(&g), usize::from(flag));
            }
            3167 => {
                let x = g.create_object_from_definition(&c.def, A, GY);
                let k = g.object(x).unwrap().stable_id;
                play(
                    &mut g,
                    Effect::move_to_zone(ChooseSpec::SpecificObject(x), BF, false),
                );
                let s = g.find_object_by_stable_id(k).unwrap();
                trigger(&mut g, &mut dm, s, 1);
                if flag {
                    g.move_object_by_effect(s, Hand).unwrap();
                }
                resolve(&mut g, &mut dm);
                assert_eq!(tokens(&g), usize::from(!flag));
                assert_eq!(hand(&g, A), usize::from(flag));
            }
            43657 => {
                if flag {
                    let x = creature(&mut g, "Dead", 1, 2);
                    g.move_object_by_effect(x, GY).unwrap();
                }
                let s = enter(&mut g, &c.def, A);
                trigger(&mut g, &mut dm, s, usize::from(flag));
                if flag {
                    assert_eq!(g.stack[0].targets, vec![Target::Object(s)]);
                    resolve(&mut g, &mut dm);
                    assert_eq!(g.calculated_toughness(s), Some(0));
                }
            }
            _ => unreachable!(),
        }
    }
}
fn aura(c: &Case) {
    for (before, after) in [(false, true), (true, false), (true, true)] {
        let mut g = game();
        let mut dm = Plan::default();
        for _ in 0..3 {
            add(&mut g, "Forest", A, Library);
        }
        let y = creature(&mut g, "Bearer", 2, 3);
        let token = |g: &mut GameState| {
            let z = creature(g, "Token", 1, 1);
            g.object_mut(z).unwrap().kind = ObjectKind::Token;
            z
        };
        let other = match c.id {
            31148 | 31149 => creature(&mut g, "Rival", if before { 3 } else { 8 }, 4),
            60528 => {
                if before {
                    token(&mut g)
                } else {
                    g.new_object_id()
                }
            }
            73771 => {
                if before {
                    g.tap(y);
                }
                y
            }
            _ => unreachable!(),
        };
        let x = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let key = g.object(x).unwrap().stable_id;
        g.push_to_stack(StackEntry::new(x, A).with_targets(vec![Target::Object(y)]));
        resolve(&mut g, &mut dm);
        let s = g.find_object_by_stable_id(key).unwrap();
        assert_eq!(
            g.object(s).unwrap().attached_to,
            Some(AttachmentTarget::Object(y))
        );
        trigger(&mut g, &mut dm, s, usize::from(before));
        if !before {
            match c.id {
                60528 => {
                    token(&mut g);
                }
                73771 => {
                    g.tap(y);
                }
                _ => {
                    g.move_object_by_effect(other, Hand).unwrap();
                }
            }
            trigger(&mut g, &mut dm, s, 0);
            continue;
        }
        if !after {
            match c.id {
                31148 => {
                    g.add_counters(other, CounterType::PlusOnePlusOne, 4);
                }
                31149 => {
                    g.move_object_by_effect(y, GY).unwrap();
                    ironsmith::apply_state_based_actions(&mut g).unwrap();
                    assert!(!g.battlefield.contains(&s));
                }
                60528 => {
                    g.move_object_by_effect(other, GY).unwrap();
                }
                73771 => {
                    g.untap(y);
                }
                _ => unreachable!(),
            }
        }
        resolve(&mut g, &mut dm);
        match c.id {
            31148 | 31149 => assert_eq!(hand(&g, A), usize::from(after)),
            60528 => assert_eq!(g.is_tapped(y), after),
            73771 => assert!(!g.is_tapped(y)),
            _ => unreachable!(),
        }
    }
}
fn origin(c: &Case) {
    for route in [None, Some(Hand), Some(Zone::Exile)] {
        let mut g = game();
        let mut dm = Plan::default();
        for d in &c.faces {
            g.register_linked_face_definition(d);
        }
        let from_hand = matches!(c.id, 2333..=2335 | 18383 | 23145 | 32713 | 73985);
        let should = route.is_some() && (!from_hand || route == Some(Hand));
        let enemy = add(&mut g, "Grizzly Bears", B, BF);
        let land = add(&mut g, "Forest", A, BF);
        g.tap(land);
        let scout = add(&mut g, "Grizzly Bears", A, BF);
        if c.id == 2520 {
            add(&mut g, "Grizzly Bears", A, GY);
        }
        if c.id == 2333 {
            let q = attack(&mut g, &[scout]);
            assert!(q.entries.is_empty());
            g.turn.step = Some(Step::CombatDamage);
            let cs = g.combat.clone().unwrap();
            ironsmith::execute_combat_damage_step(&mut g, &cs, false);
            assert_eq!(g.player(B).unwrap().life, 18);
            g.turn.step = Some(Step::EndCombat);
        }
        let s = if let Some(z) = route {
            let id = g.create_object_from_definition(&c.def, A, z);
            let k = g.object(id).unwrap().stable_id;
            if z != Hand {
                grant(&mut g, id, A, z);
            }
            fund(&mut g, A, &c.def);
            let a = ironsmith::compute_legal_actions(&g, A)
                .unwrap()
                .into_iter()
                .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
                .expect("legal cast from requested zone");
            super::myriad::act(&mut g, A, a, &mut dm).unwrap();
            assert_eq!(g.stack.len(), 1);
            resolve(&mut g, &mut dm);
            g.find_object_by_stable_id(k).unwrap()
        } else {
            enter(&mut g, &c.def, A)
        };
        assert!(g.battlefield.contains(&s));
        trigger(&mut g, &mut dm, s, usize::from(should));
        if should && matches!(c.id, 2333..=2335 | 18383 | 23145 | 34368 | 73985 | 76588) {
            resolve(&mut g, &mut dm);
        }
        match c.id {
            2333 => assert_eq!(g.battlefield.contains(&scout), !should),
            2334 | 2335 => {
                assert!(g.battlefield.contains(&scout) && g.battlefield.contains(&enemy))
            }
            18383 => {
                assert_eq!(g.is_tapped(scout), should);
                assert_eq!(g.battlefield.contains(&enemy), !should);
            }
            23145 => assert_eq!(tokens(&g), if should { 3 } else { 0 }),
            34368 => assert_eq!(
                g.player(A).unwrap().mana_pool.total(),
                if should { 5 } else { 0 }
            ),
            73985 => {
                assert_eq!(g.battlefield.contains(&scout), !should);
                assert_eq!(g.battlefield.contains(&enemy), !should);
            }
            76588 => assert_eq!(g.is_tapped(land), !should),
            _ => {}
        }
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "aura" => aura(c),
        "cast" => origin(c),
        "count" | "grave" if matches!(c.id, 11371 | 25964 | 37528 | 64225 | 3167 | 43657) => {
            others(c)
        }
        "count" | "tribe" => condition(c),
        _ => unreachable!(),
    }
}
