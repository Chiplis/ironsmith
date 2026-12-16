// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;

#[test]
fn java_simulation_plays_and_waits() {
    let _restore = crate::planner::AnalysisSettings::enter();
    ironsmith::game_loop::set_priority_analysis_deferred(true);
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let mut memory = Memory::new(7);
    let queue = crate::TriggerQueue::new();
    let cursor = ironsmith::PriorityLoopState::new(2);
    let mut cases = 0;
    for line in include_str!("search.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let (mut g, p, _, _) = setup();
        g.turn.phase = if f[0] == "1" {
            Phase::FirstMain
        } else {
            Phase::NextMain
        };
        g.turn.priority_player = Some(p);
        g.turn.turn_number = 5;
        let source = g.create_object_from_definition(&forest, p, Zone::Battlefield);
        let mut actions = vec![];
        let mut expected = LegalAction::PassPriority;
        for (name, side, haste) in [("Probe", f[1], f[3] == "true"), ("Other", f[2], false)] {
            let n = side.parse().unwrap();
            if n == 0 {
                continue;
            }
            let builder = creature(name, (n, n)).mana_cost(mana(1));
            let card = if haste { builder.haste() } else { builder }.build();
            let action = cast(g.create_object_from_definition(&card, p, Zone::Hand));
            if name == f[4] {
                expected = action.clone()
            }
            actions.push(action);
        }
        actions.push(LegalAction::PassPriority);
        let ctx = PriorityContext::new(&g, p, actions).unwrap();
        let mut counts = [0; 3];
        assert_eq!(
            pick(
                &g,
                &queue,
                &cursor,
                &ctx,
                &mut memory,
                DeckStats::default(),
                &mut counts
            )
            .map(|play| play.action),
            Some(expected),
            "{line}"
        );
        assert!(ironsmith::game_loop::priority_analysis_deferred());
        assert!(counts[1] > 0, "{line}");
        assert!(!g.is_tapped(source));
        assert_eq!(g.battlefield.len(), 1);
        cases += 1;
    }
    assert_eq!(cases, 36);
}

#[test]
fn java_simulation_damage_targets() {
    compare_damage(include_str!("targets.txt"), false, 60);
}

#[test]
fn java_waiting_for_blockers() {
    compare_damage(include_str!("delay.txt"), true, 36);
}

fn compare_damage(rows: &str, before: bool, expected_count: usize) {
    let kind = if before { "Instant" } else { "Sorcery" };
    let mut errors = vec![];
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let damage = compile(
        "Flame",
        &format!("Mana cost: {{1}}\nType: {kind}\nFlame deals 3 damage to any target."),
    );
    let queue = crate::TriggerQueue::new();
    let cursor = ironsmith::PriorityLoopState::new(2);
    let mut cases = 0;
    for line in rows.lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let (mut g, p, q, mut agent) = setup();
        g.turn.priority_player = Some(p);
        g.turn.phase = if before {
            Phase::FirstMain
        } else {
            Phase::NextMain
        };
        g.turn.turn_number = 5;
        g.players[q.index()].life = f[0].parse().unwrap();
        g.create_object_from_definition(&forest, p, Zone::Battlefield);
        let mut legal = vec![Target::Player(p), Target::Player(q)];
        let mut expected = match f[3] {
            "opponent" => Some(Target::Player(q)),
            "self" => Some(Target::Player(p)),
            _ => None,
        };
        for (i, name) in [
            (1, "Enemy"),
            (2, if before { "Attacker" } else { "Second" }),
        ] {
            let n = f[i].parse().unwrap();
            if n == 0 {
                continue;
            }
            let def = creature(name, (n, n)).mana_cost(mana(1)).build();
            let id = g.create_object_from_definition(
                &def,
                if before && i == 2 { p } else { q },
                Zone::Battlefield,
            );
            g.remove_summoning_sickness(id);
            legal.push(Target::Object(id));
            if name == f[3] {
                expected = Some(Target::Object(id))
            }
        }
        let id = g.create_object_from_definition(&damage, p, Zone::Hand);
        let ctx = PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
        let mut counts = [0; 3];
        let move_ = pick(
            &g,
            &queue,
            &cursor,
            &ctx,
            &mut agent.forge[p.index()],
            DeckStats::default(),
            &mut counts,
        )
        .unwrap();
        agent.forge[p.index()].suggestion = Some(move_);
        let action = agent.decide_priority(&g, &ctx);
        let pass = action == LegalAction::PassPriority;
        assert!(pass || action == cast(id), "{line}");
        let c = TargetsContext::new(p, id, "", vec![TargetRequirementContext::single("", legal)]);
        let answer = if pass {
            None
        } else {
            let targets = agent.decide_targets(&g, &c);
            assert_eq!(targets.len(), 1);
            Some(targets[0])
        };
        if answer != expected {
            errors.push((
                line,
                answer.map(|t| match t {
                    Target::Player(id) => {
                        if id == q {
                            "opponent".to_string()
                        } else {
                            "self".to_string()
                        }
                    }
                    Target::Object(id) => g.object(id).unwrap().name.to_string(),
                }),
            ));
        }
        // A lethal first target is the maximum possible score and prunes
        // the remaining branches. Nonlethal games must explore alternatives.
        let min = if g.players[q.index()].life <= 3 { 1 } else { 2 };
        assert!(counts[1] >= min, "target alternatives missing for {line}");
        cases += 1;
    }
    assert_eq!(cases, expected_count);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        errors
    );
}

#[test]
fn standalone_simulation_uses_the_actors_deck_and_seat() {
    let mut g = GameState::new(vec!["A".into(), "B".into(), "C".into()], 20);
    let p = PlayerId::from_index(2);
    g.turn.active_player = p;
    g.turn.priority_player = Some(p);
    g.turn.turn_number = 8;
    g.turn.phase = Phase::NextMain;
    g.turn.step = None;
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let unit = creature("Threat", (3, 3)).mana_cost(mana(1)).build();
    let mut controller = ForgeController::new(7);
    controller.set_simulation_seat(p, Profile::Default, &[forest.clone(), unit.clone()]);
    let source = g.create_object_from_definition(&forest, p, Zone::Battlefield);
    let id = g.create_object_from_definition(&unit, p, Zone::Hand);
    let ctx = PriorityContext::new(&g, p, vec![cast(id), LegalAction::PassPriority]).unwrap();
    assert_eq!(controller.decide_priority(&g, &ctx), cast(id));
    assert_eq!(controller.search_counts(p)[..2], [1, 1]);
    assert_eq!(controller.search_counts(PlayerId::from_index(0)), [0; 3]);
    assert!(!g.is_tapped(source));
    assert_eq!(g.battlefield.len(), 1);
}
