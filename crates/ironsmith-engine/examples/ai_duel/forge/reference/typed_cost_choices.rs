// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::{
    GameProgress,
    decisions::context::DecisionContext as Ctx,
    game_loop::{PriorityResponse, apply_priority_response_with_dm},
    object::CounterType as C,
};

// Records the answers to object prompts while the Forge controller decides.
struct Record<'a>(&'a mut ForgeController, Vec<(String, Vec<ObjectId>)>);

impl DecisionMaker for Record<'_> {
    fn decide_objects(&mut self, g: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        let r = self.0.decide_objects(g, c);
        self.1.push((c.description.clone(), r.clone()));
        r
    }
    fn decide_counters(&mut self, g: &GameState, c: &CountersContext) -> Vec<(C, u32)> {
        self.0.decide_counters(g, c)
    }
    fn decide_distribute(&mut self, g: &GameState, c: &DistributeContext) -> Vec<(Target, u32)> {
        self.0.decide_distribute(g, c)
    }
    fn decide_options(&mut self, g: &GameState, c: &SelectOptionsContext) -> Vec<usize> {
        self.0.decide_options(g, c)
    }
    fn decide_number(&mut self, g: &GameState, c: &NumberContext) -> u32 {
        self.0.decide_number(g, c)
    }
    fn decide_boolean(&mut self, g: &GameState, c: &BooleanContext) -> bool {
        self.0.decide_boolean(g, c)
    }
    fn decide_targets(&mut self, g: &GameState, c: &TargetsContext) -> Vec<Target> {
        self.0.decide_targets(g, c)
    }
    fn decide_mana_payment(
        &mut self,
        g: &GameState,
        c: &ironsmith::decisions::context::ManaPaymentContext,
    ) -> ironsmith::mana_payment::ManaPaymentResponse {
        self.0.decide_mana_payment(g, c)
    }
}

// Activate the host's first activated ability through the engine. Returns
// None when the activation is illegal or fails.
fn activate(
    g: &mut GameState,
    p: PlayerId,
    host: ObjectId,
    log: &mut Vec<(String, Vec<ObjectId>)>,
) -> Option<()> {
    let index = g
        .object(host)?
        .abilities
        .iter()
        .position(|a| matches!(a.kind, AbilityKind::Activated(_)))?;
    let mut ai = ForgeController::new(7);
    ai.set_seat(p, Profile::Default, &[]);
    let mut state = ironsmith::PriorityLoopState::new(2);
    let mut queue = crate::TriggerQueue::new();
    let mut response = PriorityResponse::PriorityAction(LegalAction::ActivateAbility {
        source: host,
        ability_index: index,
    });
    for _ in 0..8 {
        let mut dm = Record(&mut ai, vec![]);
        let r = apply_priority_response_with_dm(g, &mut queue, &mut state, &response, &mut dm);
        log.append(&mut dm.1);
        match r.ok()? {
            GameProgress::NeedsDecisionCtx(Ctx::ManaPayment(c)) => {
                response = PriorityResponse::ManaPaymentPlan(ai.decide_mana_payment(g, &c));
            }
            GameProgress::NeedsDecisionCtx(Ctx::SelectOptions(c))
                if c.description.starts_with("Choose the next cost") =>
            {
                response = PriorityResponse::NextCostChoice(c.options.len() - 1);
            }
            GameProgress::NeedsDecisionCtx(Ctx::SelectObjects(c)) => {
                let r = ai.decide_objects(g, &c);
                log.push((c.description.clone(), r.clone()));
                response = PriorityResponse::CardCostChoice(*r.first()?);
            }
            _ => return Some(()),
        }
    }
    None
}

fn units(code: &str) -> Vec<(i32, i32, u8)> {
    code.as_bytes()
        .chunks_exact(3)
        .map(|c| (i32::from(c[0] - b'0'), i32::from(c[1] - b'0'), c[2]))
        .collect()
}

fn unit(g: &mut GameState, p: PlayerId, (pw, t, _): (i32, i32, u8), zone: Zone) -> ObjectId {
    let def = creature("Probe", (pw, t)).mana_cost(mana(3)).build();
    g.create_object_from_definition(&def, p, zone)
}

fn render(ids: &[ObjectId], all: &[ObjectId]) -> String {
    let mut v: Vec<_> = ids
        .iter()
        .map(|id| all.iter().position(|x| x == id).unwrap())
        .collect();
    v.sort_unstable();
    if v.is_empty() {
        "-".into()
    } else {
        v.iter()
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(",")
    }
}

