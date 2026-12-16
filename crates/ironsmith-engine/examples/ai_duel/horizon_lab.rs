//! Replay each action from the same deal. The teacher can observe outcomes,
//! but its private draws are never encoded in the student's inputs.
use crate::{
    duel::Duel,
    horizon::{Probe, Row},
    interaction::Lists,
    *,
};
use ironsmith::decision::GameResult;
use serde_json::json;
pub(crate) struct Puzzle {
    pub(crate) game: GameState,
    pub(crate) decks: [Vec<CardDefinition>; 2],
    pub(crate) lists: Lists,
    pub(crate) seat: usize,
    pub(crate) kind: usize,
}
pub(crate) fn position(seed: u64, held: bool, swift: &CardDefinition) -> Puzzle {
    let kind = seed as usize % 3;
    let seat = usize::from(kind != 0);
    let mut rng = Rng(seed.wrapping_mul(113));
    let mut dice = |n: u64| (rng.next() % n) as i32;
    let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
    game.players[0].life = 4 + dice(10);
    game.players[1].life = 4 + dice(10);
    let mut decks = [vec![], vec![]];
    let land = CardDefinitionBuilder::new(CardId::new(), "Mountain")
        .card_types(vec![CardType::Land])
        .subtypes(vec![Subtype::Mountain])
        .build();
    let cost = ManaCost::from_symbols(vec![ManaSymbol::Red]);
    let body = |name, p, t| curriculum::creature(name, (p, t)).mana_cost(cost.clone());
    let threat = if held {
        swift.clone()
    } else {
        body("Sprinter", 1 + dice(2), 1 + dice(2))
            .haste()
            .prowess()
            .build()
    };
    let guard = body("Guard", 1 + dice(3), 1 + dice(3)).build();
    let rival = body("Runner", 1 + dice(3), 1 + dice(2)).haste().build();
    let spell = |n: i32, fast: bool| {
        let mut b = CardDefinitionBuilder::new(
            CardId::new(),
            &format!("{} {n}", if fast { "Quick" } else { "Slow" }),
        )
        .card_types(vec![if fast {
            CardType::Instant
        } else {
            CardType::Sorcery
        }])
        .mana_cost(cost.clone());
        b = b.with_spell_effect(if n == 0 {
            vec![Effect::draw(1)]
        } else {
            vec![Effect::deal_damage(n, ChooseSpec::AnyTarget)]
        });
        b.build()
    };
    let mut add = |i: usize, d: &CardDefinition, z: Zone| {
        let id = game.create_object_from_definition(d, PlayerId::from_index(i as u8), z);
        if z == Zone::Battlefield {
            game.remove_summoning_sickness(id)
        }
        decks[i].push(d.clone());
    };
    for i in 0..2 {
        for _ in 0..5 {
            add(i, &land, Zone::Library);
        }
        for _ in 0..4 {
            let draw = match dice(5) {
                0 => land.clone(),
                1 => rival.clone(),
                2 if i == 0 => threat.clone(),
                _ => spell(dice(4), dice(2) == 0),
            };
            add(i, &draw, Zone::Library);
        }
        for _ in 0..1 + dice(3) {
            add(i, &land, Zone::Battlefield);
        }
    }
    if kind != 0 || dice(2) == 0 {
        add(0, &threat, Zone::Battlefield);
    }
    if kind == 2 || dice(2) == 0 {
        add(0, &rival, Zone::Battlefield);
    }
    if dice(2) == 0 {
        add(1, &guard, Zone::Battlefield);
    }
    if kind == 0 || dice(2) == 0 {
        add(0, &threat, Zone::Hand);
    }
    add(0, &spell(dice(4), false), Zone::Hand);
    if dice(2) == 0 {
        add(0, &spell(dice(4), true), Zone::Hand);
    }
    if kind != 0 || dice(2) == 0 {
        add(1, &spell(2 + dice(2), true), Zone::Hand);
    }
    if kind == 1 || dice(2) == 0 {
        add(1, &spell(dice(4), true), Zone::Hand);
    }
    if dice(2) == 0 {
        add(1, &guard, Zone::Hand);
    }
    let lists = Lists::new([&decks[0], &decks[1]]);
    Puzzle {
        game,
        decks,
        lists,
        seat,
        kind,
    }
}
struct Outcome {
    score: i32,
    winner: Option<usize>,
    menu: Option<(Vec<Row>, usize)>,
}
fn play(
    l: &Puzzle,
    model: &Model,
    rival: &Model,
    teach: bool,
    force: Option<usize>,
) -> Result<Outcome, String> {
    let mut a = Agent::predictor(rival, &l.lists);
    a.seats[l.seat] = Seat::Network(model);
    a.spells = true;
    a.prompts.trace = true;
    a.planner.load([&l.decks[0], &l.decks[1]]);
    a.horizon = teach.then(|| {
        Box::new(Probe {
            seat: l.seat,
            kind: l.kind,
            force,
            first: None,
        })
    });
    let mut d = Duel::new(l.game.clone());
    let mut winner = None;
    while d.game.turn.turn_number - l.game.turn.turn_number < 3 {
        a.prompts.snapshot(&d.game);
        if let Some(r) = d.step(&mut a, true)? {
            if let GameResult::Winner(w) = r {
                winner = Some(w.index());
            }
            break;
        }
    }
    let g = &d.game;
    let strength = |i: usize| {
        let p = &g.players[i];
        let mut score = 3 * p.life + 2 * p.hand.len() as i32;
        for &id in &g.battlefield {
            let o = g.object(id).unwrap();
            if g.controller_of(o).index() == i {
                if o.is_creature() {
                    score += 2
                        + g.calculated_power(id).unwrap_or(0)
                        + g.calculated_toughness(id).unwrap_or(0)
                        + i32::from(academy::payoff(o));
                } else if o.is_land() {
                    score += 1;
                }
            }
        }
        score
    };
    let score = match winner {
        Some(w) if w == l.seat => 100,
        Some(_) => -100,
        None => (strength(l.seat) - strength(l.seat ^ 1)).clamp(-90, 90),
    };
    Ok(Outcome {
        score,
        winner,
        menu: a.horizon.and_then(|t| t.first),
    })
}
pub fn run(args: &[String]) -> Result<(), String> {
    let [mode, path, other, first, count] = args else {
        return Err("horizon (teach|test) candidate.json opponent.json first count".into());
    };
    let first = first.parse::<u64>().map_err(|e| e.to_string())?;
    let count = count.parse::<u64>().map_err(|e| e.to_string())?;
    if !matches!(mode.as_str(), "teach" | "test") {
        return Err("invalid horizon mode".into());
    }
    let model = Model::load(path)?;
    let rival = Model::load(other)?;
    let swift = academy_lab::swift()?;
    for seed in first..first.checked_add(count).ok_or("range overflow")? {
        let l = position(seed, mode == "test", &swift);
        let v = play(&l, &model, &rival, mode == "teach", None)?;
        let mut menus = vec![];
        if mode == "teach"
            && let Some((rows, pick)) = &v.menu
        {
            let mut q = vec![];
            for i in 0..rows.len() {
                if i == *pick {
                    q.push(v.score);
                } else {
                    let alt = play(&l, &model, &rival, true, Some(i))?;
                    if alt.menu.as_ref() != Some(&(rows.clone(), i)) {
                        return Err("diverged before probe".into());
                    }
                    q.push(alt.score);
                }
            }
            menus.push(json!({"x":rows,"q":q,"pick":pick,"depth":0}));
        }
        println!(
            "{}",
            json!({"seed":seed,"kind":l.kind,"score":v.score,"winner":v.winner,"seat":l.seat,"menus":menus,"choice":v.menu.is_some()})
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn baseline_and_unforced_probe_agree_on_all_three_curricula() {
        let m = crate::finishers::tests::test_model("sequences", "lines-v1");
        let swift = crate::academy_lab::swift().unwrap();
        let mut exercised = [false; 3];
        for seed in 0..18 {
            let l = position(seed, false, &swift);
            let reference = play(&l, &m, &m, false, None).unwrap();
            let recorded = play(&l, &m, &m, true, None).unwrap();
            assert_eq!(
                (reference.winner, reference.score),
                (recorded.winner, recorded.score)
            );
            if let Some((x, pick)) = recorded.menu {
                exercised[l.kind] = true;
                let other = (pick + 1) % x.len();
                let replay = play(&l, &m, &m, true, Some(other)).unwrap();
                assert_eq!(replay.menu, Some((x, other)));
            }
        }
        assert!(exercised.into_iter().all(|v| v));
    }
}
