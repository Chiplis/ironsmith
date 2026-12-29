use ironsmith::game_loop::{
    build_target_assignments, compiled_target_plan,
    extract_target_requirements_from_program_with_modes, spell_has_legal_targets,
    validate_stack_entry_targets,
};
use ironsmith::{
    AbilityKind, CardId, ChooseSpec, GameState, PlayerFilter, PlayerId, ResolutionProgram,
    StackEntry, Target, Zone,
};
use std::path::{Path, PathBuf};

const A: PlayerId = PlayerId(0);
fn catalog() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/ui/public/cards")
}
fn definitions(path: &Path) -> Vec<ironsmith::cards::CardDefinition> {
    let bytes = std::fs::read(path).unwrap();
    // Read the typed definition directly. Registry transport checksums are
    // version-specific and are tested by catalog admission, not this pass.
    let mut json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    json["artifacts"]
        .as_array_mut()
        .into_iter()
        .flatten()
        .map(|artifact| {
            let mut def = ironsmith_runtime_catalog::artifact_materializer::materialize_definition(
                serde_json::from_value(artifact["payload"]["definition"].take()).unwrap(),
            )
            .unwrap_or_else(|e| panic!("{}: {e:?}", path.display()));
            def.card.id = CardId::new();
            def
        })
        .collect()
}

fn programs(def: &ironsmith::cards::CardDefinition) -> impl Iterator<Item = &ResolutionProgram> {
    def.spell_effect.iter().chain(
        def.abilities
            .iter()
            .filter_map(|ability| match &ability.kind {
                AbilityKind::Activated(a) => Some(&a.effects),
                AbilityKind::Triggered(t) => Some(&t.effects),
                _ => None,
            }),
    )
}