fn sorted(s: &str) -> String {
    if s == "-" {
        return s.into();
    }
    let mut v: Vec<usize> = s.split(',').map(|x| x.parse().unwrap()).collect();
    v.sort_unstable();
    v.iter()
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

fn host_text(tag: &str, n: usize) -> String {
    let (one, two) = match tag {
        "tap" => (
            "Tap an untapped creature you control",
            "Tap two untapped creatures you control",
        ),
        "untap" => (
            "Untap a tapped creature you control",
            "Untap two tapped creatures you control",
        ),
        "return" => (
            "Return a creature you control to its owner's hand",
            "Return two creatures you control to their owner's hand",
        ),
        "exile" => ("Exile a creature card from your graveyard", ""),
        "tuck" => ("Put a card from your hand on top of your library", ""),
        "reveal" => ("Reveal a creature card from your hand", ""),
        _ => unreachable!(),
    };
    format!(
        "Mana cost: {{1}}\nType: Artifact\n{}: You gain 1 life.",
        if n == 2 && !two.is_empty() { two } else { one }
    )
}

#[test]
fn java_typed_cost_choices() {
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let vehicle = compile(
        "Vehicle",
        "Mana cost: {3}\nType: Artifact — Vehicle\nPower/Toughness: 4/4\nCrew 3",
    );
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("typed_cost_choices.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let tag = f[0];
        if matches!(tag, "counter" | "splice") {
            continue;
        }
        let (n, code, expected) = if tag == "crew" {
            (1, f[1], f[2])
        } else {
            (f[1].parse::<usize>().unwrap(), f[2], f[3])
        };
        let (mut g, p, _, _) = setup();
        g.turn.turn_number = 5;
        let zone = match tag {
            "exile" => Zone::Graveyard,
            "tuck" | "reveal" => Zone::Hand,
            _ => Zone::Battlefield,
        };
        if zone != Zone::Battlefield {
            for _ in 0..n {
                g.create_object_from_definition(&forest, p, Zone::Battlefield);
            }
        }
        let specs = units(code);
        let ids: Vec<_> = specs
            .iter()
            .map(|&s| {
                let id = unit(&mut g, p, s, zone);
                if zone == Zone::Battlefield {
                    if s.2 == b's' {
                        g.set_summoning_sick(id);
                    } else {
                        g.remove_summoning_sickness(id);
                    }
                    if s.2 == b't' {
                        g.tap(id);
                    }
                }
                id
            })
            .collect();
        let host = if tag == "crew" {
            g.create_object_from_definition(&vehicle, p, Zone::Battlefield)
        } else {
            let def = compile("Host", &host_text(tag, n));
            g.create_object_from_definition(&def, p, Zone::Battlefield)
        };
        g.remove_summoning_sickness(host);
        let before = g.clone();
        let mut log = vec![];
        let done = activate(&mut g, p, host, &mut log);
        let changed: Vec<ObjectId> = ids
            .iter()
            .copied()
            .filter(|&id| match tag {
                "crew" | "tap" => !before.is_tapped(id) && g.is_tapped(id),
                "untap" => before.is_tapped(id) && !g.is_tapped(id),
                "return" => !g.battlefield.contains(&id),
                "exile" => !g.players[p.index()].graveyard.contains(&id),
                "tuck" => !g.players[p.index()].hand.contains(&id),
                _ => false,
            })
            .collect();
        let got = if tag == "reveal" {
            let answer = log
                .iter()
                .rev()
                .find(|(d, _)| d.starts_with("Choose a card to reveal"))
                .map(|(_, r)| r.clone());
            match (done, answer) {
                (None, _) => "-".into(),
                (Some(()), Some(r)) => render(&r, &ids),
                // A single valid card is revealed without a prompt.
                (Some(()), None) => render(&ids, &ids),
            }
        } else if done.is_none() || changed.is_empty() {
            "-".into()
        } else {
            render(&changed, &ids)
        };
        if got != sorted(expected) {
            errors.push(format!("{line} got {got} {log:?}"));
        }
        cases += 1;
    }
    assert_eq!(cases, 760);
    assert!(
        errors.is_empty(),
        "{} differences {:#?}",
        errors.len(),
        &errors[..errors.len().min(12)]
    );
}

fn counter_host(name: &str) -> &'static str {
    match name {
        "tayam" => {
            "Mana cost: {1}{W}{B}{G}\nType: Legendary Creature — Nightmare Beast\nPower/Toughness: 3/3\nEach other creature you control enters with an additional vigilance counter on it.\n{3}, Remove three counters from among creatures you control: Mill three cards, then return a permanent card with mana value 3 or less from your graveyard to the battlefield."
        }
        "conduit" => {
            "Mana cost: {2}\nType: Artifact\n{T}, Remove a counter from a permanent you control: Choose one —\n• Put a charge counter on target artifact.\n• Put a +1/+1 counter on target creature."
        }
        "hexavus" => {
            "Mana cost: {6}\nType: Artifact Creature — Construct\nPower/Toughness: 2/2\n{1}, Remove a counter from another creature you control: Put a +1/+1 counter on this creature."
        }
        "plain" => {
            "Mana cost: {2}\nType: Artifact\n{2}, Remove two counters from among creatures you control: You gain 2 life."
        }
        "typed" => {
            "Mana cost: {2}\nType: Artifact\n{2}, Remove two +1/+1 counters from among creatures you control: You gain 2 life."
        }
        "single" => {
            "Mana cost: {2}\nType: Artifact\n{1}, Remove a +1/+1 counter from a creature you control: You gain 1 life."
        }
        _ => unreachable!(),
    }
}

