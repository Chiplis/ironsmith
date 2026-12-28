//! Multiplayer costs and attack requirements, using the subject's actual
//! mana cost and printed keyword whenever it has one.
use super::myriad::{act, attacks, fund};
use super::*;
use ironsmith::{
    Ability, AbilityKind, AttackTarget, AttackerDeclaration, CombatState, DecisionMaker,
    LegalAction, ObjectFilter, StackEntry, StaticAbility, Step, Target, TriggerQueue, Until, Value,
    compute_legal_actions,
    decision::SelectFirstDecisionMaker as First,
    decisions::context::{BooleanContext, NumberContext, SelectOptionsContext, TargetsContext},
    game_loop::resolve_stack_entry_with,
    static_abilities::CostIncrease,
};
const C: PlayerId = PlayerId(2);
fn table() -> GameState {
    let mut g = GameState::new(vec!["Alice".into(), "Bob".into(), "Carol".into()], 20);
    g.turn.active_player = A;
    g.turn.priority_player = Some(A);
    g.turn.turn_number = 2;
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g
}
fn vanilla(g: &mut GameState, p: PlayerId, z: Zone) -> ObjectId {
    let d = CardDefinitionBuilder::new(CardId::new(), "Witness")
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    g.create_object_from_definition(&d, p, z)
}
fn static_card(g: &mut GameState, p: PlayerId, a: StaticAbility) {
    let d = CardDefinitionBuilder::new(CardId::new(), "Additional cost")
        .card_types(vec![CardType::Enchantment])
        .with_ability(Ability::static_ability(a))
        .build();
    g.create_object_from_definition(&d, p, Zone::Battlefield);
    g.refresh_continuous_state().unwrap();
}
#[derive(Default)]
struct Payment {
    amount: usize,
    target_count: usize,
    announced: bool,
    asked: bool,
    contributed: bool,
}
impl DecisionMaker for Payment {
    fn decide_number(&mut self, _: &GameState, _: &NumberContext) -> u32 {
        2
    }
    fn decide_targets(&mut self, _: &GameState, x: &TargetsContext) -> Vec<Target> {
        assert!(!self.asked);
        let mut chosen = vec![];
        for r in &x.requirements {
            for t in &r.legal_targets {
                if !chosen.contains(t) {
                    chosen.push(*t);
                }
                if chosen.len() >= self.target_count {
                    break;
                }
            }
        }
        self.announced = true;
        chosen
    }
    fn decide_options(&mut self, g: &GameState, x: &SelectOptionsContext) -> Vec<usize> {
        if x.description.starts_with("Choose another player to assist") {
            assert_eq!(x.player, A);
            assert!(
                self.target_count == 0 || self.announced,
                "assistant asked before targets"
            );
            self.asked = true;
            return vec![1];
        }
        if x.description.starts_with("Choose how much generic mana") {
            assert_eq!(x.player, B);
            assert!(self.asked);
            self.contributed = true;
            assert_eq!(
                x.options.iter().filter(|o| o.legal).map(|o| o.index).max(),
                Some(self.amount)
            );
            return vec![self.amount];
        }
        if x.description.starts_with("Confirm mana payment") {
            return vec![1];
        }
        First.decide_options(g, x)
    }
}
fn assist(c: &Case, key: &str, cost: &str) {
    let mut g = table();
    let id = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let amount = if cost.starts_with('x') {
        2
    } else {
        cost[..1].parse::<usize>().unwrap()
    } + usize::from(key == "tax");
    if key == "tax" {
        static_card(
            &mut g,
            C,
            StaticAbility::new(CostIncrease::new(ObjectFilter::default(), Value::Fixed(1))),
        );
    }
    let target_count = match c.name.as_str() {
        "Bring Down" => {
            creature(&mut g, "Large", 5, 5);
            1
        }
        "Gang Up" | "The Crowd Goes Wild" => {
            vanilla(&mut g, B, Zone::Battlefield);
            1
        }
        "Huddle Up" => 2,
        "Out of Bounds" => {
            let s = vanilla(&mut g, B, Zone::Stack);
            g.push_to_stack(StackEntry::new(s, B));
            1
        }
        _ => 0,
    };
    let offer = |g: &GameState| {
        compute_legal_actions(g, A)
            .unwrap()
            .into_iter()
            .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..}if *spell_id==id))
    };
    // Only the other player has colored mana. It cannot cover a colored pip.
    let color = &cost[1..];
    let pool = &mut g.player_mut(B).unwrap().mana_pool;
    let units = amount as u64 + 2;
    match color.chars().next().unwrap() {
        'b' => pool.black = units,
        'u' => pool.blue = units,
        'w' => pool.white = units,
        'r' => pool.red = units,
        'g' => pool.green = units,
        _ => unreachable!(),
    }
    if key == "colors" {
        // Cover the full generic portion, with the assistant still able to
        // provide the missing colored component.
        fund(&mut g, &color[1..]);
        assert!(offer(&g).is_none(), "assistant cannot cover a colored pip");
        fund(&mut g, &color[..1]);
    } else {
        fund(&mut g, color);
    }
    let spell = offer(&g).expect("jointly affordable");
    let mut dm = Payment {
        amount,
        target_count,
        ..Default::default()
    };
    act(&mut g, A, spell, &mut dm).unwrap();
    assert!(dm.contributed);
    let entry = g.stack.last().unwrap();
    assert_eq!(entry.targets.len(), target_count);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    assert_eq!(g.player(B).unwrap().mana_pool.total(), 2);
    assert_eq!(g.object(entry.object_id).unwrap().name, c.name);
}

