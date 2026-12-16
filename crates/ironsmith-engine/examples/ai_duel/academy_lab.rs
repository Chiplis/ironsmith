//! Native-only curriculum. Search branches are actual independent IronSmith
//! turns, with the same priority planner and combat driver as the arena.
use crate::{
    academy::{Row, Trace},
    duel::Duel,
    interaction::Lists,
    *,
};
use ironsmith::{Ability, ObjectFilter, PlayerFilter, decision::GameResult, triggers::Trigger};
use ironsmith_core::Until;
use serde_json::{Value, json};

const FAMILIES: [&str; 8] = [
    "prowess",
    "stacking",
    "timing",
    "noncreature",
    "spells",
    "second",
    "trample",
    "double",
];
struct Lesson {
    teach: bool,
    game: GameState,
    decks: [Vec<CardDefinition>; 2],
    lists: Lists,
    family: &'static str,
}
fn position(seed: u64, hold: bool, swift: &CardDefinition) -> Lesson {
    let k = seed as usize % FAMILIES.len();
    let mut rng = Rng(seed.wrapping_mul(31));
    let mut next = |n: u64| (rng.next() % n) as i32;
    let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
    let mut decks = [vec![], vec![]];
    let land = CardDefinitionBuilder::new(CardId::new(), "Mountain")
        .card_types(vec![CardType::Land])
        .subtypes(vec![Subtype::Mountain])
        .build();
    let mut add = |p: usize, card: &CardDefinition, z: Zone| {
        let id = game.create_object_from_definition(card, PlayerId::from_index(p as u8), z);
        if z == Zone::Battlefield {
            game.remove_summoning_sickness(id);
        }
        decks[p].push(card.clone());
    };
    for p in 0..2 {
        for _ in 0..8 {
            add(p, &land, Zone::Library);
        }
    }
    let mana = 1 + next(3);
    for _ in 0..mana {
        add(0, &land, Zone::Battlefield);
    }
    let cost = ManaCost::from_symbols(vec![ManaSymbol::Red]);
    let body = |name: &str, p, t| curriculum::creature(name, (p, t)).mana_cost(cost.clone());
    let boosts = 1 + next(2);
    let pay = body(
        if hold { "Challenger" } else { "Student" },
        1 + next(2),
        1 + next(3),
    )
    .haste();
    let payoff = match k {
        3..=5 => {
            let mut trig = ironsmith::triggers::SpellCastTrigger::new(
                match k {
                    3 => Some(ObjectFilter::noncreature_spell()),
                    4 => Some(ObjectFilter::instant_or_sorcery()),
                    _ => None,
                },
                PlayerFilter::You,
            );
            if k == 5 {
                trig.exact_spells_this_turn = Some(2);
            }
            pay.with_ability(Ability::triggered(
                Trigger::new(trig),
                vec![Effect::pump(
                    boosts,
                    1,
                    ChooseSpec::Source,
                    Until::EndOfTurn,
                )],
            ))
            .build()
        }
        6 => pay.prowess().trample().build(),
        7 => pay.prowess().double_strike().build(),
        _ if hold => swift.clone(),
        _ => pay.prowess().build(),
    };
    let board = k == 1 || k == 2 || (k > 2 && next(2) == 1);
    if board {
        add(0, &payoff, Zone::Battlefield);
    }
    if k == 1 {
        add(0, &payoff, Zone::Battlefield);
    }
    if k == 6 || k == 7 || next(3) == 0 {
        let guard = body("Guard", 1 + next(3), 1 + next(4)).build();
        add(1, &guard, Zone::Battlefield);
        if next(4) == 0 {
            add(1, &guard, Zone::Battlefield);
        }
    }
    let mut hand = vec![];
    if !board || next(4) == 0 {
        hand.push(payoff);
    }
    let count = if hand.is_empty() { 2 } else { 1 } + next(2);
    for i in 0..count {
        let free = next(4) == 0 && k != 2;
        let instant = k == 2 || next(2) == 0;
        let kind = if free {
            CardType::Artifact
        } else if instant {
            CardType::Instant
        } else {
            CardType::Sorcery
        };
        let mut spell = CardDefinitionBuilder::new(CardId::new(), &format!("Exercise {i}"))
            .card_types(vec![kind])
            .mana_cost(if free {
                ManaCost::from_symbols(vec![ManaSymbol::Generic(0)])
            } else {
                cost.clone()
            });
        if !free {
            spell = spell.with_spell_effect(if next(3) == 0 {
                vec![Effect::draw(1)]
            } else {
                vec![Effect::deal_damage(1 + next(3), ChooseSpec::AnyTarget)]
            });
        }
        hand.push(spell.build());
    }
    if next(3) == 0 {
        hand.push(body("Runner", 1 + next(3), 2).haste().build());
    }
    for i in (1..hand.len()).rev() {
        hand.swap(i, next((i + 1) as u64) as usize);
    }
    for c in hand {
        add(0, &c, Zone::Hand);
    }
    game.players[1].life = 3 + next(10);
    let lists = Lists::new([&decks[0], &decks[1]]);
    Lesson {
        teach: !hold,
        game,
        decks,
        lists,
        family: FAMILIES[k],
    }
}
struct Outcome {
    score: i32,
    win: bool,
    path: Vec<(Vec<Row>, usize)>,
}
fn rollout(l: &Lesson, model: &Model, prefix: &[usize]) -> Result<Outcome, String> {
    let mut a = Agent::predictor(model, &l.lists);
    a.spells = true;
    a.prompts.trace = true;
    a.planner.load([&l.decks[0], &l.decks[1]]);
    a.lesson = Some(Box::new(Trace {
        teach: l.teach,
        prefix: prefix.to_vec(),
        path: vec![],
    }));
    let mut duel = Duel::new(l.game.clone());
    let mut win = false;
    while duel.game.turn.turn_number == l.game.turn.turn_number {
        a.prompts.snapshot(&duel.game);
        if let Some(r) = duel.step(&mut a, true)? {
            win = matches!(r,GameResult::Winner(w) if w.index()==0);
            break;
        }
    }
    let g = &duel.game;
    // Wins dominate. Otherwise credit damage and surviving material, with a
    // small hand tiebreak. Temporary boosts expire at cleanup.
    let mut score =
        4 * (l.game.players[1].life - g.players[1].life) + g.players[0].hand.len() as i32;
    for &id in &g.battlefield {
        let o = g.object(id).unwrap();
        if o.is_creature() {
            score += (if g.controller_of(o).index() == 0 {
                1
            } else {
                -1
            }) * (2 + o.power().unwrap_or(0) + o.toughness().unwrap_or(0));
        }
    }
    let t = a.lesson.unwrap();
    if t.path.len() < prefix.len() {
        return Err("teacher prefix was not reached".into());
    }
    Ok(Outcome {
        score: if win { 100 } else { score.clamp(-99, 99) },
        win,
        path: t.path,
    })
}
fn search(
    l: &Lesson,
    m: &Model,
    o: &Outcome,
    prefix: &mut Vec<usize>,
    menus: &mut Vec<Value>,
    branches: &mut usize,
) -> Result<i32, String> {
    let d = prefix.len();
    if d >= 3 || o.path.len() <= d {
        return Ok(o.score);
    }
    let (rows, pick) = &o.path[d];
    let mut q = vec![];
    for i in 0..rows.len() {
        prefix.push(i);
        let alt;
        let next = if i == *pick {
            o
        } else {
            alt = rollout(l, m, prefix)?;
            *branches += 1;
            if alt.path[d].0 != *rows {
                return Err("non-replayable decision".into());
            }
            &alt
        };
        q.push(search(l, m, next, prefix, menus, branches)?);
        prefix.pop();
    }
    let best = *q.iter().max().unwrap();
    menus.push(json!({"depth":d,"x":rows,"q":q,"pick":pick}));
    Ok(best)
}
pub(crate) fn swift() -> Result<CardDefinition, String> {
    ironsmith_compiler_runtime::compile_to_runtime_definition("Monastery Swiftspear","Mana cost: {R}\nType: Creature — Human Monk\nPower/Toughness: 1/2\nHaste\nProwess (Whenever you cast a noncreature spell, this creature gets +1/+1 until end of turn.)",false).map_err(|e|format!("{e:?}"))
}
// Optional post-game input. Rebuild a small turn from a redacted
// position, never a player's identity, hidden hand or future draw order.
fn review(catalog: &Value, row: &Value) -> Result<Lesson, String> {
    let fields = ["seed", "family", "life", "hand", "field", "opposition"];
    let obj = row.as_object().ok_or("expected an object")?;
    if obj.len() != fields.len() || !fields.iter().all(|k| obj.contains_key(*k)) {
        return Err("expected seed, family, life, hand, field and opposition only".into());
    }
    let family = FAMILIES
        .into_iter()
        .find(|&f| row["family"] == f)
        .ok_or("unknown lesson family")?;
    let life: [i32; 2] = serde_json::from_value(row["life"].clone()).map_err(|e| e.to_string())?;
    if life.iter().any(|n| !(1..=40).contains(n)) {
        return Err("invalid starting life".into());
    }
    let mut game = GameState::new(vec!["A".into(), "B".into()], 20);
    let mut decks = [vec![], vec![]];
    let filler = CardDefinitionBuilder::new(CardId::new(), "Mountain")
        .card_types(vec![CardType::Land])
        .subtypes(vec![Subtype::Mountain])
        .build();
    for i in 0..2 {
        game.players[i].life = life[i];
        for _ in 0..8 {
            game.create_object_from_definition(
                &filler,
                PlayerId::from_index(i as u8),
                Zone::Library,
            );
            decks[i].push(filler.clone());
        }
    }
    for (field, p, z, cap) in [
        ("hand", 0, Zone::Hand, 5),
        ("field", 0, Zone::Battlefield, 12),
        ("opposition", 1, Zone::Battlefield, 8),
    ] {
        let names = row[field].as_array().ok_or("expected card names")?;
        if names.len() > cap {
            return Err(format!("too many cards in {field}"));
        }
        for v in names {
            let name = v.as_str().ok_or("expected card name")?;
            let text = catalog["cards"][name]
                .as_str()
                .ok_or_else(|| format!("missing {name}"))?;
            let card = ironsmith_compiler_runtime::compile_to_runtime_definition(name, text, false)
                .map_err(|e| format!("{e:?}"))?;
            if z == Zone::Battlefield
                && !cards::face(&card).card_types.iter().any(|k| {
                    matches!(
                        k,
                        CardType::Land
                            | CardType::Creature
                            | CardType::Artifact
                            | CardType::Enchantment
                    )
                })
            {
                return Err("unsupported permanent".into());
            }
            let id = game.create_object_from_definition(&card, PlayerId::from_index(p as u8), z);
            if z == Zone::Battlefield {
                game.remove_summoning_sickness(id);
            }
            decks[p].push(card);
        }
    }
    let lists = Lists::new([&decks[0], &decks[1]]);
    Ok(Lesson {
        game,
        decks,
        lists,
        family,
        teach: true,
    })
}

