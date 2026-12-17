// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::finishers::tests::land;
use ironsmith::effects::ResolvedTarget;

const SOURCES: [(&str, &str); 9] = [
    (
        "Kiora's Follower",
        "Mana cost: {G}{U}\nType: Creature — Merfolk\nPower/Toughness: 2/2\n{T}: Untap another target permanent.",
    ),
    (
        "Voltaic Key",
        "Mana cost: {1}\nType: Artifact\n{1}, {T}: Untap target artifact.",
    ),
    (
        "Arbor Elf",
        "Mana cost: {G}\nType: Creature — Elf Druid\nPower/Toughness: 1/1\n{T}: Untap target Forest.",
    ),
    (
        "Maze of Ith",
        "Type: Land\n{T}: Untap target attacking creature. Prevent all combat damage that would be dealt to and dealt by that creature this turn.",
    ),
    (
        "Spires of Orazca",
        "Type: Land\n{T}: Add {C}.\n{T}: Untap target attacking creature an opponent controls and remove it from combat.",
    ),
    (
        "Relentless Assault",
        "Mana cost: {2}{R}{R}\nType: Sorcery\nUntap all creatures that attacked this turn. After this main phase, there is an additional combat phase followed by an additional main phase.",
    ),
    (
        "Early Harvest",
        "Mana cost: {1}{G}{G}\nType: Instant\nTarget player untaps all basic lands they control.",
    ),
    (
        "Battery",
        "Mana cost: {2}\nType: Artifact\n{T}: Add {C}.\n{2}: Untap this artifact.",
    ),
    (
        "Battery",
        "Mana cost: {2}\nType: Artifact\n{T}: Add {C}.\n{2}: Untap this artifact.",
    ),
];

fn threat(n: i32) -> ironsmith::cards::CardDefinition {
    let b = creature(&format!("Threat{n}"), (n, n)).mana_cost(mana(n as _));
    if n == 3 { b.haste() } else { b }.build()
}

fn window(g: &mut GameState, p: PlayerId, q: PlayerId, w: usize) {
    g.turn.turn_number = 7;
    g.turn.active_player = if matches!(w, 0 | 1 | 4) { p } else { q };
    (g.turn.phase, g.turn.step) = match w {
        0 => (Phase::FirstMain, None),
        1 | 2 => (Phase::Combat, Some(Step::DeclareAttackers)),
        3 => (Phase::Combat, Some(Step::DeclareBlockers)),
        4 => (Phase::NextMain, None),
        _ => (Phase::Ending, Some(Step::End)),
    };
}

fn untap_ability(g: &GameState, id: ObjectId) -> ironsmith::ability::ActivatedAbility {
    g.current_abilities(id)
        .unwrap()
        .into_iter()
        .find_map(|a| match a.kind {
            AbilityKind::Activated(act) if act.mana_output.is_none() => Some(act),
            _ => None,
        })
        .unwrap()
}