fn counter_name(k: C) -> &'static str {
    match k {
        C::PlusOnePlusOne => "P1P1",
        C::MinusOneMinusOne => "M1M1",
        C::Vigilance => "Vigilance",
        C::Flying => "Flying",
        C::Training => "TRAINING",
        C::Awakening => "AWAKENING",
        _ => "Other",
    }
}

// Build the counter board. Each unit: power, toughness, keyword (n, p
// persist, u undying), +1/+1 count, second kind (m, v, f, t training,
// a awakening, x) and count.
fn counter_board(g: &mut GameState, p: PlayerId, code: &str) -> Vec<ObjectId> {
    code.as_bytes()
        .chunks_exact(6)
        .map(|u| {
            let b = creature("Probe", (i32::from(u[0] - b'0'), i32::from(u[1] - b'0')))
                .mana_cost(mana(3));
            let b = match u[2] {
                b'p' => b.persist(),
                b'u' => b.undying(),
                _ => b,
            };
            let id = g.create_object_from_definition(&b.build(), p, Zone::Battlefield);
            g.remove_summoning_sickness(id);
            let plus = u32::from(u[3] - b'0');
            if plus > 0 {
                g.add_counters(id, C::PlusOnePlusOne, plus);
            }
            let count = u32::from(u[5] - b'0');
            let kind = match u[4] {
                b'm' => Some(C::MinusOneMinusOne),
                b'v' => Some(C::Vigilance),
                b'f' => Some(C::Flying),
                b't' => Some(C::Training),
                b'a' => Some(C::Awakening),
                _ => None,
            };
            if let Some(k) = kind {
                g.add_counters(id, k, count);
            }
            id
        })
        .collect()
}

fn plan_text(plan: Option<Vec<(ObjectId, C, u32)>>, board: &[ObjectId]) -> String {
    let Some(plan) = plan else { return "-".into() };
    let mut rows: Vec<_> = plan
        .iter()
        .map(|(id, k, n)| {
            format!(
                "{}:{}:{n}",
                board.iter().position(|x| x == id).unwrap(),
                counter_name(*k)
            )
        })
        .collect();
    rows.sort();
    rows.join(",")
}

#[test]
fn java_remove_counter_tables() {
    let mut errors = vec![];
    let mut cases = 0;
    let mut paid = 0;
    for line in include_str!("typed_cost_choices.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        if f[0] != "counter" {
            continue;
        }
        let (mut g, p, _, _) = setup();
        g.turn.turn_number = 5;
        let board = counter_board(&mut g, p, f[2]);
        let def = compile("Host", counter_host(f[1]));
        let host = g.create_object_from_definition(&def, p, Zone::Battlefield);
        g.remove_summoning_sickness(host);
        let got = plan_text(cost_choice::removal_plan(&g, p, host), &board);
        if got != f[3] {
            errors.push(format!("{line} got {got}"));
        }
        // Pay exact plans through the engine's distribution and counter
        // prompts. Tayam's {3} is paid with Forests.
        let exact = f[3] != "-"
            && f[3]
                .split(',')
                .map(|r| r.rsplit(':').next().unwrap().parse::<u32>().unwrap())
                .sum::<u32>()
                == match f[1] {
                    "tayam" => 3,
                    "plain" | "typed" => 2,
                    _ => 1,
                };
        // Forge's removeCounter can assign more counters of a kind than a
        // permanent has, and both kinds of P/T counters annihilate after
        // payment. Those rows are compared as tables only.
        let feasible = f[3] != "-"
            && f[3].split(',').all(|r| {
                let v: Vec<_> = r.split(':').collect();
                let id = board[v[0].parse::<usize>().unwrap()];
                let k = match v[1] {
                    "P1P1" => C::PlusOnePlusOne,
                    "M1M1" => C::MinusOneMinusOne,
                    "Vigilance" => C::Vigilance,
                    "TRAINING" => C::Training,
                    "AWAKENING" => C::Awakening,
                    _ => C::Flying,
                };
                g.counter_count(id, k) >= v[2].parse::<u32>().unwrap()
            })
            && board.iter().all(|&id| {
                (g.counter_count(id, C::PlusOnePlusOne) == 0
                    || g.counter_count(id, C::MinusOneMinusOne) == 0)
                    && g.calculated_toughness(id).unwrap_or(0) > 0
            });
        if exact && feasible && f[1] != "conduit" {
            let forest = land("Forest", ironsmith::Subtype::Forest);
            for _ in 0..3 {
                g.create_object_from_definition(&forest, p, Zone::Battlefield);
            }
            let before = g.clone();
            let mut log = vec![];
            let done = activate(&mut g, p, host, &mut log);
            let mut removed = vec![];
            for (i, &id) in board.iter().enumerate() {
                for k in [
                    C::PlusOnePlusOne,
                    C::MinusOneMinusOne,
                    C::Vigilance,
                    C::Flying,
                    C::Training,
                    C::Awakening,
                ] {
                    let n = before.counter_count(id, k)
                        - g.counter_count(id, k).min(before.counter_count(id, k));
                    if n > 0 {
                        removed.push(format!("{i}:{}:{n}", counter_name(k)));
                    }
                }
            }
            removed.sort();
            let removed = removed.join(",");
            if done.is_none() || removed != f[3] {
                errors.push(format!("{line} paid {removed} {done:?}"));
            }
            paid += 1;
        }
        cases += 1;
    }
    assert_eq!(cases, 720);
    assert!(paid > 100, "{paid}");
    assert!(
        errors.is_empty(),
        "{} differences {:#?}",
        errors.len(),
        &errors[..errors.len().min(12)]
    );
}

