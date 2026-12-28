//! Distinguish creating tokens, performing keyword actions and activating tokens.
use super::*;
use ironsmith::{
    ColorSet, ConditionExpr, DecisionMaker, Effect, EffectContext, EffectExecutor, LegalAction,
    ManaSymbol, ObjectFilter, PlayerFilter, PriorityLoopState, PriorityResponse,
    SelectObjectsContext, StackEntry, Subtype, Target, TriggerQueue, Value,
    cards::tokens::*,
    costs::{Cost, CostContext},
    decision::{GameProgress, SelectFirstDecisionMaker},
    decisions::context::OrderContext,
    effects::{CreateTokenEffect, EmitKeywordActionEffect, InvestigateEffect},
    events::{KeywordActionEvent, KeywordActionKind},
    game_loop::{
        apply_decision_context_with_dm, apply_priority_response_with_dm, resolve_stack_entry_with,
    },
    object::{AttachmentTarget, ObjectKind},
};
fn count(g: &GameState, ty: Subtype) -> usize {
    g.battlefield
        .iter()
        .filter(|&&x| g.current_has_subtype(x, ty))
        .count()
}
fn create(g: &mut GameState, src: ObjectId, d: CardDefinition, n: i32) {
    CreateTokenEffect::you(d, n)
        .execute(g, &mut EffectContext::new_default(src, A))
        .unwrap();
}
fn body(name: &str, p: i32) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), name)
        .token()
        .shroud()
        .card_types(vec![CardType::Creature])
        .power_toughness(PowerToughness::fixed(p, p))
        .build()
}
struct ChoosePower(Vec<i32>);
impl DecisionMaker for ChoosePower {
    fn decide_objects(&mut self, g: &GameState, ctx: &SelectObjectsContext) -> Vec<ObjectId> {
        let p = self.0.remove(0);
        vec![
            ctx.candidates
                .iter()
                .find(|x| x.legal && g.current_power(x.id) == Some(p))
                .expect("populate choice")
                .id,
        ]
    }
}
fn populate(c: &Case, k: &str) {
    for pick in [2, 3] {
        let mut g = game();
        let src = g.create_object_from_definition(
            &c.def,
            A,
            if k == "multiple" || k == "zero" || k == "exile_first" {
                Zone::Stack
            } else {
                Zone::Hand
            },
        );
        creature(&mut g, "Not a token", 1, 1);
        g.create_token_object_from_definition(&body("Opponent", 4), B, Zone::Battlefield);
        create(&mut g, src, food_token_definition(), 1);
        let old = g.battlefield.len();
        if k == "empty" {
            ironsmith::execute_effect(
                &mut g,
                &Effect::populate(1),
                &mut EffectContext::new_default(src, A),
            )
            .unwrap();
            assert_eq!(g.battlefield.len(), old);
        }
        create(&mut g, src, body("Old", 2), 1);
        let mut choices = ChoosePower(vec![pick]);
        match k {
            "multiple" | "zero" => {
                create(&mut g, src, body("New", 3), 1);
                choices.0 = if k == "zero" {
                    vec![]
                } else {
                    vec![pick, 5 - pick]
                };
                g.push_to_stack(StackEntry::new(src, A).with_x(if k == "zero" { 0 } else { 2 }));
            }
            "exile_first" => {
                let target = g.create_token_object_from_definition(
                    &squirrel_token_definition(),
                    A,
                    Zone::Battlefield,
                );
                g.push_to_stack(StackEntry::new(src, A).with_targets(vec![Target::Object(target)]));
                choices.0.clear();
            }
            _ => g.push_to_stack(StackEntry::ability(
                src,
                A,
                vec![
                    Effect::create_tokens(body("New", 3), 1),
                    Effect::populate(1),
                ],
            )),
        }
        resolve_stack_entry_with(&mut g, &mut choices)
            .unwrap()
            .expect_complete();
        assert!(choices.0.is_empty());
        let mut powers = g
            .battlefield
            .iter()
            .copied()
            .filter(|&x| {
                g.current_controller(x) == Some(A) && g.object(x).unwrap().kind == ObjectKind::Token
            })
            .filter_map(|x| g.current_power(x))
            .collect::<Vec<_>>();
        powers.sort();
        let mut expected = match k {
            "zero" => vec![2, 3],
            "multiple" => vec![2, 2, 3, 3],
            "exile_first" => vec![2, 2],
            _ => vec![2, 3, pick],
        };
        expected.sort();
        assert_eq!(powers, expected);
    }
}

