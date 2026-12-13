//! One-turn counterfactuals. The decision maker supplies declarations, targets
//! and payments. Only the engine changes zones, assigns damage or ends games.
use crate::{
    CardDefinitionBuilder as Builder, CardId, CardType, ChooseSpec, Effect, GameState, ManaCost,
    ManaSymbol, PlayerId, PowerToughness, Rng, TriggerQueue, Zone, policy::Dense,
};
use ironsmith::{
    AlternativeCastingMethod as Method, CastingMethod, CombatState, ExecutionProgress, ObjectId,
    cost::TotalCost,
    costs::Cost,
    decision::{DecisionMaker, GameResult, LegalAction},
    decisions::{
        context::*,
        spec::{AttackerDeclaration, BlockerDeclaration},
    },
    game_state::Target,
    target::{ObjectFilter, PlayerFilter},
};
use serde_json::json;

pub const SCHEMA: &str = "ironsmith-mechanics-v1";
pub const FEATURES: usize = 24;
pub(crate) type Body = (i32, i32);
pub(crate) fn creature(name: &str, (p, t): Body) -> Builder {
    Builder::new(CardId::new(), name)
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(p, t))
}
pub(crate) fn mana(n: u32) -> ManaCost {
    ManaCost::from_symbols(vec![ManaSymbol::Green]).add_generic(n - 1)
}
fn setup(lands: u32) -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
    let forest = Builder::new(CardId::new(), "Forest")
        .card_types(vec![CardType::Land])
        .subtypes(vec![crate::Subtype::Forest])
        .build();
    for i in 0..2 {
        for _ in 0..3 {
            g.create_object_from_definition(&forest, PlayerId::from_index(i), Zone::Library);
        }
    }
    for _ in 0..lands {
        g.create_object_from_definition(&forest, PlayerId::from_index(0), Zone::Battlefield);
    }
    g
}

#[derive(Default)]
struct Line {
    attack: bool,
    touch: bool,
    blocks: Vec<ObjectId>,
    expected_blockers: Option<Vec<ObjectId>>,
    expected_minimum: Option<usize>,
    spell: Option<(ObjectId, bool)>,
    bounce: Option<ObjectId>,
    target: Option<Target>,
}
impl DecisionMaker for Line {
    fn on_action_cancelled(&mut self, _: &GameState, reason: &str) {
        panic!("invalid lesson: {reason}")
    }
    fn decide_priority(&mut self, _: &GameState, c: &PriorityContext) -> LegalAction {
        if let Some((id, alt)) = self.spell {
            for action in &c.actions {
                if let LegalAction::CastSpell {
                    spell_id,
                    casting_method,
                    ..
                } = action
                {
                    if *spell_id == id
                        && matches!(
                            (alt, casting_method),
                            (false, CastingMethod::Normal)
                                | (
                                    false,
                                    CastingMethod::PlayFrom {
                                        use_alternative: None,
                                        ..
                                    }
                                )
                                | (true, CastingMethod::Alternative(0))
                        )
                    {
                        self.spell = None;
                        return action.clone();
                    }
                }
            }
        }
        LegalAction::PassPriority
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let id = self.bounce.take().expect("expected return cost");
        assert!(c.candidates.iter().any(|v| v.id == id && v.legal));
        vec![id]
    }
    fn decide_targets(&mut self, _: &GameState, c: &TargetsContext) -> Vec<Target> {
        let t = self.target.take().unwrap();
        assert!(c.requirements[0].legal_targets.contains(&t));
        vec![t]
    }
    fn decide_attackers(
        &mut self,
        _: &GameState,
        c: &AttackersContext,
    ) -> Vec<AttackerDeclaration> {
        if !self.attack {
            return vec![];
        }
        c.attacker_options
            .iter()
            .map(|v| AttackerDeclaration {
                creature: v.creature,
                target: v.valid_targets[0].clone(),
            })
            .collect()
    }
    fn decide_blockers(&mut self, _: &GameState, c: &BlockersContext) -> Vec<BlockerDeclaration> {
        if let Some(minimum) = self.expected_minimum.take() {
            assert_eq!(c.blocker_options[0].min_blockers, minimum);
        }
        if let Some(mut expected) = self.expected_blockers.take() {
            let [opt] = c.blocker_options.as_slice() else {
                panic!("expected one attacker")
            };
            let mut offered: Vec<_> = opt.valid_blockers.iter().map(|b| b.0).collect();
            expected.sort();
            offered.sort();
            assert_eq!(offered, expected, "engine legal menu differs from lesson");
        }
        self.blocks
            .drain(..)
            .map(|blocker| {
                let opt = &c.blocker_options[0];
                assert!(opt.valid_blockers.iter().any(|x| x.0 == blocker));
                BlockerDeclaration {
                    blocker,
                    blocking: opt.attacker,
                }
            })
            .collect()
    }
    // Fixed attacking opponent assigns lethal in declaration order, then
    // tramples over if legal. The learner chooses the entire blocking subset.
    fn decide_distribute(&mut self, g: &GameState, c: &DistributeContext) -> Vec<(Target, u32)> {
        split_damage(g, c, self.touch)
    }
}