#[test]
fn java_splice_choices() {
    let mountain = land("Mountain", ironsmith::Subtype::Mountain);
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let casts = [
        compile(
            "Ray",
            "Mana cost: {1}{R}\nType: Instant — Arcane\nRay deals 2 damage to any target.",
        ),
        compile(
            "Lore",
            "Mana cost: {2}{R}\nType: Sorcery — Arcane\nDraw a card.",
        ),
    ];
    let options = [
        compile(
            "Desperate Ritual",
            "Mana cost: {1}{R}\nType: Instant — Arcane\nAdd {R}{R}{R}.\nSplice onto Arcane {1}{R}",
        ),
        compile(
            "Glacial Ray",
            "Mana cost: {1}{R}\nType: Instant — Arcane\nGlacial Ray deals 2 damage to any target.\nSplice onto Arcane {1}{R}",
        ),
        compile(
            "Heavy Ray",
            "Mana cost: {3}{R}\nType: Instant — Arcane\nHeavy Ray deals 4 damage to any target.\nSplice onto Arcane {2}{R}",
        ),
    ];
    let mut errors = vec![];
    let mut cases = 0;
    for line in include_str!("typed_cost_choices.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        if f[0] != "splice" {
            continue;
        }
        let n = |i: usize| f[i].parse::<usize>().unwrap();
        let profile = java_profile(f[1]);
        let (mut g, p, q, _) = setup_profile(profile);
        g.turn.turn_number = 5;
        for _ in 0..n(3) {
            g.create_object_from_definition(&mountain, p, Zone::Battlefield);
        }
        for _ in 0..20 {
            g.create_object_from_definition(&forest, p, Zone::Library);
        }
        let foe = creature("Probe", (2, 2)).mana_cost(mana(3)).build();
        g.create_object_from_definition(&foe, q, Zone::Battlefield);
        let spell = g.create_object_from_definition(&casts[n(4)], p, Zone::Hand);
        let mut offered = vec![];
        for (k, def) in options.iter().enumerate() {
            if n(5) >> k & 1 != 0 {
                offered.push((k, g.create_object_from_definition(def, p, Zone::Hand)));
            }
        }
        let c = SelectObjectsContext::new(
            p,
            Some(spell),
            format!(
                "Reveal cards to splice onto {}, in resolution order",
                g.object(spell).unwrap().name
            ),
            offered
                .iter()
                .map(|&(_, id)| SelectableObject::new(id, g.object(id).unwrap().name.as_str()))
                .collect(),
            0,
            Some(offered.len()),
        );
        let mut m = Memory::new(n(2) as u64);
        m.profile = profile;
        let chosen = objects(&g, &c, &mut m).unwrap_or_default();
        let got: String = chosen
            .iter()
            .map(|id| offered.iter().find(|(_, x)| x == id).unwrap().0.to_string())
            .collect();
        let got = if got.is_empty() { "-".into() } else { got };
        if got != f[6] {
            errors.push(format!("{line} got {got}"));
        }
        cases += 1;
    }
    assert_eq!(cases, 896);
    assert!(
        errors.is_empty(),
        "{} differences {:?}",
        errors.len(),
        &errors[..errors.len().min(12)]
    );
}