fn investigate(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Hand);
    if c.scenario == "investigate" {
        for _ in 0..2 {
            g.create_object_from_definition(&c.def, A, Zone::Battlefield);
        }
    }
    let n = if c.scenario == "investigate" { 3 } else { 1 };
    for action in [false, true] {
        let mut ctx = EffectContext::new_default(src, A);
        let out = if action {
            InvestigateEffect::you(1).execute(&mut g, &mut ctx)
        } else {
            CreateTokenEffect::you(clue_token_definition(), 1).execute(&mut g, &mut ctx)
        }
        .unwrap();
        assert_eq!(count(&g, Subtype::Clue), if action { 2 * n } else { n });
        assert_eq!(
            out.events
                .iter()
                .filter(|e| e
                    .downcast::<KeywordActionEvent>()
                    .is_some_and(|e| e.action == KeywordActionKind::Investigate))
                .count(),
            usize::from(action)
        );
    }
}

fn artifact(c: &Case, k: &str) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Library);
    let (ty, def, cost) = match k {
        "food" => (Subtype::Food, food_token_definition(), 2),
        "mutagen" => (Subtype::Mutagen, mutagen_token_definition(), 1),
        "map" => (Subtype::Map, map_token_definition(), 1),
        "gold" => (Subtype::Gold, gold_token_definition(), 0),
        _ => (Subtype::Clue, clue_token_definition(), 2),
    };
    let id = g.create_token_object_from_definition(&def, A, Zone::Battlefield);
    assert!(g.current_has_card_type(id, CardType::Artifact) && g.current_has_subtype(id, ty));
    assert_eq!(g.current_colors(id), Some(ColorSet::COLORLESS));
    if k == "gold" {
        g.tap(id);
        ironsmith::special_actions::perform_activate_mana_ability(
            &mut g,
            A,
            id,
            0,
            &mut SelectFirstDecisionMaker,
        )
        .unwrap();
        assert_eq!(g.player(A).unwrap().mana_pool.total(), 1);
        assert_eq!(g.player(A).unwrap().mana_pool.colorless, 0);
        assert!(!g.battlefield.contains(&id));
        return;
    }
    let obj = creature(&mut g, "Subject", 2, 2);
    let offered = |g: &GameState| {
        ironsmith::compute_legal_actions(g, A)
            .unwrap()
            .iter()
            .any(|a| matches!(a,LegalAction::ActivateAbility{source,..}if *source==id))
    };
    g.player_mut(A)
        .unwrap()
        .mana_pool
        .add(ManaSymbol::Colorless, cost - 1);
    assert!(!offered(&g));
    g.player_mut(A)
        .unwrap()
        .mana_pool
        .add(ManaSymbol::Colorless, 1);
    g.tap(id);
    assert_eq!(offered(&g), k == "clue");
    g.untap(id);
    g.turn.phase = Phase::Combat;
    assert_eq!(offered(&g), matches!(k, "clue" | "food"));
    g.turn.phase = Phase::FirstMain;
    assert!(offered(&g));
    let mut q = TriggerQueue::new();
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut dm = SelectFirstDecisionMaker;
    let mut progress = apply_priority_response_with_dm(
        &mut g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(LegalAction::ActivateAbility {
            source: id,
            ability_index: 0,
        }),
        &mut dm,
    )
    .unwrap();
    for _ in 0..12 {
        if state.pending_activation.is_none() {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("expected payment or target")
        };
        progress =
            apply_decision_context_with_dm(&mut g, &mut q, &mut state, &ctx, &mut dm).unwrap();
    }
    assert!(state.pending_activation.is_none());
    assert!(!g.battlefield.contains(&id));
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    resolve_stack_entry_with(&mut g, &mut dm)
        .unwrap()
        .expect_complete();
    match k {
        "food" => assert_eq!(g.player(A).unwrap().life, 23),
        "clue" => assert_eq!(g.player(A).unwrap().hand.len(), 1),
        "map" if c.def.card.card_types.contains(&CardType::Land) => {
            assert_eq!(g.player(A).unwrap().hand.len(), 1)
        }
        _ => assert_eq!(g.counter_count(obj, CounterType::PlusOnePlusOne), 1),
    }
    if k == "clue" {
        assert!(!g.player(A).unwrap().library.contains(&src));
    }
}