#[test]
fn java_untap_targets_logics_and_preferences() {
    let sources = SOURCES.map(|(name, text)| compile(name, text));
    let forest = land("Forest", ironsmith::Subtype::Forest);
    let rock = compile("Rock", "Mana cost: {2}\nType: Artifact\n{T}: Add {C}.");
    let raider = creature("Raider", (3, 3)).mana_cost(mana(3)).build();
    let colossus = compile(
        "Colossus",
        "Mana cost: {4}\nType: Creature\nPower/Toughness: 4/4\nThis creature doesn't untap during your untap step.",
    );
    let golem = compile(
        "Golem",
        "Mana cost: {2}\nType: Artifact Creature — Golem\nPower/Toughness: 2/2",
    );
    let gustcloak = compile(
        "Gustcloak Sentinel",
        "Mana cost: {2}{W}{W}\nType: Creature — Human Soldier\nPower/Toughness: 3/3\nWhenever this creature becomes blocked, you may untap it and remove it from combat.",
    );
    let endoskeleton = compile(
        "Endoskeleton",
        "Mana cost: {2}\nType: Artifact\nYou may choose not to untap this artifact during your untap step.\n{2}, {T}: Target creature gets +0/+3 for as long as this artifact remains tapped.",
    );
    let locks = [
        compile(
            "Amber Prison",
            "Mana cost: {4}\nType: Artifact\nYou may choose not to untap this artifact during your untap step.\n{4}, {T}: Tap target artifact, creature, or land. That permanent doesn't untap during its controller's untap step for as long as this artifact remains tapped.",
        ),
        compile(
            "Blackstaff",
            "Mana cost: {3}\nType: Artifact\nYou may choose not to untap this artifact during your untap step.\n{1}{U}, {T}: Another target nontoken artifact you control becomes a 4/4 artifact creature for as long as this artifact remains tapped.",
        ),
    ];
    let threats: Vec<_> = (0..=5).map(|n| threat(n.max(1))).collect();
    let mut diff = vec![];
    let mut count = 0;
    for line in include_str!("untap.txt").lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        let (mut g, p, q, _) = setup();
        match f[0] {
            "A" => {
                let k: usize = f[1].parse().unwrap();
                let (theirs, mine, hand) = (f[2], f[3], f[4]);
                let w: usize = f[5].parse().unwrap();
                let seed: u64 = f[7].parse().unwrap();
                window(&mut g, p, q, w);
                let mut all = vec![];
                let mut opp = vec![];
                for key in theirs.bytes().filter(|&b| b != b'-') {
                    let n = if key == b'B' {
                        5
                    } else {
                        (key - b'0') as usize
                    };
                    let id = g.create_object_from_definition(&threats[n], q, Zone::Battlefield);
                    g.remove_summoning_sickness(id);
                    opp.push((key, id));
                    all.push(id);
                }
                let mut raiders = vec![];
                for key in mine.bytes().filter(|&b| b != b'-') {
                    let def = match key {
                        b'L' | b'l' => &forest,
                        b'R' | b'r' => &rock,
                        b'a' => &raider,
                        b'c' => &threats[2],
                        b'D' => &colossus,
                        b'F' => &sources[0],
                        b'K' => &golem,
                        _ => panic!("unknown piece {key}"),
                    };
                    let id = g.create_object_from_definition(def, p, Zone::Battlefield);
                    g.remove_summoning_sickness(id);
                    if key.is_ascii_lowercase() || b"DFK".contains(&key) {
                        g.tap(id);
                    }
                    if key == b'a' {
                        raiders.push(id);
                    }
                    all.push(id);
                }
                let field = k < 5 || k > 6;
                let id = g.create_object_from_definition(
                    &sources[k],
                    p,
                    if field { Zone::Battlefield } else { Zone::Hand },
                );
                if field {
                    g.remove_summoning_sickness(id);
                    all.push(id);
                }
                if k == 8 {
                    g.tap(id);
                }
                let blocker = (w == 3 && theirs.contains('B')).then(|| {
                    let b = g.create_object_from_definition(&threats[1], p, Zone::Battlefield);
                    g.remove_summoning_sickness(b);
                    all.push(b);
                    b
                });
                if hand != "-" {
                    let n = (hand.as_bytes()[0] - b'0') as usize;
                    g.create_object_from_definition(&threats[n], p, Zone::Hand);
                }
                if matches!(w, 1 | 4) {
                    for &r in &raiders {
                        g.turn_store
                            .turn_history
                            .creatures_attacked_this_turn
                            .insert(r);
                    }
                }
                if w == 1 {
                    let mut c = ironsmith::CombatState::default();
                    for &r in &raiders {
                        c.attackers.push(ironsmith::AttackerInfo {
                            creature: r,
                            target: AttackTarget::Player(q),
                        });
                    }
                    g.combat = Some(c);
                }
                if matches!(w, 2 | 3) {
                    let mut c = ironsmith::CombatState::default();
                    for &(key, x) in &opp {
                        g.tap(x);
                        c.attackers.push(ironsmith::AttackerInfo {
                            creature: x,
                            target: AttackTarget::Player(p),
                        });
                        if let Some(b) = blocker
                            && key == b'B'
                        {
                            c.blockers.insert(x, vec![b]);
                            c.blocked_attackers.insert(x);
                        }
                    }
                    if w == 3 {
                        c.block_declaration_complete = true;
                    }
                    g.combat = Some(c);
                }
                let mut memory = Memory::new(seed);
                memory.profile = java_profile(f[6]);
                let (score, plan) = if field {
                    let act = untap_ability(&g, id);
                    spell::program_score(&g, p, id, &act.effects, false, Some(&act), &mut memory)
                } else {
                    spell::cast(
                        &g,
                        p,
                        id,
                        g.object(id).unwrap(),
                        &ironsmith::CastingMethod::Normal,
                        &mut memory,
                    )
                };
                let chosen = plan
                    .announcement
                    .targets
                    .clone()
                    .filter(|_| score > 0)
                    .unwrap_or_default();
                let targets = if chosen.is_empty() {
                    "-".to_string()
                } else {
                    chosen
                        .iter()
                        .map(|t| match *t {
                            Target::Player(who) if who == p => "P".to_string(),
                            Target::Player(_) => "Q".to_string(),
                            Target::Object(x) => all
                                .iter()
                                .position(|&a| a == x)
                                .map_or("?".into(), |i| i.to_string()),
                        })
                        .collect::<Vec<_>>()
                        .join(",")
                };
                // Java taps a land for mana before untapping it.
                let pooled = k == 2
                    && score > 0
                    && matches!(chosen.as_slice(), [Target::Object(x)] if !g.is_tapped(*x));
                let got = format!("{} {} {}", u8::from(score > 0), targets, u8::from(pooled));
                if got != f[8..].join(" ") {
                    diff.push(format!("{line} got {got}"));
                }
            }
            "G" => {
                let w: usize = f[2].parse().unwrap();
                window(&mut g, p, q, w);
                let id = g.create_object_from_definition(&gustcloak, p, Zone::Battlefield);
                g.remove_summoning_sickness(id);
                if f[1] == "1" {
                    g.tap(id);
                }
                let mut memory = Memory::new(f[4].parse().unwrap());
                memory.profile = java_profile(f[3]);
                let ctx = BooleanContext::new(p, Some(id), "untap it and remove it from combat");
                let got = u8::from(boolean(&g, &ctx, &mut memory)).to_string();
                if got != f[5] {
                    diff.push(format!("{line} got {got}"));
                }
            }
            "E" => {
                let rem: usize = f[1].parse().unwrap();
                g.turn.turn_number = 7;
                g.turn.active_player = p;
                (g.turn.phase, g.turn.step) = (Phase::Beginning, Some(Step::Untap));
                let endo = g.create_object_from_definition(&endoskeleton, p, Zone::Battlefield);
                for key in f[2].bytes().filter(|&b| b != b'-') {
                    let x = g.create_object_from_definition(
                        &threats[(key - b'0') as usize],
                        p,
                        Zone::Battlefield,
                    );
                    g.remove_summoning_sickness(x);
                }
                g.tap(endo);
                if rem > 0 {
                    let owner = if rem == 4 { q } else { p };
                    let n = if rem == 2 { 4 } else { 2 };
                    let target =
                        g.create_object_from_definition(&threats[n], owner, Zone::Battlefield);
                    g.remove_summoning_sickness(target);
                    let act = untap_ability(&g, endo);
                    for segment in &act.effects.segments {
                        for e in &segment.default_effects {
                            let mut ctx = ironsmith::effects::EffectContext::new_default(endo, p)
                                .with_targets(vec![ResolvedTarget::Object(target)]);
                            ironsmith::effects::execute_effect(&mut g, e, &mut ctx).unwrap();
                        }
                    }
                    if rem == 3 {
                        g.move_object(
                            target,
                            Zone::Graveyard,
                            ironsmith::events::EventCause::effect(),
                        )
                        .unwrap();
                    }
                }
                let mut memory = Memory::new(f[4].parse().unwrap());
                memory.profile = java_profile(f[3]);
                let ctx =
                    BooleanContext::new(p, Some(endo), "untap Endoskeleton during your untap step");
                let got = u8::from(boolean(&g, &ctx, &mut memory)).to_string();
                if got != f[5] {
                    diff.push(format!("{line} got {got}"));
                }
            }
            "L" => {
                let k: usize = f[1].parse().unwrap();
                let rem: usize = f[2].parse().unwrap();
                g.turn.turn_number = 7;
                g.turn.active_player = p;
                (g.turn.phase, g.turn.step) = (Phase::Beginning, Some(Step::Untap));
                let src = g.create_object_from_definition(&locks[k], p, Zone::Battlefield);
                for key in f[3].bytes().filter(|&b| b != b'-') {
                    let x = g.create_object_from_definition(
                        &threats[(key - b'0') as usize],
                        p,
                        Zone::Battlefield,
                    );
                    g.remove_summoning_sickness(x);
                }
                g.tap(src);
                let target = if k == 1 {
                    g.create_object_from_definition(&rock, p, Zone::Battlefield)
                } else {
                    let owner = if rem == 4 { q } else { p };
                    let n = if rem == 2 { 4 } else { 2 };
                    g.create_object_from_definition(&threats[n], owner, Zone::Battlefield)
                };
                g.remove_summoning_sickness(target);
                let act = untap_ability(&g, src);
                let mut ctx = ironsmith::effects::EffectContext::new_default(src, p)
                    .with_targets(vec![ResolvedTarget::Object(target)]);
                for segment in &act.effects.segments {
                    for e in &segment.default_effects {
                        ironsmith::effects::execute_effect(&mut g, e, &mut ctx).unwrap();
                    }
                }
                let lasting = |e: &ironsmith::Until| *e == ironsmith::Until::SourceUntaps;
                assert!(
                    g.effect_store
                        .restriction_effects
                        .iter()
                        .any(|e| e.source == src && lasting(&e.duration))
                        || g.effect_store
                            .continuous_effects
                            .effects()
                            .iter()
                            .any(|e| e.source == src && lasting(&e.duration)),
                    "{line}: the lasting effect was not created"
                );
                if rem == 3 {
                    g.move_object(
                        target,
                        Zone::Graveyard,
                        ironsmith::events::EventCause::effect(),
                    )
                    .unwrap();
                }
                let mut memory = Memory::new(f[5].parse().unwrap());
                memory.profile = java_profile(f[4]);
                let ctx = BooleanContext::new(p, Some(src), "untap it during your untap step");
                let got = u8::from(boolean(&g, &ctx, &mut memory)).to_string();
                if got != f[6] {
                    diff.push(format!("{line} got {got}"));
                }
            }
            _ => panic!("unknown row {line}"),
        }
        count += 1;
    }
    assert_eq!(count, 72320);
    assert!(
        diff.is_empty(),
        "{} differences {:?}",
        diff.len(),
        &diff[..diff.len().min(300)]
    );
}
