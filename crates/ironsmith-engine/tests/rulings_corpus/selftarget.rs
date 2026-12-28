//! Check candidates at announcement, separately from what happens when the
//! source sacrifices itself to pay for an otherwise legal activation.
use super::*;
use ironsmith::{
    AbilityKind, AttackTarget, AttackerInfo, CombatState, LegalAction, StackEntry, Target,
    compute_legal_actions,
    decision::SelectFirstDecisionMaker,
    game_loop::{
        build_target_assignments,
        extract_target_requirements_from_program_with_modes as requirements,
        resolve_stack_entry_with, validate_stack_entry_targets,
    },
};
// At announcement the new spell has not been pushed as a completed
// entry. Observe the actual cast prompt, including optional graveyard slots.
struct Response(ObjectId);
impl ironsmith::DecisionMaker for Response {
    fn decide_targets(
        &mut self,
        _: &GameState,
        c: &ironsmith::decisions::context::TargetsContext,
    ) -> Vec<Target> {
        let target = Target::Object(self.0);
        for r in &c.requirements {
            assert!(
                r.legal_targets.iter().all(|t| *t == target),
                "unexpected target during cast: {:?}",
                r.legal_targets
            );
        }
        if c.requirements
            .iter()
            .any(|r| r.legal_targets.contains(&target))
        {
            vec![target]
        } else {
            vec![]
        }
    }
    fn decide_objects(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        ironsmith::DecisionMaker::decide_objects(&mut SelectFirstDecisionMaker, g, c)
    }
}
fn counterspell(c: &Case) {
    let mut g = game();
    let card = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let key = g.object(card).unwrap().stable_id;
    if c.id == 22670 {
        creature(&mut g, "Return cost", 2, 2);
    }
    super::myriad::fund(
        &mut g,
        match c.id {
            12708 => "u",
            16871 => "2uu",
            22670 => "uu",
            65906 => "1rr",
            _ => unreachable!(),
        },
    );
    let cast = |g: &GameState| {
        compute_legal_actions(g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==card))
    };
    assert!(cast(&g).is_none(), "no spell to target");
    let original = super::subject(&json!({"route":"divination","faces":["Divination"]})).remove(0);
    let other = g.create_object_from_definition(&original, B, Zone::Stack);
    g.push_to_stack(StackEntry::new(other, B));
    g.turn.priority_player = Some(A);
    let action = cast(&g).expect("a distinct spell makes casting legal");
    super::myriad::act(&mut g, A, action, &mut Response(other)).unwrap();
    assert_eq!(g.stack.len(), 2);
    let entry = g.stack.last().unwrap();
    assert_eq!(g.object(entry.object_id).unwrap().stable_id, key);
    assert_eq!(entry.targets, vec![Target::Object(other)]);
    if c.id == 16871 {
        resolve_stack_entry_with(&mut g, &mut SelectFirstDecisionMaker)
            .unwrap()
            .expect_complete();
        let now = g.find_object_by_stable_id(key).unwrap();
        assert!(g.player(A).unwrap().graveyard.contains(&now));
    }
}
pub(super) fn run(c: &Case) {
    let mut g = game();
    let kind = c.scenario.as_str();
    if kind == "spell" {
        if matches!(c.id, 12708 | 16871 | 22670 | 65906) {
            return counterspell(c);
        }
        let other = g.create_object_from_definition(&c.def, A, Zone::Graveyard);
        let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
        g.push_to_stack(StackEntry::new(id, A));
        let req = requirements(&g, c.def.spell_effect.as_ref().unwrap(), A, Some(id), None);
        assert!(!req.is_empty());
        assert!(
            req.iter()
                .all(|r| !r.legal_targets.contains(&Target::Object(id)))
        );
        assert!(
            req.iter()
                .any(|r| r.legal_targets.contains(&Target::Object(other))),
            "distinct card of same name"
        );
        return;
    }
    let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    g.remove_summoning_sickness(src);
    if matches!(kind, "cost" | "charge") {
        if kind == "charge" {
            g.add_counters(src, CounterType::Charge, 6).unwrap();
        }
        super::myriad::fund(&mut g, "1");
        let action = compute_legal_actions(&g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::ActivateAbility{source,..} if *source==src))
            .expect("activation targeting its own source");
        super::myriad::act(&mut g, A, action, &mut SelectFirstDecisionMaker).unwrap();
        let e = g.stack.last().unwrap();
        assert_eq!(e.targets, [Target::Object(src)]);
        if kind == "cost" {
            assert!(g.object(src).is_none());
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            assert!(validate_stack_entry_targets(&g, e).unwrap().2);
        } else {
            assert_eq!(g.counter_count(src, CounterType::Charge), 5);
        }
        resolve_stack_entry_with(&mut g, &mut SelectFirstDecisionMaker)
            .unwrap()
            .expect_complete();
        if kind == "cost" {
            assert_eq!(g.player(A).unwrap().graveyard.len(), 1);
            assert_eq!(g.player(A).unwrap().hand.len(), 0);
            assert_eq!(g.player(B).unwrap().life, 20);
        } else {
            assert_eq!(g.counter_count(src, CounterType::Charge), 6);
        }
        return;
    }
    if kind == "attack" {
        g.turn.phase = Phase::Combat;
        let mut combat = CombatState::default();
        combat.attackers.push(AttackerInfo {
            creature: src,
            target: AttackTarget::Player(B),
        });
        g.combat = Some(combat);
    }
    let mut expected = Target::Object(src);
    if kind == "player" {
        expected = Target::Player(A);
    }
    let control = if kind == "before" {
        let x = creature(&mut g, "Eligible", 1, 1);
        Some(g.move_object_by_effect(x, Zone::Graveyard).unwrap())
    } else if kind == "prohibited" {
        let x = creature(&mut g, "Witness", 1, 1);
        g.tap(x);
        Some(x)
    } else {
        None
    };
    let mut checked = 0;
    for a in &c.def.abilities {
        let p = match &a.kind {
            AbilityKind::Triggered(t) if !matches!(kind, "before" | "prohibited") => &t.effects,
            AbilityKind::Activated(t) => &t.effects,
            _ => continue,
        };
        let modes = (c.id == 49531).then_some([0]);
        let req = requirements(&g, p, A, Some(src), modes.as_ref().map(|m| m.as_slice()));
        if req.is_empty() {
            continue;
        }
        if c.id == 46726
            && req
                .iter()
                .any(|r| r.legal_targets.contains(&Target::Player(B)))
        {
            continue;
        }
        assert_eq!(req.len(), 1);
        if let Some(x) = control {
            assert!(!req[0].legal_targets.contains(&expected));
            assert!(
                req[0].legal_targets.contains(&Target::Object(x)),
                "valid alternative must exist"
            );
        } else {
            assert!(
                req[0].legal_targets.contains(&expected),
                "must include own source"
            );
            build_target_assignments(&req, std::slice::from_ref(&expected), 0).unwrap();
            if matches!(c.id, 944 | 24182) {
                assert_eq!(req[0].min_targets, 1);
                assert_eq!(req[0].legal_targets, [Target::Object(src)]);
            }
        }
        checked += 1;
    }
    assert_eq!(
        checked,
        if matches!(c.id, 27959 | 46278 | 71530) {
            2
        } else {
            1
        }
    );
}