fn replacement(c: &Case, k: &str) {
    let mut g = game();
    let copies = if matches!(k, "manufactor2" | "bilbo2" | "xorn") {
        2
    } else {
        1
    };
    for _ in 0..copies {
        g.create_object_from_definition(&c.def, A, Zone::Battlefield);
    }
    let src = g.new_object_id();
    match k {
        "double" => {
            g.push_to_stack(StackEntry::ability(
                src,
                A,
                vec![
                    Effect::create_tokens(squirrel_token_definition(), 1),
                    Effect::create_tokens(food_token_definition(), 2),
                ],
            ));
            resolve_stack_entry_with(&mut g, &mut SelectFirstDecisionMaker)
                .unwrap()
                .expect_complete();
            assert_eq!(count(&g, Subtype::Squirrel), 2);
            assert_eq!(count(&g, Subtype::Food), 4);
        }
        "extra" => {
            create(&mut g, src, squirrel_token_definition(), 2);
            assert_eq!(count(&g, Subtype::Food), 1);
            create(&mut g, src, treasure_token_definition(), 1);
            assert_eq!(count(&g, Subtype::Food), 2);
        }
        "xorn" => {
            create(&mut g, src, treasure_token_definition(), 2);
            assert_eq!(count(&g, Subtype::Treasure), 4);
        }
        "bilbo1" | "bilbo2" => {
            create(&mut g, src, food_token_definition(), 2);
            assert_eq!(count(&g, Subtype::Food), 2);
            assert_eq!(count(&g, Subtype::Treasure), 2 * copies);
        }
        _ => {
            for (i, d) in [
                clue_token_definition(),
                food_token_definition(),
                treasure_token_definition(),
            ]
            .into_iter()
            .enumerate()
            {
                create(&mut g, src, d, 2);
                for t in [Subtype::Clue, Subtype::Food, Subtype::Treasure] {
                    assert_eq!(count(&g, t), (i + 1) * if copies == 1 { 2 } else { 6 });
                }
            }
        }
    }
}
fn forage(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let mut dm = SelectFirstDecisionMaker;
    let ctx = CostContext::new(src, A, &mut dm);
    let cost = Cost::effect(EmitKeywordActionEffect::new(KeywordActionKind::Forage, 1));
    g.create_token_object_from_definition(&food_token_definition(), B, Zone::Battlefield);
    for _ in 0..2 {
        g.create_object_from_definition(&c.def, A, Zone::Graveyard);
    }
    assert!(cost.can_pay(&g, &ctx).is_err());
    let mut food = g.clone();
    food.create_token_object_from_definition(&food_token_definition(), A, Zone::Battlefield);
    assert!(cost.can_pay(&food, &ctx).is_ok());
    g.create_object_from_definition(&c.def, A, Zone::Graveyard);
    assert!(cost.can_pay(&g, &ctx).is_ok());
}

fn descend(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let descended = |g: &GameState| {
        ironsmith::condition_eval::evaluate_condition_resolution(
            g,
            &ConditionExpr::PlayerDescendedThisTurn {
                player: PlayerFilter::You,
            },
            &EffectContext::new_default(src, A),
        )
        .unwrap()
    };
    let token =
        g.create_token_object_from_definition(&squirrel_token_definition(), A, Zone::Battlefield);
    let grave = g.move_object_by_effect(token, Zone::Graveyard).unwrap();
    assert!(g.player(A).unwrap().graveyard.contains(&grave));
    assert!(!descended(&g));
    ironsmith::rules::state_based::apply_state_based_actions_with(
        &mut g,
        &mut SelectFirstDecisionMaker,
    )
    .unwrap();
    assert!(!g.player(A).unwrap().graveyard.contains(&grave));
    assert!(!descended(&g));
    let real = creature(&mut g, "Creature card", 2, 2);
    g.move_object_by_effect(real, Zone::Graveyard).unwrap();
    assert!(descended(&g));
}