fn encore(c: &Case, cost: &str, shared: bool) {
    let mut g = table();
    let proxy;
    let def = if shared {
        proxy = subject(&json!({"route":"briarblade-adept","faces":["Briarblade Adept"]}));
        &proxy[0]
    } else {
        &c.def
    };
    let id = g.create_object_from_definition(def, A, Zone::Graveyard);
    fund(&mut g, cost);
    let a = compute_legal_actions(&g, A)
        .unwrap()
        .into_iter()
        .find(|a| {
            matches!(a,
        LegalAction::ActivateAbility{source,..}if *source==id)
        })
        .unwrap();
    act(&mut g, A, a, &mut First).unwrap();
    resolve_stack_entry_with(&mut g, &mut First)
        .unwrap()
        .expect_complete();
    let tokens = g
        .battlefield
        .iter()
        .copied()
        .filter(|&x| g.object(x).unwrap().name == def.card.name)
        .collect::<Vec<_>>();
    assert_eq!(tokens.len(), 2);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    let (mut x, mut y) = (tokens[0], tokens[1]);
    if !attacks(&g, &[(x, B), (y, C)]) {
        std::mem::swap(&mut x, &mut y);
    }
    assert!(attacks(&g, &[(x, B), (y, C)]));
    assert!(!attacks(&g, &[(y, C)]));
    static_card(
        &mut g,
        B,
        StaticAbility::cant_attack_you_unless_controller_pays_per_attacker(2),
    );
    assert!(attacks(&g, &[(y, C)]), "decline to pay for Bob");
    assert!(attacks(&g, &[(x, C), (y, C)]), "both may attack Carol");
    assert!(!attacks(&g, &[]), "Carol has no attack tax");
}
fn destinations(g: &mut GameState) -> (ObjectId, ObjectId) {
    let walker = CardDefinitionBuilder::new(CardId::new(), "Observer")
        .card_types(vec![CardType::Planeswalker])
        .loyalty(5)
        .build();
    let battle = CardDefinitionBuilder::new(CardId::new(), "Fort")
        .card_types(vec![CardType::Battle])
        .subtypes(vec![ironsmith::Subtype::Siege])
        .defense(5)
        .build();
    let w = g.create_object_from_definition(&walker, B, Zone::Battlefield);
    let b = g.create_object_from_definition(&battle, A, Zone::Battlefield);
    assert!(g.set_battle_protector(b, C));
    (w, b)
}
struct Choose(Vec<String>);
impl DecisionMaker for Choose {
    fn decide_options(&mut self, g: &GameState, x: &SelectOptionsContext) -> Vec<usize> {
        if x.options.iter().any(|o| o.description == "Carol") {
            let want = self.0.remove(0);
            return vec![
                x.options
                    .iter()
                    .find(|o| o.description == want && o.legal)
                    .unwrap()
                    .index,
            ];
        }
        First.decide_options(g, x)
    }
}
fn mobilize(c: &Case, n: usize) {
    let mut g = table();
    let id = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    let (w, b) = destinations(&mut g);
    g.remove_summoning_sickness(id);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    g.mark_combat_phase_started();
    let mut q = TriggerQueue::new();
    let mut combat = CombatState::default();
    ironsmith::apply_attacker_declarations(
        &mut g,
        &mut combat,
        &mut q,
        &[AttackerDeclaration {
            creature: id,
            target: AttackTarget::Player(B),
        }],
    )
    .unwrap();
    g.combat = Some(combat);
    ironsmith::put_triggers_on_stack(&mut g, &mut q).unwrap();
    for offset in 0..3 {
        let mut fork = g.clone();
        let mut dm = Choose(
            (offset..offset + n)
                .map(|i| ["Carol", "Observer", "Fort"][i % 3].to_owned())
                .collect(),
        );
        for _ in 0..6 {
            if fork.stack.is_empty() {
                break;
            }
            resolve_stack_entry_with(&mut fork, &mut dm)
                .unwrap()
                .expect_complete();
        }
        assert!(dm.0.is_empty());
        let combat = fork.combat.as_ref().unwrap();
        let mut expected = (offset..offset + n)
            .map(|i| {
                [
                    AttackTarget::Player(C),
                    AttackTarget::Planeswalker(w),
                    AttackTarget::Battle(b),
                ][i % 3]
                    .clone()
            })
            .collect::<Vec<_>>();
        for a in combat.attackers.iter().filter(|a| a.creature != id) {
            let i = expected.iter().position(|t| *t == a.target).unwrap();
            expected.remove(i);
        }
        assert!(expected.is_empty());
    }
}
fn goad(c: &Case, key: &str) {
    let mut g = table();
    let id = vanilla(&mut g, A, Zone::Battlefield);
    g.remove_summoning_sickness(id);
    let src = g.create_object_from_definition(&c.def, B, Zone::Battlefield);
    g.add_goad_effect(id, B, Until::YourNextTurn, src);
    g.turn.phase = Phase::Combat;
    g.turn.step = Some(Step::DeclareAttackers);
    assert!(g.is_goaded(id));
    assert!(!attacks(&g, &[]) && !attacks(&g, &[(id, B)]));
    assert!(attacks(&g, &[(id, C)]));
    if key == "repeat" {
        g.add_goad_effect(id, B, Until::YourNextTurn, src);
        assert_eq!(g.active_goaders_for(id).len(), 1);
        assert!(attacks(&g, &[(id, C)]) && !attacks(&g, &[(id, B)]));
    }
    if matches!(key, "departed" | "expires") {
        assert!(g.leave_game(B).unwrap());
        assert!(g.is_goaded(id));
        assert!(!attacks(&g, &[]) && attacks(&g, &[(id, C)]));
    }
    g.next_turn();
    assert!(
        !g.is_goaded(id),
        "goad should expire at goader's next (or skipped) turn"
    );
}