#[test]
fn compiled_declarations_cover_targeting_regressions() {
    let mut failures = vec![];
    for (file, count) in [
        ("role-reversal", 1),
        ("superior-numbers", 2),
        ("legerdemain", 2),
        ("chandra-s-ignition", 1),
        ("friendly-rivalry", 3),
        ("iroh-tea-master", 2),
        ("thorin-mountain-king", 2),
        ("spawnbroker", 2),
        ("gauntlets-of-chaos", 2),
        ("the-trickster-god-s-heist", 1),
    ] {
        let defs = definitions(&catalog().join(format!("{file}.json")));
        let shapes: Vec<_> = defs
            .iter()
            .flat_map(programs)
            .map(|program| {
                compiled_target_plan(program.flattened_default_effects())
                    .map(|plan| plan.specs().len())
            })
            .collect();
        if !shapes.contains(&Some(count)) {
            failures.push((file, shapes));
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
fn reflexive_declarations_belong_to_a_separate_program() {
    let defs = definitions(&catalog().join("thorin-mountain-king.json"));
    let trigger = defs
        .iter()
        .flat_map(programs)
        .flat_map(|p| p.flattened_default_effects())
        .find_map(|e| e.downcast_ref::<ironsmith::effects::ReflexiveTriggerEffect>())
        .unwrap();
    let inner = compiled_target_plan(&trigger.effects).expect("separate reflexive plan");
    assert_eq!(inner.specs(), trigger.choices);
    assert_eq!(inner.specs().len(), 1);
    assert_eq!(inner.specs()[0].count().min, 0);
    assert_eq!(inner.specs()[0].count().max, Some(1));
}

#[test]
fn a_tagged_action_can_supply_another_target_without_publishing_its_result_early() {
    for file in ["bionic-blow", "deadshot", "tandem-takedown", "venom-blast"] {
        let def = definitions(&catalog().join(format!("{file}.json"))).remove(0);
        let mut game = board();
        let source = game.create_object_from_definition(&def, A, Zone::Stack);
        game.object_mut(source).unwrap().x_value = Some(3);
        let program = def.spell_effect.as_ref().unwrap();
        let reqs = extract_target_requirements_from_program_with_modes(
            &game,
            program,
            A,
            Some(source),
            None,
        );
        assert_eq!(reqs.len(), 2, "{file}");
        assert!(reqs[0].announcement_tags.is_empty(), "{file}");
        assert!(reqs[0].distinct_player_group.is_some(), "{file}");
        assert_eq!(
            reqs[0].distinct_player_group, reqs[1].distinct_player_group,
            "{file}"
        );
        let first = reqs[0].legal_targets[0];
        assert!(
            build_target_assignments(&reqs, &[first, first], 0).is_err(),
            "{file}"
        );
        assert_eq!(audit(&game, program, source).unwrap(), 1, "{file}");
    }
}

fn board() -> GameState {
    let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
    game.turn.active_player = A;
    game.turn.priority_player = Some(A);
    game.turn.turn_number = 2;
    game.turn.phase = ironsmith::Phase::FirstMain;
    game.turn.step = None;
    for (file, owner) in [
        ("grizzly-bears", 0),
        ("isamaru-hound-of-konda", 0),
        ("bonesplitter", 0),
        ("mountain", 0),
        ("hill-giant", 1),
        ("ornithopter", 1),
        ("island", 1),
    ] {
        game.create_object_from_definition(
            &definitions(&catalog().join(format!("{file}.json")))[0],
            PlayerId(owner),
            Zone::Battlefield,
        );
    }
    game
}

/// Announcement binds "they control" to the player who chose the target.
/// `board` has a single opponent, who makes every delegated choice.
fn bind_delegated_chooser(spec: &mut ChooseSpec, chooser: PlayerId) {
    match spec {
        ChooseSpec::Target(inner) => bind_delegated_chooser(inner, chooser),
        ChooseSpec::Object(filter) if filter.controller == Some(PlayerFilter::IteratedPlayer) => {
            filter.controller = Some(PlayerFilter::Specific(chooser));
        }
        _ => {}
    }
}

fn audit(
    game: &GameState,
    program: &ResolutionProgram,
    source: ironsmith::ObjectId,
) -> Result<usize, String> {
    let effects = program.flattened_default_effects();
    let Some(plan) = compiled_target_plan(effects) else {
        return Ok(0);
    };
    let reqs =
        extract_target_requirements_from_program_with_modes(game, program, A, Some(source), None);
    let specs = plan.specs();
    if !reqs.iter().map(|r| &r.spec).eq(&specs) {
        return Err("changed declarations".into());
    }
    let can_cast = spell_has_legal_targets(game, effects, A, Some(source));
    // Enumerate the displayed domains independently of the engine's range
    // assignment. Use minimum-size and optional single picks. Equal flat
    // submissions can represent different splits between optional slots.
    let mut accepted = 0;
    let mut choices = vec![Vec::<Vec<Target>>::new()];
    for req in &reqs {
        let mut options = Vec::new();
        let mut pool = vec![Vec::<Target>::new()];
        let limit = req
            .min_targets
            .max(1)
            .min(req.max_targets.unwrap_or(usize::MAX))
            .min(req.legal_targets.len());
        for n in 0..=limit {
            if n >= req.min_targets {
                options.extend(pool.iter().cloned());
            }
            if n == limit {
                break;
            }
            let mut more = Vec::new();
            for items in pool {
                for t in &req.legal_targets {
                    if !items.contains(t) {
                        let mut v = items.clone();
                        v.push(*t);
                        more.push(v);
                    }
                }
            }
            pool = more;
        }
        let mut next = Vec::new();
        for prefix in choices {
            for slot in &options {
                let mut candidate = prefix.clone();
                candidate.push(slot.clone());
                next.push(candidate);
            }
        }
        choices = next;
    }
    let mut proposals = std::collections::HashMap::<Vec<Target>, bool>::new();
    for slots in choices {
        let offered = reqs.iter().enumerate().all(|(i, req)| {
            let slot = &slots[i];
            let in_group = req.legal_target_sets.is_empty()
                || req
                    .legal_target_sets
                    .iter()
                    .any(|group| slot.iter().all(|t| group.contains(t)));
            let distinct = req.distinct_player_group.is_none_or(|group| {
                (0..i).all(|j| {
                    reqs[j].distinct_player_group != Some(group)
                        || slot.iter().all(|t| !slots[j].contains(t))
                })
            });
            let pair = req
                .shared_player_group
                .as_ref()
                .and_then(|g| g.pair_constraint.as_ref())
                .is_none_or(|pair| {
                    slot.iter().all(|t| {
                        slots[pair.prior_requirement]
                            .first()
                            .is_some_and(|first| pair.allowed_pairs.contains(&(*first, *t)))
                    })
                });
            in_group
                && distinct
                && pair
                && req
                    .aggregate_constraint
                    .as_ref()
                    .is_none_or(|c| c.allows(slot))
        });
        *proposals
            .entry(slots.into_iter().flatten().collect())
            .or_default() |= offered;
    }
    for (selection, offered) in proposals {
        let bindings = build_target_assignments(&reqs, &selection, 0);
        if bindings.is_ok() != offered {
            return Err(format!(
                "offered={offered} selection={selection:?} announcement={bindings:?}"
            ));
        }
        let Ok(mut assignments) = bindings else { continue };
        for (req, assignment) in reqs.iter().zip(&mut assignments) {
            if req.chooser == Some(PlayerFilter::Opponent) {
                bind_delegated_chooser(&mut assignment.spec, PlayerId(1));
            }
        }
        accepted += 1;
        if selection.is_empty() {
            continue;
        }
        let mut entry = if game.object(source).unwrap().spell_effect.as_deref() == Some(program) {
            StackEntry::new(source, A)
        } else {
            StackEntry::ability(source, A, program.clone())
        }
        .with_targets(selection.clone())
        .with_target_assignments(assignments);
        entry.x_value = Some(3);
        let (valid, bound, _) =
            validate_stack_entry_targets(game, &entry).map_err(|e| format!("{e:?}"))?;
        if valid.len() != selection.len()
            || !bound
                .iter()
                .map(|a| &a.range)
                .eq(entry.target_assignments.iter().map(|a| &a.range))
        {
            return Err(format!(
                "selection {selection:?} changed at resolution to {valid:?}"
            ));
        }
    }
    if can_cast != (accepted > 0) {
        return Err(format!("castable={can_cast} accepted={accepted}"));
    }
    Ok(1)
}

#[test]
fn catalog_target_consistency() {
    let mut paths: Vec<_> = std::fs::read_dir(catalog())
        .unwrap()
        .map(|file| file.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    paths.sort();
    let reports = std::thread::scope(|scope| {
        let workers = paths
            .chunks(paths.len().div_ceil(3))
            .map(|chunk| scope.spawn(move || scan(chunk)))
            .collect::<Vec<_>>();
        workers
            .into_iter()
            .map(|worker| worker.join().unwrap())
            .collect::<Vec<_>>()
    });
    let checked: usize = reports.iter().map(|(count, _)| *count).sum();
    let failures: Vec<_> = reports
        .into_iter()
        .flat_map(|(_, failures)| failures)
        .collect();
    eprintln!("{} files, {checked} plans", paths.len());
    assert!(checked > 0 && failures.is_empty(), "{failures:?}");
}

fn scan(paths: &[PathBuf]) -> (usize, Vec<PathBuf>) {
    let base = board();
    let mut visited = 0;
    let mut checked = 0;
    let mut failures = vec![];
    for path in paths {
        visited += 1;
        for def in definitions(path) {
            if !programs(&def)
                .any(|p| compiled_target_plan(p.flattened_default_effects()).is_some())
            {
                continue;
            }
            let mut game = base.clone();
            let source = game.create_object_from_definition(
                &def,
                A,
                if def.spell_effect.is_some() {
                    Zone::Stack
                } else {
                    Zone::Hand
                },
            );
            game.object_mut(source).unwrap().x_value = Some(3);
            for p in programs(&def) {
                match audit(&game, p, source) {
                    Ok(count) => checked += count,
                    Err(e) => {
                        eprintln!("{} {e}", path.display());
                        failures.push(path.clone());
                    }
                }
            }
        }
        if visited % 1000 == 0 {
            eprintln!(
                "{visited} files, {checked} plans, {} failures",
                failures.len()
            );
        }
    }
    (checked, failures)
}