fn evaluate(lesson: &Lesson, m: &Model, seed: u64) -> Result<Value, String> {
    let out = rollout(lesson, m, &[])?;
    let mut rows = vec![];
    let mut branches = 1;
    let best = if lesson.teach {
        search(lesson, m, &out, &mut vec![], &mut rows, &mut branches)?
    } else {
        out.score
    };
    Ok(
        json!({"seed":seed,"family":lesson.family,"score":out.score,"win":out.win,"best":best,"branches":branches,"picks":out.path.iter().map(|(_,i)|i).collect::<Vec<_>>(),"menus":rows}),
    )
}

pub fn run(args: &[String]) -> Result<(), String> {
    let [mode, path, first, count] = args else {
        return Err("academy (teach|probe|test) model.json seed count".into());
    };
    if mode == "review" {
        use std::io::BufRead;
        let model = Model::load(path)?;
        let catalog: Value =
            serde_json::from_slice(&std::fs::read(first).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        let stream =
            std::io::BufReader::new(std::fs::File::open(count).map_err(|e| e.to_string())?);
        for line in stream.lines() {
            let row: Value = serde_json::from_str(&line.map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
            let seed = row["seed"].as_u64().ok_or("expected numeric seed")?;
            let lesson = review(&catalog, &row)?;
            println!("{}", evaluate(&lesson, &model, seed)?);
        }
        return Ok(());
    }
    let first = first.parse::<u64>().map_err(|e| e.to_string())?;
    let count = count.parse::<u64>().map_err(|e| e.to_string())?;
    let m = Model::load(path)?;
    let swift = swift()?;
    if !matches!(mode.as_str(), "teach" | "probe" | "test") {
        return Err("unknown academy mode".into());
    }
    for seed in first..first.checked_add(count).ok_or("range overflow")? {
        let mut lesson = position(seed, mode == "test", &swift);
        lesson.teach = mode == "teach";
        println!("{}", evaluate(&lesson, &m, seed)?);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn real_swiftspear_is_a_trigger_source() {
        let c = swift().unwrap();
        assert!(academy::payoff(&cards::face(&c)));
    }
    #[test]
    fn hidden_fields_rejected_and_review_runs_real_combat() {
        let swift = swift().unwrap();
        let catalog = json!({"cards":{"Mountain":"Type: Basic Land — Mountain","Monastery Swiftspear":"Mana cost: {R}\nType: Creature — Human Monk\nPower/Toughness: 1/2\nHaste\nProwess","Lightning Bolt":"Mana cost: {R}\nType: Instant\nLightning Bolt deals 3 damage to any target."}});
        let mut row = json!({"seed":42,"family":"stacking","hand":["Lightning Bolt"],"field":["Mountain","Monastery Swiftspear","Monastery Swiftspear"],"opposition":[],"life":[20,7]});
        let l = review(&catalog, &row).unwrap();
        assert_eq!(
            l.decks[0]
                .iter()
                .filter(|x| x.name() == swift.name())
                .count(),
            2
        );
        let model = crate::finishers::tests::test_model("sequences", "lines-v1");
        let sample = evaluate(&l, &model, 42).unwrap();
        assert_eq!(sample["best"], 100);
        assert!(sample["branches"].as_u64().unwrap() >= 2);
        row["opponent_hand"] = json!(["Counterspell"]);
        assert!(review(&catalog, &row).is_err());
    }
}