fn airbend(c: &Case) {
    let lesson =
        super::subject(&json!({"route":"airbending-lesson","faces":["Airbending Lesson"]}));
    for token in [false, true] {
        let mut g = game();
        g.create_object_from_definition(&c.def, A, Zone::Library);
        let id = if token {
            g.create_token_object_from_definition(
                &squirrel_token_definition(),
                A,
                Zone::Battlefield,
            )
        } else {
            creature(&mut g, "Real", 2, 2)
        };
        let spell = g.create_object_from_definition(&lesson[0], A, Zone::Stack);
        g.push_to_stack(StackEntry::new(spell, A).with_targets(vec![Target::Object(id)]));
        resolve_stack_entry_with(&mut g, &mut SelectFirstDecisionMaker)
            .unwrap()
            .expect_complete();
        assert!(!g.battlefield.contains(&id));
        ironsmith::rules::state_based::apply_state_based_actions_with(
            &mut g,
            &mut SelectFirstDecisionMaker,
        )
        .unwrap();
        assert_eq!(g.exile.len(), usize::from(!token));
        g.player_mut(A)
            .unwrap()
            .mana_pool
            .add(ManaSymbol::Colorless, 2);
        assert_eq!(
            ironsmith::compute_legal_actions(&g, A).unwrap().iter().any(
                |a| matches!(a,LegalAction::CastSpell{spell_id,..}if g.exile.contains(spell_id))
            ),
            !token
        );
    }
}
fn scion(c: &Case) {
    let mut g = game();
    let src = g.create_object_from_definition(&c.def, A, Zone::Hand);
    let d = super::subject(&json!({"route":"call-the-scions","faces":["Call the Scions"]}));
    let spell = g.create_object_from_definition(&d[0], A, Zone::Stack);
    g.push_to_stack(StackEntry::new(spell, A));
    resolve_stack_entry_with(&mut g, &mut SelectFirstDecisionMaker)
        .unwrap()
        .expect_complete();
    let count_type = |g: &GameState, ty| {
        ironsmith::effects::resolve_value(
            g,
            &Value::Count(ObjectFilter::creature().with_subtype(ty)),
            &EffectContext::new_default(src, A),
        )
        .unwrap()
    };
    assert_eq!(count_type(&g, Subtype::Eldrazi), 2);
    assert_eq!(count_type(&g, Subtype::Scion), 2);
    let d = CardDefinitionBuilder::new(CardId::new(), "Drone")
        .card_types(vec![CardType::Creature])
        .subtypes(vec![Subtype::Eldrazi, Subtype::Drone])
        .power_toughness(PowerToughness::fixed(2, 2))
        .build();
    g.create_object_from_definition(&d, A, Zone::Battlefield);
    assert_eq!(count_type(&g, Subtype::Eldrazi), 3);
    assert_eq!(count_type(&g, Subtype::Scion), 2);
}

// Two otherwise identical copies are individual objects. Reversing the
// controller's ordering/selection must allow either object to survive.
struct RoleOrder(bool);
impl DecisionMaker for RoleOrder {
    fn decide_order(&mut self, _: &GameState, ctx: &OrderContext) -> Vec<ObjectId> {
        let mut ids = ctx.items.iter().map(|(x, _)| *x).collect::<Vec<_>>();
        if self.0 {
            ids.reverse();
        }
        ids
    }
    fn decide_objects(&mut self, _: &GameState, ctx: &SelectObjectsContext) -> Vec<ObjectId> {
        let mut ids = ctx
            .candidates
            .iter()
            .filter(|x| x.legal)
            .map(|x| x.id)
            .collect::<Vec<_>>();
        if self.0 {
            ids.reverse();
        }
        ids.into_iter().take(1).collect()
    }
}
fn roles(c: &Case) {
    let winners = [false, true].map(|reverse| {
        let mut g = game();
        let src = g.create_object_from_definition(&c.def, A, Zone::Hand);
        let host = creature(&mut g, "Host", 2, 2);
        let mut dm = RoleOrder(reverse);
        g.push_to_stack(StackEntry::ability(
            src,
            A,
            vec![Effect::create_tokens(monster_role_token_definition(), 2)],
        ));
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        let mut roles = g
            .battlefield
            .iter()
            .copied()
            .filter(|&x| g.current_has_subtype(x, Subtype::Role))
            .collect::<Vec<_>>();
        roles.sort_by_key(|x| x.0);
        assert_eq!(roles.len(), 2);
        for &x in &roles {
            assert_eq!(
                g.object(x).unwrap().attached_to,
                Some(AttachmentTarget::Object(host))
            );
        }
        ironsmith::rules::state_based::apply_state_based_actions_with(&mut g, &mut dm).unwrap();
        assert_eq!(count(&g, Subtype::Role), 1);
        roles
            .iter()
            .position(|x| g.battlefield.contains(x))
            .unwrap()
    });
    assert_ne!(
        winners[0], winners[1],
        "controller must be able to choose either simultaneous Role"
    );
}

pub(super) fn run(c: &Case) {
    let k = c.scenario.trim_start_matches("shared:");
    match k {
        "simultaneous_roles" => roles(c),
        "empty" | "populate" | "multiple" | "zero" | "exile_first" => populate(c, k),
        "investigate" => investigate(c),
        "clue" | "food" | "mutagen" | "map" | "gold" => artifact(c, k),
        "forage" => forage(c),
        "descend" => descend(c),
        "exiled" => airbend(c),
        "scion" => scion(c),
        "manufactor1" | "manufactor2" | "bilbo1" | "bilbo2" | "double" | "extra" | "xorn" => {
            replacement(c, k)
        }
        _ => panic!("unexpected token ruling {k}"),
    }
}