fn goad_source(c: &Case, key: &str) {
    let mut g = table();
    let victim = vanilla(&mut g, B, Zone::Battlefield);
    if key == "baeloth" {
        let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        g.add_counters(src, CounterType::PlusOnePlusOne, 3).unwrap();
        g.refresh_continuous_state().unwrap();
        assert!(g.is_goaded(victim));
        g.add_counters(victim, CounterType::PlusOnePlusOne, 10)
            .unwrap();
        g.refresh_continuous_state().unwrap();
        assert!(!g.is_goaded(victim));
        let other = vanilla(&mut g, B, Zone::Battlefield);
        assert!(g.is_goaded(other));
        g.move_object_by_effect(src, Zone::Graveyard).unwrap();
        assert!(!g.is_goaded(other));
    } else {
        let entry = if key == "decorum" {
            StackEntry::new(g.create_object_from_definition(&c.def, A, Zone::Stack), A)
        } else {
            let src = g.create_object_from_definition(&c.def, A, Zone::Battlefield);
            let t = c
                .def
                .abilities
                .iter()
                .find_map(|a| match &a.kind {
                    AbilityKind::Triggered(t) => Some(t),
                    _ => None,
                })
                .unwrap();
            StackEntry::ability(src, A, t.effects.clone()).with_targets(vec![Target::Player(B)])
        };
        let other = vanilla(&mut g, A, Zone::Battlefield);
        g.push_to_stack(entry);
        resolve_stack_entry_with(&mut g, &mut First)
            .unwrap()
            .expect_complete();
        assert!(g.is_goaded(victim));
        let late = vanilla(&mut g, B, Zone::Battlefield);
        g.set_current_controller(other, B).unwrap();
        assert!(!g.is_goaded(late) && !g.is_goaded(other));
    }
}

