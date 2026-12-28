//! Resolve a real mutating spell and collect the resulting mutation triggers.
use super::myriad::{act, fund};
use super::*;
use ironsmith::{
    AbilityKind, CastingMethod, DecisionMaker, LegalAction, StackEntry, Target, TriggerQueue,
    compute_legal_actions,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, SelectOptionsContext},
    game_loop::{
        compute_legal_targets, put_triggers_on_stack_with_dm, resolve_stack_entry_with,
        try_drain_pending_trigger_events,
    },
    object::AttachmentTarget,
};
const BF: Zone = Zone::Battlefield;
const BEAR: &str = "Runeclaw Bear";
const OCT: &str = "Sea-Dasher Octopus";
fn d(n: &str) -> CardDefinition {
    subject(&json!({"route":n.to_lowercase().replace(' ',"-"),"faces":[n]})).remove(0)
}
fn bear(g: &mut GameState) -> ObjectId {
    g.create_object_from_definition(&d(BEAR), A, BF)
}
fn pop(g: &mut GameState, dm: &mut impl DecisionMaker) {
    resolve_stack_entry_with(g, dm).unwrap().expect_complete();
    g.refresh_continuous_state().unwrap();
}
fn mutate(g: &mut GameState, x: ObjectId, def: &CardDefinition) {
    let s = g.create_object_from_definition(def, A, Zone::Stack);
    let name = g.current_name(s);
    let mut e = StackEntry::new(s, A).with_casting_method(CastingMethod::Alternative(0));
    e.targets = vec![Target::Object(x)];
    g.push_to_stack(e);
    pop(g, &mut First);
    assert_eq!(g.current_name(x), name, "mutating spell on top");
}
fn trigger(g: &mut GameState, x: ObjectId) {
    let mut q = TriggerQueue::new();
    try_drain_pending_trigger_events(g, &mut q).unwrap();
    q.entries.retain(|v| v.source == x);
    assert_eq!(q.entries.len(), 1);
    put_triggers_on_stack_with_dm(g, &mut q, &mut First).unwrap();
}
fn self_target(g: &GameState, x: ObjectId) -> bool {
    let abilities = g.current_abilities(x).unwrap();
    let spec = abilities
        .iter()
        .find_map(|a| match &a.kind {
            AbilityKind::Activated(k) => k.choices.first(),
            _ => None,
        })
        .unwrap();
    compute_legal_targets(g, spec, A, Some(x)).contains(&Target::Object(x))
}
struct Choose(&'static str, bool, bool);
impl Choose {
    fn observe(&mut self, g: &GameState) {
        let cards = g.objects_in_zone(Zone::Exile);
        self.2 |= cards.len() == 4 && cards.iter().all(|&x| !g.is_face_down(x));
    }
}
impl DecisionMaker for Choose {
    fn decide_boolean(&mut self, g: &GameState, _: &BooleanContext) -> bool {
        self.observe(g);
        self.1
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        self.observe(g);
        if let Some(o) = c
            .options
            .iter()
            .find(|o| o.legal && o.description.to_lowercase().contains(self.0))
        {
            vec![o.index]
        } else {
            First.decide_options(g, c)
        }
    }
}
fn merge(c: &Case) {
    let mut g = game();
    let z =
        g.create_object_from_definition(&c.def, A, if c.id == 55174 { Zone::Stack } else { BF });
    let oct = d(OCT);
    match c.id {
        11783 => {
            assert!(!self_target(&g, z));
            mutate(&mut g, z, &oct);
            assert!(self_target(&g, z));
        }
        21418 | 21419 => {
            mutate(&mut g, z, &oct);
            trigger(&mut g, z);
            if c.id == 21419 {
                g.move_object_by_effect(z, Zone::Graveyard).unwrap();
            }
            assert_eq!(g.player(A).unwrap().life, 20);
            pop(&mut g, &mut First);
            assert_eq!(g.player(A).unwrap().life, 22);
            if c.id == 21418 {
                assert_eq!(
                    g.object(z)
                        .unwrap()
                        .counters
                        .get(&CounterType::PlusOnePlusOne),
                    Some(&1)
                );
            }
        }
        31863 => {
            let y = bear(&mut g);
            mutate(&mut g, z, &oct);
            trigger(&mut g, z);
            let mut h = g.clone();
            pop(&mut g, &mut First);
            assert_eq!(g.current_power(y), Some(3));
            mutate(&mut g, z, &oct);
            trigger(&mut g, z);
            assert_eq!(g.current_power(y), Some(3));
            pop(&mut g, &mut First);
            assert_eq!(g.current_power(y), Some(5));
            // A second Octopus may also mutate at instant speed in response.
            mutate(&mut h, z, &oct);
            trigger(&mut h, z);
            pop(&mut h, &mut First);
            pop(&mut h, &mut First);
            assert_eq!(h.current_power(y), Some(6));
        }
        39929 => {
            let x = bear(&mut g);
            mutate(&mut g, x, &oct);
            g.move_object_by_effect(x, Zone::Graveyard).unwrap();
            assert_eq!(g.objects_in_zone(Zone::Graveyard).len(), 2);
            trigger(&mut g, z);
            pop(&mut g, &mut First);
            for n in [OCT, BEAR] {
                let o = g
                    .objects_in_zone(BF)
                    .into_iter()
                    .find(|&v| g.current_name(v).as_deref() == Some(n))
                    .unwrap();
                assert_eq!(
                    g.object(o).unwrap().counters.get(&CounterType::Flying),
                    Some(&1)
                );
            }
        }
        44229 => {
            let x = bear(&mut g);
            assert!(g.attach_object_to_target(z, AttachmentTarget::Object(x)));
            mutate(&mut g, x, &oct);
            assert_eq!(g.current_power(x), Some(0));
            assert!(g.current_abilities(x).unwrap().is_empty());
        }
        55174 => {
            let x = bear(&mut g);
            mutate(&mut g, x, &oct);
            let marker = g.create_object_from_definition(&d("Island"), A, Zone::Library);
            let mut e = StackEntry::new(z, A);
            e.targets = vec![Target::Object(x)];
            g.push_to_stack(e);
            for (word, idx) in [("top", 0), ("bottom", 2)] {
                let mut h = g.clone();
                pop(&mut h, &mut Choose(word, idx == 0, false));
                let l = &h.player(A).unwrap().library;
                assert_eq!(l.len(), 3);
                assert_eq!(l[idx], marker);
            }
        }
        _ => unreachable!(),
    }
}
fn options(g: &GameState, x: ObjectId) -> Vec<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .filter(|a| {
            matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==x)
                || matches!(a,LegalAction::PlayLand{land_id} if *land_id==x)
        })
        .collect()
}
fn cost(c: &Case) {
    let mut g = game();
    if c.id == 8740 {
        let x = g.create_object_from_definition(&c.def, A, Zone::Graveyard);
        fund(&mut g, "5bugg");
        assert!(options(&g, x).is_empty());
        let target = bear(&mut g);
        let actions = options(&g, x);
        assert!(!actions.is_empty());
        // Permissions may wrap mutate in PlayFrom or ExactPermission.
        // Every offered route must actually cast a targeted mutating spell.
        for action in actions {
            let mut h = g.clone();
            act(&mut h, A, action, &mut First).unwrap();
            assert_eq!(h.stack[0].targets, vec![Target::Object(target)]);
            pop(&mut h, &mut First);
            assert_eq!(
                h.current_name(target).as_deref(),
                Some("Brokkos, Apex of Forever")
            );
        }
    } else {
        let x = g.create_object_from_definition(&d(OCT), A, Zone::Hand);
        fund(&mut g, "uu");
        assert!(options(&g, x).is_empty());
        let p = g.create_object_from_definition(&c.def, A, BF);
        let a = options(&g, x)
            .into_iter()
            .find(|a| {
                matches!(
                    a,
                    LegalAction::CastSpell {
                        casting_method: CastingMethod::Normal,
                        ..
                    }
                )
            })
            .unwrap();
        act(&mut g, A, a, &mut First).unwrap();
        assert_eq!(g.stack.len(), 2);
        assert_eq!(g.stack.last().unwrap().object_id, p);
    }
}
fn illuna(c: &Case) {
    let hits: &[&str] = match c.id {
        32360 => &["Sol Ring", BEAR, "Glorious Anthem", "Jace Beleren"],
        32362 => &["Spreading Seas"],
        _ => &[BEAR],
    };
    for &n in hits {
        let mut g = game();
        let x = bear(&mut g);
        let tail = g.create_object_from_definition(&d("Forest"), A, Zone::Library);
        let y = g.create_object_from_definition(&d(n), A, Zone::Library);
        let key = g.object(y).unwrap().stable_id;
        for skip in ["Island", "Opt", "Divination"] {
            g.create_object_from_definition(&d(skip), A, Zone::Library);
        }
        mutate(&mut g, x, &c.def);
        trigger(&mut g, x);
        for hand in [false, true] {
            if (c.id == 32362 && hand) || (c.id == 32363 && !hand) {
                continue;
            }
            let mut h = g.clone();
            let mut dm = Choose(if hand { "hand" } else { "battlefield" }, !hand, false);
            pop(&mut h, &mut dm);
            if matches!(c.id, 32363 | 32364) {
                assert!(dm.2, "four face-up cards in exile at the time of choice");
            }
            let expected = if hand {
                Zone::Hand
            } else if c.id == 32362 {
                Zone::Exile
            } else {
                BF
            };
            let found = h.find_object_by_stable_id(key).unwrap();
            assert_eq!(h.object(found).unwrap().zone, expected, "{n}");
            assert_eq!(h.player(A).unwrap().library, vec![tail]);
            assert_eq!(
                h.objects_in_zone(Zone::Exile).len(),
                if c.id == 32362 { 4 } else { 3 }
            );
            for v in h.objects_in_zone(Zone::Exile) {
                assert!(!h.is_face_down(v));
            }
        }
    }
}
fn mind(c: &Case) {
    let mut g = if c.id == 42294 {
        GameState::new(vec!["A".into(), "B".into(), "C".into()], 20)
    } else {
        game()
    };
    let x = bear(&mut g);
    let n = match c.id {
        42296 => "Island",
        42298 => OCT,
        _ => BEAR,
    };
    let y = g.create_object_from_definition(&d(n), B, Zone::Library);
    let key = g.object(y).unwrap().stable_id;
    if c.id == 42294 {
        g.create_object_from_definition(&d(n), PlayerId(2), Zone::Library);
    }
    mutate(&mut g, x, &c.def);
    trigger(&mut g, x);
    pop(&mut g, &mut First);
    let ex = g.find_object_by_stable_id(key).unwrap();
    assert_eq!(g.object(ex).unwrap().zone, Zone::Exile);
    assert!(g.is_face_down(ex));
    assert!(g.can_player_look_at_face_down_exiled_card(ex, A));
    assert!(!g.can_player_look_at_face_down_exiled_card(ex, B));
    g.turn.priority_player = Some(A);
    match c.id {
        42293 => {
            fund(&mut g, "1g");
            let a = options(&g, ex).remove(0);
            act(&mut g, A, a, &mut First).unwrap();
            assert_eq!(
                g.object(g.find_object_by_stable_id(key).unwrap())
                    .unwrap()
                    .zone,
                Zone::Stack
            );
            assert!(g.objects_in_zone(Zone::Exile).is_empty());
        }
        42294 => {
            assert!(g.leave_game(A).unwrap());
            assert!(g.is_face_down(ex));
            for p in [B, PlayerId(2)] {
                assert!(
                    !g.can_player_look_at_face_down_exiled_card(ex, p),
                    "viewer {p:?} after Mindleecher controller left"
                );
            }
        }
        42296 => {
            assert!(!options(&g, ex).is_empty());
            g.player_mut(A).unwrap().lands_played_this_turn = 1;
            assert!(options(&g, ex).is_empty());
        }
        42297 => {
            g.move_object_by_effect(x, Zone::Graveyard).unwrap();
            assert!(g.can_player_look_at_face_down_exiled_card(ex, A));
            fund(&mut g, "1g");
            assert!(!options(&g, ex).is_empty());
        }
        42298 => {
            let target = g.create_object_from_definition(&d(BEAR), B, BF);
            assert!(options(&g, ex).is_empty());
            fund(&mut g, "1u");
            let mut actions = options(&g, ex);
            assert!(
                !actions.is_empty(),
                "mutate should be affordable with only 1U"
            );
            act(&mut g, A, actions.remove(0), &mut First).unwrap();
            assert_eq!(g.stack[0].targets, vec![Target::Object(target)]);
            pop(&mut g, &mut First);
            assert_eq!(g.current_name(target).as_deref(), Some(OCT));
        }
        _ => unreachable!(),
    }
}
pub(super) fn run(c: &Case) {
    match c.scenario.as_str() {
        "merge" => merge(c),
        "cost" => cost(c),
        "illuna" => illuna(c),
        "mind" => mind(c),
        _ => unreachable!(),
    }
}
