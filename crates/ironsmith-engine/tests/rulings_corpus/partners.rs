//! In-game consequences of Partner With and Background grants.
//! Commander pair legality is checked separately by the web-session tests.
use super::*;
use ironsmith::{
    ChooseSpec, DecisionMaker, Effect, StackEntry, Target, TriggerQueue,
    decisions::context::{BooleanContext, SelectObjectsContext, TargetsContext},
    effects::MoveToZoneEffect,
    game_loop::{
        put_triggers_on_stack_with_dm, resolve_stack_entry_with, try_drain_pending_trigger_events,
    },
};

struct Search {
    target: PlayerId,
    partner: ObjectId,
}
impl DecisionMaker for Search {
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        let target = Target::Player(self.target);
        assert!(c.requirements[0].legal_targets.contains(&target));
        vec![target]
    }
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        // The owner wants the card in hand; decline command-zone replacement.
        !c.description.to_ascii_lowercase().contains("command zone")
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let choices = c
            .candidates
            .iter()
            .filter(|o| o.legal)
            .map(|o| o.id)
            .collect::<Vec<_>>();
        assert!(
            choices.iter().all(|&id| id == self.partner),
            "a differently named card was searchable"
        );
        choices
    }
}

fn search(c: &Case, partner: &CardDefinition, commander: bool, target: PlayerId) {
    let mut g = game();
    let other = g.create_object_from_definition(partner, A, Zone::Library);
    let stable = g.object(other).unwrap().stable_id;
    let src = creature(&mut g, "Entry source", 1, 1);
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let physical = g.object(id).unwrap().stable_id;
    if commander {
        g.set_as_commander(id, A);
        g.set_as_commander(other, A);
    }
    // Neither a different name in the target library nor the partner in
    // somebody else's library may be selected.
    for owner in [A, B] {
        g.create_object_from_definition(&c.def, owner, Zone::Library);
    }
    let mut dm = Search {
        target,
        partner: other,
    };
    let movement = MoveToZoneEffect::new(ChooseSpec::SpecificObject(id), Zone::Battlefield, false);
    g.push_to_stack(StackEntry::ability(src, A, vec![Effect::new(movement)]));
    resolve_stack_entry_with(&mut g, &mut dm)
        .unwrap()
        .expect_complete();
    let source = g.find_object_by_stable_id(physical).unwrap();
    let mut queue = TriggerQueue::new();
    try_drain_pending_trigger_events(&mut g, &mut queue).unwrap();
    // Ignore any unrelated triggers, e.g. Soulblade Renewer's support.
    queue.entries.retain(|e| {
        e.source == source
            && e.ability.choices.iter().any(
                |s| matches!(s,ChooseSpec::Target(t) if matches!(t.as_ref(),ChooseSpec::Player(_))),
            )
    });
    assert_eq!(queue.entries.len(), 1, "one partner search trigger");
    put_triggers_on_stack_with_dm(&mut g, &mut queue, &mut dm).unwrap();
    assert_eq!(g.stack[0].targets, vec![Target::Player(target)]);
    resolve_stack_entry_with(&mut g, &mut dm)
        .unwrap()
        .expect_complete();
    let now = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(
        g.object(now).unwrap().zone,
        if target == A {
            Zone::Hand
        } else {
            Zone::Library
        }
    );
    assert_eq!(g.player(A).unwrap().hand.len(), usize::from(target == A));
    assert!(g.player(B).unwrap().hand.is_empty());
    if commander {
        assert!(g.is_commander(now) && g.is_commander(source));
    }
}

fn grants(c: &Case) {
    let mut g = game();
    let a = creature(&mut g, "First", 2, 2);
    let b = creature(&mut g, "Second", 3, 3);
    let ordinary = creature(&mut g, "Not designated", 2, 2);
    g.set_as_commander(a, A);
    g.set_as_commander(b, A);
    let bg = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    for id in [a, b] {
        if c.name == "Raised by Giants" {
            assert_eq!(g.current_power(id), Some(10));
            assert_eq!(g.current_toughness(id), Some(10));
            assert!(g.current_has_subtype(id, ironsmith::Subtype::Giant));
        } else {
            assert!(
                !g.current_abilities(id).unwrap().is_empty(),
                "no ability granted to {id:?}"
            );
        }
    }
    assert!(g.current_abilities(ordinary).unwrap().is_empty());
    assert_eq!(g.current_power(ordinary), Some(2));
    g.move_object_by_effect(bg, Zone::Exile).unwrap();
    for id in [a, b] {
        assert!(g.current_abilities(id).unwrap().is_empty());
    }
    assert_eq!(g.current_power(a), Some(2));
    assert_eq!(g.current_power(b), Some(3));
}

pub(super) fn run(c: &Case) {
    if c.scenario == "grant-both" {
        grants(c);
        return;
    }
    let mut fields = c.scenario.splitn(3, ':');
    let kind = fields.next().unwrap();
    let route = fields.next().unwrap();
    let name = fields.next().unwrap();
    let defs = super::subject(&serde_json::json!({"route":route,"faces":[name]}));
    for target in [A, B] {
        search(c, &defs[0], kind == "commander", target);
    }
}