struct Offer {
    order: Vec<PlayerId>,
    chosen: Vec<ObjectId>,
    accept_both: bool,
}
impl DecisionMaker for Offer {
    fn decide_boolean(&mut self, _: &GameState, x: &BooleanContext) -> bool {
        if x.player == A {
            return true;
        }
        self.order.push(x.player);
        self.accept_both || x.player == B
    }
    fn decide_objects(
        &mut self,
        _: &GameState,
        x: &ironsmith::SelectObjectsContext,
    ) -> Vec<ObjectId> {
        // Several simultaneous returns may be proposed before the moves
        // commit. Choose distinct physical cards from each graveyard.
        let selection: Vec<_> = x
            .candidates
            .iter()
            .filter(|o| o.legal && !self.chosen.contains(&o.id))
            .map(|o| o.id)
            .take(x.max.unwrap_or(x.min.max(1)))
            .collect();
        assert!(
            selection.len() >= x.min,
            "insufficient unused legal return choices"
        );
        self.chosen.extend_from_slice(&selection);
        selection
    }
}
fn offer(c: &Case, illegal: bool) {
    for accept_both in [false, true] {
        let mut g = table();
        let mut subjects = vec![];
        let land = CardDefinitionBuilder::new(CardId::new(), "Test land")
            .card_types(vec![CardType::Land])
            .build();
        for p in [A, B, C] {
            subjects.push(vanilla(&mut g, p, Zone::Battlefield));
            for _ in 0..4 {
                vanilla(&mut g, p, Zone::Graveyard);
                g.create_object_from_definition(&land, p, Zone::Library);
            }
        }
        let id = g.create_object_from_definition(&c.def, A, Zone::Stack);
        let mut e = StackEntry::new(id, A);
        if c.name == "Tempt with Vengeance" {
            e = e.with_x(2);
            g.object_mut(id).unwrap().x_value = Some(2);
        }
        if c.name == "Tempt with Reflections" {
            e = e.with_targets(vec![Target::Object(subjects[0])]);
        }
        g.push_to_stack(e);
        if illegal {
            g.move_object_by_effect(subjects[0], Zone::Graveyard)
                .unwrap();
        }
        let mut dm = Offer {
            order: vec![],
            chosen: vec![],
            accept_both,
        };
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        if illegal {
            assert!(dm.order.is_empty());
            assert_eq!(g.battlefield.len(), 2);
        } else {
            assert_eq!(dm.order, [B, C]);
            if c.name == "Tempt with Immortality" {
                // The resolved sorcery also entered A's graveyard. Count only
                // the four original creature cards in each graveyard.
                let counts = [A, B, C].map(|p| {
                    4 - g.player(p).unwrap().graveyard.iter()
                        .filter(|&&id| g.object(id).unwrap().card_types.contains(&CardType::Creature))
                        .count()
                });
                assert_eq!(
                    counts,
                    [2 + usize::from(accept_both), 1, usize::from(accept_both)],
                    "graveyard returns with accept_both={accept_both}, selections {:?}",
                    dm.chosen
                );
            }
            for (i, n) in [2 + usize::from(accept_both), 1, usize::from(accept_both)]
                .into_iter()
                .enumerate()
            {
                let p = [A, B, C][i];
                if c.name == "Tempt with Glory" {
                    assert_eq!(
                        g.counter_count(subjects[i], CounterType::PlusOnePlusOne),
                        n as u32
                    );
                } else {
                    let created = g
                        .battlefield
                        .iter()
                        .filter(|&&x| g.current_controller(x) == Some(p))
                        .count()
                        - 1;
                    assert_eq!(
                        created,
                        if c.name == "Tempt with Vengeance" {
                            2 * n
                        } else {
                            n
                        }
                    );
                    if c.name == "Tempt with Bunnies" {
                        assert_eq!(g.player(p).unwrap().hand.len(), n);
                    }
                }
            }
        }
    }
}

pub(super) fn run(c: &Case) {
    let key = c.scenario.strip_prefix("shared:").unwrap_or(&c.scenario);
    let parts = key.split(':').collect::<Vec<_>>();
    match parts[0] {
        "assist" => assist(c, parts[1], parts[2]),
        "offer" | "illegal" => offer(c, key == "illegal"),
        "encore" => encore(c, parts[1], c.scenario.starts_with("shared:")),
        "mobilize" => mobilize(c, parts[1].parse().unwrap()),
        "defender" => {
            use ironsmith::combat_state::defending_player_for_attack_target as defender;
            let mut g = table();
            let (w, b) = destinations(&mut g);
            assert_eq!(defender(&g, &AttackTarget::Planeswalker(w)), Some(B));
            assert_eq!(defender(&g, &AttackTarget::Battle(b)), Some(C));
            g.set_current_controller(w, C).unwrap();
            assert_eq!(defender(&g, &AttackTarget::Planeswalker(w)), Some(C));
        }
        "goad" | "expires" | "departed" | "repeat" => goad(c, key),
        "baeloth" | "rager" | "decorum" => goad_source(c, key),
        _ => panic!("unknown assist case"),
    }
}