pub(crate) fn split_damage(
    g: &GameState,
    c: &DistributeContext,
    touch: bool,
) -> Vec<(Target, u32)> {
    let mut left = c.total;
    let mut out = vec![];
    for item in &c.targets {
        if let Target::Object(id) = item.target {
            let lethal = if touch {
                1
            } else {
                g.calculated_toughness(id)
                    .unwrap_or_default()
                    .max(0)
                    .cast_unsigned()
                    .saturating_sub(g.damage_on(id) as u32)
            };
            let n = left.min(lethal);
            if n > 0 {
                out.push((item.target, n));
                left -= n;
            }
        }
    }
    if left > 0 {
        if let Some(t) = c
            .targets
            .iter()
            .find(|t| matches!(t.target, Target::Player(_)))
        {
            out.push((t.target, left))
        } else if let Some(last) = out.last_mut() {
            last.1 += left
        } else if let Some(t) = c.targets.first() {
            out.push((t.target, left))
        }
    }
    out
}
fn resolve(g: &mut GameState, mut line: Line) {
    let result = ironsmith::engine::prelude::execute_turn_with(
        g,
        &mut CombatState::default(),
        &mut TriggerQueue::new(),
        &mut line,
    )
    .unwrap();
    assert!(matches!(
        result,
        ExecutionProgress::Complete(()) | ExecutionProgress::GameOver(GameResult::Winner(_))
    ));
    assert!(
        line.expected_minimum.is_none()
            && line.expected_blockers.is_none()
            && line.spell.is_none()
            && line.blocks.is_empty()
            && line.bounce.is_none()
            && line.target.is_none(),
        "unplayed action {:?}, bounce {:?}, target {:?}, blocks {:?}",
        line.spell,
        line.bounce,
        line.target,
        line.blocks
    );
}
fn combat(
    unit: Body,
    defenders: [Body; 2],
    life: i32,
    touch: bool,
    trample: bool,
    mask: u8,
) -> GameState {
    let mut g = setup(0);
    g.players[1].life = life;
    let mut card = creature("Raider", unit);
    if touch {
        card = card.deathtouch()
    }
    if trample {
        card = card.trample()
    }
    let id =
        g.create_object_from_definition(&card.build(), PlayerId::from_index(0), Zone::Battlefield);
    g.remove_summoning_sickness(id);
    let mut line = Line {
        attack: true,
        touch,
        ..Default::default()
    };
    for (i, body) in defenders.into_iter().enumerate() {
        let id = g.create_object_from_definition(
            &creature(["Left", "Right"][i], body).build(),
            PlayerId::from_index(1),
            Zone::Battlefield,
        );
        if mask & (1 << i) != 0 {
            line.blocks.push(id)
        }
    }
    resolve(&mut g, line);
    g
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Spell {
    Life(u32),
    Warp(Body),
    Recast(Body),
    Beam([Body; 2]),
}
#[derive(Clone, Copy, Debug)]
pub(crate) enum Play {
    Wait,
    Normal,
    Alternative,
    Return(usize),
    Other,
}
pub(crate) fn beam_method() -> Method {
    let mut filter = ObjectFilter::creature().controlled_by(PlayerFilter::You);
    filter
        .excluded_rules
        .push(ironsmith_core::ObjectRule::CantBeBeamedUp);
    Method::BeamMeUp {
        total_cost: TotalCost::from_costs(vec![Cost::mana(mana(2)), Cost::return_to_hand(filter)]),
    }
}

fn cast(spell: Spell, lands: u32, life: i32, opp: i32, amount: i32, play: Play) -> GameState {
    if let Spell::Recast(body) = spell {
        // Reconstruct the permission through an actual Warp cast. Neither
        // moving a card directly to exile nor reusing the old ID is valid.
        let mut g = cast(
            Spell::Warp(body),
            4,
            life,
            opp + body.0,
            amount,
            Play::Alternative,
        );
        assert_eq!(g.players[1].life, opp);
        let traveler = *g.exile.first().unwrap();
        let recruit = *g.players[0].hand.first().unwrap();
        g.next_turn();
        resolve(&mut g, Line::default());
        g.next_turn();
        let spell = match play {
            Play::Normal => Some((traveler, false)),
            Play::Other => Some((recruit, false)),
            Play::Wait => None,
            _ => unreachable!(),
        };
        resolve(
            &mut g,
            Line {
                attack: true,
                spell,
                ..Default::default()
            },
        );
        return g;
    }
    let mut g = setup(lands);
    g.players[0].life = life;
    g.players[1].life = opp;
    let a = PlayerId::from_index(0);
    let mut line = Line::default();
    let mut zone = Zone::Hand;
    let card = match spell {
        Spell::Warp(body) => {
            let other = creature("Recruit", (amount, 2)).mana_cost(mana(2)).build();
            let id = g.create_object_from_definition(&other, a, Zone::Hand);
            if matches!(play, Play::Other) {
                line.spell = Some((id, false));
            }
            line.attack = true;
            creature("Traveler", body)
                .haste()
                .mana_cost(mana(4))
                .warp(mana(2))
        }
        _ => {
            let method = match spell {
                Spell::Life(price) => {
                    Method::alternative_cost("Pay life", Some(mana(1)), vec![Cost::life(price)])
                }
                Spell::Beam(bodies) => {
                    zone = Zone::Graveyard;
                    for (i, body) in bodies.into_iter().enumerate() {
                        let id = g.create_object_from_definition(
                            &creature(["Left", "Right"][i], body).build(),
                            a,
                            Zone::Battlefield,
                        );
                        if matches!(play,Play::Return(j) if i==j) {
                            line.bounce = Some(id);
                        }
                    }
                    beam_method()
                }
                _ => unreachable!(),
            };
            if !matches!(play, Play::Wait) {
                line.target = Some(Target::Player(PlayerId::from_index(1)))
            }
            Builder::new(CardId::new(), "Spark")
                .card_types(vec![CardType::Sorcery])
                .mana_cost(mana(4))
                .alternative_cast(method)
                .with_spell_effect(vec![Effect::deal_damage(amount, ChooseSpec::AnyTarget)])
        }
    };
    let id = g.create_object_from_definition(&card.build(), a, zone);
    if !matches!(play, Play::Wait | Play::Other) {
        line.spell = Some((id, !matches!(play, Play::Normal)))
    }
    resolve(&mut g, line);
    g
}

// Evaluate the resulting position from the decision maker's seat. Wins and
// losses dominate all material. There is no hand or future cast valuation.
fn score(g: &GameState, seat: usize) -> i32 {
    if g.players[seat].life <= 0 {
        return -100;
    }
    if g.players[1 - seat].life <= 0 {
        return 100;
    }
    let mut total = 2 * (g.players[seat].life - g.players[1 - seat].life);
    for &id in &g.battlefield {
        let obj = g.object(id).unwrap();
        if obj.is_creature() {
            let value = obj.power().unwrap() + obj.toughness().unwrap();
            total += if g.controller_of(obj).index() == seat {
                value
            } else {
                -value
            };
        }
    }
    total
}

pub(crate) type Row = [f32; FEATURES];
fn emit(
    seed: u64,
    lesson: &str,
    choices: &[(String, Row)],
    net: Option<&Dense>,
    evaluate: impl Fn(usize) -> i32,
) {
    let (names, rows): (Vec<_>, Vec<&Row>) = choices.iter().map(|(n, r)| (n, r)).unzip();
    let pick = net.map(|n| {
        (0..rows.len())
            .max_by(|&i, &j| n.score(rows[i]).total_cmp(&n.score(rows[j])))
            .unwrap()
    });
    let scores: Vec<_> = (0..rows.len()).map(evaluate).collect();
    println!(
        "{}",
        json!({"schema":SCHEMA,"seed":seed,"lesson":lesson,"choices":names,"rows":rows,"scores":scores,"pick":pick})
    );
}

// These are the same observations for training and live deployment.
pub(crate) fn block_row(
    unit: Body,
    defenders: &[Body],
    life: i32,
    touch: bool,
    trample: bool,
    mask: usize,
) -> Row {
    assert!(defenders.len() <= 2);
    let mut x = [0.; FEATURES];
    x[0] = 1.;
    x[1] = life as f32 / 10.;
    x[2] = unit.0 as f32 / 8.;
    x[3] = unit.1 as f32 / 8.;
    x[4] = touch as u8 as f32;
    x[5] = trample as u8 as f32;
    for (i, &(p, t)) in defenders.iter().enumerate() {
        if mask & (1 << i) != 0 {
            x[6] += 0.5;
            x[7] += p as f32 / 10.;
            x[8] += t as f32 / 12.;
            let j = if mask == 3 && i == 1 { 11 } else { 9 };
            x[j] = p as f32 / 5.;
            x[j + 1] = t as f32 / 6.;
        }
    }
    // Public margins. These compare printed stats only, without
    // applying any keyword, damage assignment or survival rules.
    x[14] = (life - unit.0) as f32 / 10.;
    x[15] = x[7] - unit.1 as f32 / 10.;
    x[16] = x[8] - unit.0 as f32 / 12.;
    x
}
pub(crate) fn cast_row(
    spell: Spell,
    lands: u32,
    life: i32,
    opp: i32,
    amount: i32,
    act: Play,
) -> Row {
    let mut x = [0.; FEATURES];
    x[1] = life as f32 / 12.;
    x[2] = opp as f32 / 12.;
    x[3] = lands as f32 / 4.;
    x[13] = amount as f32 / 6.;
    match spell {
        Spell::Life(price) => {
            x[14] = 1.;
            x[15] = price as f32 / 6.;
            x[4] = (life - price as i32) as f32 / 12.;
            x[5] = (opp - amount) as f32 / 12.;
        }
        Spell::Warp((p, t)) | Spell::Recast((p, t)) => {
            x[6] = matches!(spell, Spell::Recast(_)) as u8 as f32;
            x[16] = 1.;
            x[17] = p as f32 / 6.;
            x[18] = t as f32 / 6.;
        }
        Spell::Beam(bodies) => {
            x[19] = 1.;
            x[5] = (opp - amount) as f32 / 12.;
            if let Play::Return(i) = act {
                x[7] = bodies[i].0 as f32 / 6.;
                x[8] = bodies[i].1 as f32 / 6.;
            }
        }
    }
    x[match act {
        Play::Wait => 20,
        Play::Normal => 21,
        Play::Alternative | Play::Return(_) => 22,
        Play::Other => 23,
    }] = 1.;
    x
}

fn suite(seed: u64, net: Option<&Dense>) {
    let mut rng = Rng(seed);
    let mut die = |sides| 1 + (rng.next() % sides) as i32;
    let unit = (die(7) + 1, die(9));
    let defenders = [(die(5), die(6)), (die(5), die(6))];
    let life = die(12);
    for (lesson, touch, trample) in [
        ("multiple", false, false),
        ("deathtouch", true, false),
        ("trample", false, true),
        ("combined", true, true),
    ] {
        let choices: Vec<_> = ["none", "left", "right", "both"]
            .into_iter()
            .enumerate()
            .map(|(mask, name)| {
                let x = block_row(unit, &defenders, life, touch, trample, mask);
                (name.to_string(), x)
            })
            .collect();
        emit(seed, lesson, &choices, net, |i| {
            score(&combat(unit, defenders, life, touch, trample, i as u8), 1)
        });
    }
    for (lesson, spell) in [
        ("alternative", Spell::Life(die(6) as u32)),
        ("warp", Spell::Warp((die(6), die(6)))),
        ("recast", Spell::Recast((die(5), die(5)))),
        ("beam", Spell::Beam([(die(6), die(6)), (die(6), die(6))])),
    ] {
        let amount = die(6);
        let life = die(12);
        let opp = die(12);
        let lands = if matches!(spell, Spell::Recast(_)) || die(4) == 1 {
            4
        } else {
            2
        };
        let mut actions = vec![Play::Wait];
        match spell {
            Spell::Life(price) => {
                if lands >= 4 {
                    actions.push(Play::Normal)
                }
                if life >= price as i32 {
                    actions.push(Play::Alternative)
                }
            }
            Spell::Warp(_) => {
                if lands >= 4 {
                    actions.push(Play::Normal)
                }
                actions.extend([Play::Alternative, Play::Other]);
            }
            Spell::Recast(_) => actions.extend([Play::Normal, Play::Other]),
            Spell::Beam(_) => actions.extend([Play::Return(0), Play::Return(1)]),
        }
        if actions.len() == 1 {
            continue;
        }
        let choices: Vec<_> = actions
            .iter()
            .map(|&act| {
                let x = cast_row(spell, lands, life, opp, amount, act);
                (format!("{act:?}"), x)
            })
            .collect();
        emit(seed, lesson, &choices, net, |i| {
            score(&cast(spell, lands, life, opp, amount, actions[i]), 0)
        });
    }
}

// The legal subset carries flying/reach information. A large ground-only
// blocker is deliberately never a candidate, even when it would save lethal.
fn airborne(unit: Body, defenders: [Body; 2], life: i32, mask: usize) -> GameState {
    let mut g = setup(0);
    let [a, b] = [0, 1].map(PlayerId::from_index);
    g.players[1].life = life;
    let id = g.create_object_from_definition(
        &creature("Flier", unit).flying().build(),
        a,
        Zone::Battlefield,
    );
    g.remove_summoning_sickness(id);
    g.create_object_from_definition(&creature("Ground", (9, 9)).build(), b, Zone::Battlefield);
    let eligible = [
        creature("Archer", defenders[0]).reach(),
        creature("Wing", defenders[1]).flying(),
    ]
    .map(|card| g.create_object_from_definition(&card.build(), b, Zone::Battlefield));
    let blocks = eligible
        .iter()
        .enumerate()
        .filter_map(|(j, &id)| (mask & (1 << j) != 0).then_some(id))
        .collect();
    resolve(
        &mut g,
        Line {
            attack: true,
            blocks,
            expected_blockers: Some(eligible.to_vec()),
            ..Default::default()
        },
    );
    g
}

fn flight_suite(seed: u64, net: Option<&Dense>) {
    let mut rng = Rng(seed ^ 0x414952);
    let mut die = |sides| 1 + (rng.next() % sides) as i32;
    let unit = (die(7) + 1, die(9));
    let defenders = [(die(5), die(6)), (die(5), die(6))];
    let life = die(12);
    let choices: Vec<_> = ["none", "reach", "flying", "both"]
        .into_iter()
        .enumerate()
        .map(|(i, name)| {
            (
                name.to_string(),
                block_row(unit, &defenders, life, false, false, i),
            )
        })
        .collect();
    emit(seed, "flying_reach", &choices, net, |i| {
        score(&airborne(unit, defenders, life, i), 1)
    });
}

pub fn run(args: &[String]) -> Result<(), String> {
    let air = args.first().is_some_and(|a| a == "--air");
    let args = &args[air as usize..];
    const HELP: &str = "usage: ai_duel curriculum [--air] COUNT FIRST_SEED [WEIGHTS.json]";
    if !(2..=3).contains(&args.len()) {
        return Err(HELP.into());
    }
    let count = args[0].parse::<u64>().map_err(|_| HELP)?;
    let first = args[1].parse::<u64>().map_err(|_| HELP)?;
    let end = first
        .checked_add(count)
        .filter(|_| count != 0)
        .ok_or(HELP)?;
    let net = if let Some(file) = args.get(2) {
        let bytes = std::fs::read(file).map_err(|e| e.to_string())?;
        let data: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        Some(Dense::parse(
            data.get("mechanics").unwrap_or(&data),
            SCHEMA,
        )?)
    } else {
        None
    };
    for seed in first..end {
        if air {
            flight_suite(seed, net.as_ref())
        } else {
            suite(seed, net.as_ref())
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clash(attacker: Builder, defenders: Vec<Builder>, menace: bool, block: bool) -> GameState {
        let mut g = setup(0);
        let [a, b] = [0, 1].map(PlayerId::from_index);
        let id = g.create_object_from_definition(&attacker.build(), a, Zone::Battlefield);
        g.remove_summoning_sickness(id);
        let ids: Vec<_> = defenders
            .into_iter()
            .map(|d| g.create_object_from_definition(&d.build(), b, Zone::Battlefield))
            .collect();
        let touch = crate::mechanics::has(&g, id, ironsmith_core::StaticAbilityId::Deathtouch);
        resolve(
            &mut g,
            Line {
                attack: true,
                touch,
                blocks: if block { ids.clone() } else { vec![] },
                expected_minimum: menace.then_some(2),
                expected_blockers: menace.then_some(ids),
                ..Default::default()
            },
        );
        g
    }

    #[test]
    fn defender_stays_home() {
        let mut g = setup(0);
        let a = PlayerId::from_index(0);
        for unit in [
            creature("Wall", (2, 4)).defender(),
            creature("Runner", (2, 4)),
        ] {
            let id = g.create_object_from_definition(&unit.build(), a, Zone::Battlefield);
            g.remove_summoning_sickness(id);
        }
        resolve(
            &mut g,
            Line {
                attack: true,
                ..Default::default()
            },
        );
        assert_eq!(g.players[1].life, 18);
        for id in g.battlefield.iter().copied() {
            assert_eq!(g.is_tapped(id), g.object(id).unwrap().name == "Runner");
        }
    }

    fn evasion_menu(attacker: Builder, allowed: [bool; 3]) {
        let mut g = setup(0);
        let [a, b] = [0, 1].map(PlayerId::from_index);
        let id = g.create_object_from_definition(&attacker.build(), a, Zone::Battlefield);
        g.remove_summoning_sickness(id);
        let mut legal = vec![];
        for (defender, can_block) in [
            creature("Rampart", (1, 4)).defender(),
            creature("Shade", (1, 4)).shadow(),
            creature("Rider", (1, 4)).horsemanship(),
        ]
        .into_iter()
        .zip(allowed)
        {
            let id = g.create_object_from_definition(&defender.build(), b, Zone::Battlefield);
            if can_block {
                legal.push(id);
            }
        }
        resolve(
            &mut g,
            Line {
                attack: true,
                blocks: vec![legal[0]],
                expected_blockers: Some(legal),
                ..Default::default()
            },
        );
        assert_eq!(g.players[1].life, 20);
    }

    #[test]
    fn shadow_blocks_both_directions() {
        evasion_menu(creature("Shade", (2, 2)).shadow(), [false, true, false]);
        evasion_menu(creature("Scout", (2, 2)), [true, false, true]);
    }

    #[test]
    fn horsemanship_blocks_one_direction() {
        evasion_menu(
            creature("Rider", (2, 2)).horsemanship(),
            [false, false, true],
        );
        evasion_menu(creature("Scout", (2, 2)), [true, false, true]);
    }

    #[test]
    fn first_strike_prevents_retaliation() {
        for strike in [false, true] {
            let card = creature("Duelist", (2, 1));
            let g = clash(
                if strike { card.first_strike() } else { card },
                vec![creature("Guard", (3, 2))],
                false,
                true,
            );
            assert_eq!(g.players[0].graveyard.len(), usize::from(!strike));
            assert_eq!(g.players[1].graveyard.len(), 1);
        }
    }

    #[test]
    fn double_strike_respects_blocked_status() {
        for (blocked, trample, loss) in [(false, false, 6), (true, false, 0), (true, true, 4)] {
            let mut card = creature("Twin", (3, 2)).double_strike();
            if trample {
                card = card.trample();
            }
            let g = clash(card, vec![creature("Defender", (4, 2))], false, blocked);
            assert_eq!(g.players[1].life, 20 - loss);
            assert_eq!(g.players[0].graveyard.len(), 0);
            assert_eq!(g.players[1].graveyard.len(), usize::from(blocked));
        }
    }

    #[test]
    fn menace_needs_a_pair() {
        for block in [true, false] {
            let g = clash(
                creature("Prowler", (2, 2)).menace(),
                vec![creature("Left", (1, 1)), creature("Right", (1, 1))],
                true,
                block,
            );
            assert_eq!(g.players[1].life, if block { 20 } else { 18 });
            assert_eq!(g.players[0].graveyard.len(), usize::from(block));
        }
    }

    #[test]
    fn indestructible_survives_lethal_and_deathtouch() {
        for touch in [true, false] {
            for immune in [true, false] {
                let card = if touch {
                    creature("Viper", (1, 3)).deathtouch()
                } else {
                    creature("Brute", (5, 3))
                };
                let defender = creature("Ward", (2, 2));
                let g = clash(
                    card,
                    vec![if immune {
                        defender.indestructible()
                    } else {
                        defender
                    }],
                    false,
                    true,
                );
                assert_eq!(g.players[1].graveyard.len(), usize::from(!immune));
            }
        }
    }

    #[test]
    fn airborne_blockers() {
        for (mask, loss) in [(0, 4), (1, 0), (2, 0), (3, 0)] {
            let g = airborne((4, 4), [(2, 2), (2, 3)], 10, mask);
            assert_eq!(g.players[1].life, 10 - loss);
            assert_eq!(g.players[0].graveyard.len(), usize::from(mask == 3));
        }
    }

    #[test]
    fn haste_vigilance_lifelink() {
        // Identical entering creatures. Haste enables the attack this turn,
        // vigilance preserves the blocker and lifelink gains actual damage.
        for (haste, vigilance, lifelink) in [
            (false, false, false),
            (true, false, false),
            (true, true, false),
            (true, true, true),
        ] {
            let mut g = setup(1);
            let mut card = creature("Runner", (3, 2)).mana_cost(mana(1));
            if haste {
                card = card.haste()
            }
            if vigilance {
                card = card.vigilance()
            }
            if lifelink {
                card = card.lifelink()
            }
            let id =
                g.create_object_from_definition(&card.build(), PlayerId::from_index(0), Zone::Hand);
            resolve(
                &mut g,
                Line {
                    attack: true,
                    spell: Some((id, false)),
                    ..Default::default()
                },
            );
            let body = *g
                .battlefield
                .iter()
                .find(|&&id| g.object(id).unwrap().is_creature())
                .unwrap();
            assert_eq!(g.is_tapped(body), haste && !vigilance);
            assert_eq!(g.players[1].life, if haste { 17 } else { 20 });
            assert_eq!(g.players[0].life, if lifelink { 23 } else { 20 });
        }
    }

    #[test]
    fn paired_keyword_controls() {
        for (touch, trample, damage, dead) in [
            (false, false, 0, 1),
            (false, true, 0, 1),
            (true, false, 0, 2),
            (true, true, 4, 2),
        ] {
            let g = combat((6, 6), [(5, 5); 2], 20, touch, trample, 3);
            assert_eq!(g.players[1].life, 20 - damage);
            assert_eq!(g.players[1].graveyard.len(), dead);
            assert_eq!(g.players[0].graveyard.len(), 1);
        }
        assert_eq!(
            combat((6, 6), [(5, 5); 2], 20, false, true, 1).players[1].life,
            19
        );
    }

    #[test]
    fn alternate_price() {
        for (act, remaining) in [(Play::Normal, 10), (Play::Alternative, 7)] {
            let g = cast(Spell::Life(3), 4, 10, 10, 4, act);
            assert_eq!((g.players[0].life, g.players[1].life), (remaining, 6));
        }
        assert_eq!(
            score(&cast(Spell::Life(3), 2, 3, 1, 4, Play::Alternative), 0),
            -100
        );
    }

    #[test]
    fn warp_exile_then_cast_normally() {
        let spell = Spell::Warp((4, 4));
        let normal = cast(spell, 4, 10, 10, 4, Play::Normal);
        assert!(normal.exile.is_empty());
        assert_eq!(normal.battlefield.len(), 5);
        let mut g = cast(spell, 4, 10, 10, 4, Play::Alternative);
        assert_eq!(g.players[1].life, 6);
        assert_eq!(g.battlefield.len(), 4);
        assert_eq!(g.exile.len(), 1);
        let id = *g.exile.first().unwrap();
        g.next_turn();
        resolve(&mut g, Line::default());
        g.next_turn();
        resolve(
            &mut g,
            Line {
                spell: Some((id, false)),
                ..Default::default()
            },
        );
        assert_eq!(g.battlefield.len(), 5);
        assert!(g.exile.is_empty());
    }

    #[test]
    fn beam_requires_an_eligible_creature_and_mana() {
        use ironsmith::{
            Ability, StaticAbility, decision::compute_legal_actions, game_state::Phase,
        };
        let a = PlayerId::from_index(0);
        for (lands, controlled, restricted, expected) in [
            (2, false, false, false),
            (1, true, false, false),
            (2, true, true, false),
            (2, true, false, true),
        ] {
            let mut g = setup(lands);
            g.turn.phase = Phase::FirstMain;
            g.turn.step = None;
            g.turn.priority_player = Some(a);
            let mut body = creature("Crew", (2, 2));
            if restricted {
                body = body.with_ability(Ability::static_ability(StaticAbility::restriction(
                    ironsmith_core::Restriction::object_rule(
                        ObjectFilter::source(),
                        ironsmith_core::ObjectRule::CantBeBeamedUp,
                    ),
                    "This creature can't be beamed up.".into(),
                )));
            }
            g.create_object_from_definition(
                &body.build(),
                PlayerId::from_index((!controlled) as u8),
                Zone::Battlefield,
            );
            let def = Builder::new(CardId::new(), "Probe")
                .card_types(vec![CardType::Sorcery])
                .mana_cost(mana(4))
                .alternative_cast(beam_method())
                .build();
            let id = g.create_object_from_definition(&def, a, Zone::Graveyard);
            g.refresh_continuous_state().unwrap();
            let offered = compute_legal_actions(&g, a).unwrap().iter().any(|action|matches!(action,
                LegalAction::CastSpell{ spell_id, from_zone:Zone::Graveyard, .. } if *spell_id == id));
            assert_eq!(
                offered, expected,
                "lands={lands} controlled={controlled} restricted={restricted}"
            );
        }
    }

    #[test]
    fn beam_pays_with_selected_creature() {
        for i in 0..2 {
            let g = cast(Spell::Beam([(1, 1), (4, 4)]), 2, 10, 10, 3, Play::Return(i));
            assert_eq!(g.players[1].life, 7);
            assert_eq!(g.battlefield.len(), 3);
            assert_eq!(
                g.object(*g.players[0].hand.first().unwrap())
                    .unwrap()
                    .power(),
                Some([1, 4][i])
            );
            assert_eq!(g.exile.len(), 1);
            assert!(g.players[0].graveyard.is_empty());
        }
    }
}
