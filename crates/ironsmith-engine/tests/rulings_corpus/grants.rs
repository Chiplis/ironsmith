//! Compare a one-shot cast instruction with ongoing permission to play a card.
//! Shared cases start at the relevant instruction, independent of its trigger.
use super::*;
use ironsmith::{
    AlternativeCastingMethod, CastingMethod, DecisionMaker, Effect, EffectContext, LegalAction,
    ManaCost, ManaSymbol, ObjectFilter, OptionalCost, PlayerFilter, PriorityLoopState,
    PriorityResponse, StackEntry, TotalCost, TriggerQueue, UnifiedObjectSnapshot,
    compute_legal_actions,
    costs::Cost,
    decision::{GameProgress, SelectFirstDecisionMaker},
    decisions::context::BooleanContext,
    execute_effect,
    game_loop::{
        apply_decision_context_with_dm, apply_priority_response_with_dm, resolve_stack_entry,
    },
    grant::Grantable,
};
use std::sync::OnceLock;

fn action(g: &GameState, id: ObjectId) -> Option<LegalAction> {
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|a| matches!(a,LegalAction::CastSpell{spell_id,..} if *spell_id==id))
}

fn probe(ty: CardType) -> CardDefinition {
    CardDefinitionBuilder::new(CardId::new(), "Permission test")
        .card_types(vec![ty])
        .mana_cost(ManaCost::from_pips(vec![vec![ManaSymbol::Blue]]))
        .with_spell_effect(vec![Effect::gain_life(1)])
        .build()
}

struct Decline(bool);
impl DecisionMaker for Decline {
    fn decide_boolean(&mut self, _: &GameState, _: &BooleanContext) -> bool {
        self.0 = true;
        false
    }
}

fn free(c: &Case, k: &str, poor: bool) {
    let mut g = game();
    let src = creature(&mut g, "Source", 2, 2);
    let mut d = if c.scenario.starts_with("shared:") {
        probe(CardType::Sorcery)
    } else {
        c.def.clone()
    };
    if k == "x" {
        d.card.mana_cost = Some(ManaCost::from_pips(vec![
            vec![ManaSymbol::X],
            vec![ManaSymbol::Blue],
        ]));
    }
    if k == "prices" {
        d.additional_cost = TotalCost::from_cost(Cost::life(3));
        d.optional_costs
            .push(OptionalCost::kicker(TotalCost::from_cost(Cost::life(2))));
        d.alternative_casts.extend(
            CardDefinitionBuilder::new(CardId::new(), "Alternate")
                .overload(ManaCost::new())
                .build()
                .alternative_casts,
        );
        if poor {
            g.player_mut(A).unwrap().life = 2;
        }
    }
    if k == "cleave" {
        d.alternative_casts.extend(
            CardDefinitionBuilder::new(CardId::new(), "Alternative")
                .cleave(ManaCost::new())
                .build()
                .alternative_casts,
        );
    }
    if k == "overload" {
        let body = CardDefinitionBuilder::new(CardId::new(), "Artifact opponent")
            .card_types(vec![CardType::Artifact, CardType::Creature])
            .power_toughness(PowerToughness::fixed(2, 2))
            .build();
        g.create_object_from_definition(&body, B, Zone::Battlefield);
        // March of Progress specifically needs an artifact creature we control.
        if c.name == "March of Progress" {
            g.create_object_from_definition(&body, A, Zone::Battlefield);
        }
    }
    let zone = if k == "costless" {
        Zone::Hand
    } else {
        Zone::Exile
    };
    let id = g.create_object_from_definition(&d, A, zone);
    let stable = g.object(id).unwrap().stable_id;
    let blue = if c.name == "March of Progress" { 7 } else { 2 };
    g.player_mut(A).unwrap().mana_pool.blue = blue;
    if k == "costless" {
        assert!(d.card.mana_cost.is_none());
        assert!(action(&g, id).is_none(), "cannot pay a nonexistent cost");
    }
    let offer = Effect::may_cast_matching_spell_without_paying_mana_cost(
        PlayerFilter::You,
        ObjectFilter::nonland(),
        zone,
    );
    if k == "immediate" {
        g.turn.active_player = B;
        g.push_to_stack(StackEntry::ability(src, B, vec![Effect::gain_life(1)]));
        let mut stop = Decline(false);
        let mut no = g.clone();
        execute_effect(&mut no, &offer, &mut EffectContext::new(src, A, &mut stop)).unwrap();
        assert!(stop.0 && no.exile.contains(&id));
        resolve_stack_entry(&mut no).unwrap();
        no.turn.active_player = A;
        no.turn.priority_player = Some(A);
        assert!(action(&no, id).is_none(), "declining cannot defer the cast");
    }
    execute_effect(
        &mut g,
        &offer,
        &mut EffectContext::new(src, A, &mut SelectFirstDecisionMaker),
    )
    .unwrap();
    if poor {
        assert!(g.stack.is_empty() && g.exile.contains(&id));
        assert_eq!(g.player(A).unwrap().life, 2);
    } else {
        let entry = g.stack.last().expect("free spell");
        assert!(!entry.is_ability);
        let object = g.object(entry.object_id).unwrap();
        assert_eq!(object.stable_id, stable);
        assert_eq!(object.mana_spent_to_cast.total(), 0);
        assert_eq!(g.player(A).unwrap().mana_pool.total(), blue as u32);
        assert!(!matches!(
            entry.casting_method,
            CastingMethod::Alternative(_) | CastingMethod::AlternativePrice { .. }
        ));
        assert!(!matches!(
            object.cast_alternative_method_owned(),
            Some(
                AlternativeCastingMethod::Cleave { .. } | AlternativeCastingMethod::Overload { .. }
            )
        ));
        match k {
            "x" | "named-x" => {
                assert_eq!(entry.x_value.unwrap_or(0), 0);
                assert_eq!(
                    UnifiedObjectSnapshot::from_object(object, &g).mana_value(),
                    d.card.mana_cost.as_ref().unwrap().mana_value()
                );
            }
            "converge" => {
                // Evaluate the same value consumed by converge while the spell
                // is on the stack. Its printed colors must not contribute.
                let spell = entry.object_id;
                let effect = Effect::gain_life(ironsmith::Value::ColorsOfManaSpentToCastThisSpell);
                execute_effect(&mut g, &effect, &mut EffectContext::new_default(spell, A)).unwrap();
                assert_eq!(g.player(A).unwrap().life, 20);
                g.object_mut(spell).unwrap().mana_spent_to_cast.red = 1;
                execute_effect(&mut g, &effect, &mut EffectContext::new_default(spell, A)).unwrap();
                assert_eq!(g.player(A).unwrap().life, 21);
            }
            "prices" => {
                assert!(entry.optional_costs_paid.was_kicked());
                assert_eq!(g.player(A).unwrap().life, 15);
            }
            "overload" => assert_eq!(entry.targets.len(), 1, "ordinary spell has a target"),
            "immediate" => {
                assert_eq!(g.stack.len(), 2);
                resolve_stack_entry(&mut g).unwrap();
                assert_eq!(g.player(A).unwrap().life, 21);
                assert_eq!(g.player(B).unwrap().life, 20);
            }
            _ => {}
        }
    }
}

fn ongoing(k: &str) {
    let mut g = game();
    let src = creature(&mut g, "Permission source", 1, 1);
    let zone = match k {
        "graveyard" => Zone::Graveyard,
        "library" => Zone::Library,
        _ => Zone::Exile,
    };
    let s = g.create_object_from_definition(&probe(CardType::Sorcery), A, zone);
    let land = CardDefinitionBuilder::new(CardId::new(), "Land")
        .card_types(vec![CardType::Land])
        .build();
    let mut l = g.clone();
    let id = l.create_object_from_definition(&land, A, zone);
    let play = |g: &GameState| {
        compute_legal_actions(g, A)
            .unwrap()
            .contains(&LegalAction::PlayLand { land_id: id })
    };
    assert!(!play(&l));
    let grant = |g: &mut GameState| {
        g.effect_store
            .grant_registry
            .grant_to_filter_until_end_of_turn(
                ObjectFilter::default(),
                zone,
                A,
                Grantable::play_from(),
                src,
                g.turn.turn_number,
            )
    };
    grant(&mut l);
    assert!(play(&l));
    l.player_mut(A).unwrap().lands_played_this_turn = 1;
    assert!(!play(&l));
    l.player_mut(A).unwrap().lands_played_this_turn = 0;
    l.turn.active_player = B;
    assert!(!play(&l));
    g.player_mut(A).unwrap().mana_pool.blue = 1;
    assert!(action(&g, s).is_none());
    grant(&mut g);
    assert!(action(&g, s).is_some());
    g.player_mut(A).unwrap().mana_pool.blue = 0;
    assert!(action(&g, s).is_none());
    g.player_mut(A).unwrap().mana_pool.blue = 1;
    g.turn.active_player = B;
    assert!(action(&g, s).is_none());
    g.turn.active_player = A;
    g.push_to_stack(StackEntry::ability(src, A, vec![Effect::gain_life(1)]));
    assert!(action(&g, s).is_none());
    let i = g.create_object_from_definition(&probe(CardType::Instant), A, zone);
    g.turn.active_player = B;
    assert!(action(&g, i).is_some());
}

fn printed(name: &str, block: &str) -> CardDefinition {
    ironsmith_compiler_runtime::compile_to_runtime_definition(name, block, false).unwrap()
}
fn foretell() {
    static FAST: OnceLock<CardDefinition> = OnceLock::new();
    static SLOW: OnceLock<CardDefinition> = OnceLock::new();
    let mut g = game();
    let fast = FAST.get_or_init(|| {
        printed(
            "Behold the Multiverse",
            "Mana cost: {3}{U}\nType: Instant\nScry 2, then draw two cards.\nForetell {1}{U}",
        )
    });
    let slow = SLOW.get_or_init(|| {
        printed(
            "Doomskar",
            "Mana cost: {3}{W}{W}\nType: Sorcery\nDestroy all creatures.\nForetell {1}{W}{W}",
        )
    });
    for (d, instant) in [(fast, true), (slow, false)] {
        let id = g.create_object_from_definition(d, A, Zone::Hand);
        g.player_mut(A).unwrap().mana_pool.colorless = 2;
        ironsmith::special_actions::perform(
            ironsmith::SpecialAction::Foretell { card_id: id },
            &mut g,
            A,
            &mut SelectFirstDecisionMaker,
        )
        .unwrap();
        let ex = *g.exile.last().unwrap();
        g.player_mut(A).unwrap().mana_pool.blue = 1;
        g.player_mut(A).unwrap().mana_pool.white = 2;
        assert!(action(&g, ex).is_none());
        g.turn.turn_number += 1;
        g.turn.active_player = B;
        assert_eq!(action(&g, ex).is_some(), instant);
        g.turn.turn_number += 1;
        g.turn.active_player = A;
        assert!(action(&g, ex).is_some());
        g = game();
    }
}
fn spend(c: &Case) {
    static ORRERY: OnceLock<CardDefinition> = OnceLock::new();
    static PALADIN: OnceLock<CardDefinition> = OnceLock::new();
    let orrery=ORRERY.get_or_init(||printed("Chromatic Orrery","Mana cost: {7}\nType: Legendary Artifact\nYou may spend mana as though it were mana of any color."));
    let d = if c.scenario == "adamant" {
        &c.def
    } else {
        PALADIN.get_or_init(||printed("Ardenvale Paladin","Mana cost: {3}{W}\nType: Creature — Human Knight\nPower/Toughness: 2/5\nAdamant — This creature enters with a +1/+1 counter on it if at least three white mana was spent to cast it."))
    };
    let mut g = game();
    let cost = d.card.mana_cost.as_ref().unwrap().mana_value();
    let id = g.create_object_from_definition(d, A, Zone::Hand);
    let stable = g.object(id).unwrap().stable_id;
    g.player_mut(A).unwrap().mana_pool.colorless = u64::from(cost);
    assert!(action(&g, id).is_none());
    g.create_object_from_definition(orrery, A, Zone::Battlefield);
    g.player_mut(A).unwrap().mana_pool.colorless -= 1;
    assert!(action(&g, id).is_none(), "permission does not remove a pip");
    g.player_mut(A).unwrap().mana_pool.colorless += 1;
    let cast = action(&g, id).expect("pay colored pip with colorless mana");
    let mut state = PriorityLoopState::new(g.players_in_game());
    let mut q = TriggerQueue::new();
    let dm = &mut SelectFirstDecisionMaker;
    let mut progress = apply_priority_response_with_dm(
        &mut g,
        &mut q,
        &mut state,
        &PriorityResponse::PriorityAction(cast),
        dm,
    )
    .unwrap();
    for _ in 0..24 {
        if state.pending_cast.is_none() && state.pending_method_selection.is_none() {
            break;
        }
        let GameProgress::NeedsDecisionCtx(ctx) = progress else {
            panic!("payment interrupted")
        };
        progress = apply_decision_context_with_dm(&mut g, &mut q, &mut state, &ctx, dm).unwrap();
    }
    assert!(state.pending_cast.is_none() && state.pending_method_selection.is_none());
    let obj = g.object(g.stack.last().unwrap().object_id).unwrap();
    assert_eq!(obj.stable_id, stable);
    assert_eq!(obj.mana_spent_to_cast.colorless, u64::from(cost));
    assert_eq!(obj.mana_spent_to_cast.total(), cost);
    assert_eq!(g.player(A).unwrap().mana_pool.total(), 0);
    resolve_stack_entry(&mut g).unwrap();
    let now = g.find_object_by_stable_id(stable).unwrap();
    assert_eq!(g.object(now).unwrap().zone, Zone::Battlefield);
    assert_eq!(g.counter_count(now, CounterType::PlusOnePlusOne), 0);
}

pub(super) fn run(c: &Case) {
    let k = c.scenario.strip_prefix("shared:").unwrap_or(&c.scenario);
    match k {
        "adamant" | "color" => spend(c),
        "exile" | "library" | "graveyard" => ongoing(k),
        "foretell" => foretell(),
        "prices" => {
            free(c, k, true);
            free(c, k, false);
        }
        "x" | "named-x" | "costless" | "cleave" | "overload" | "immediate" | "converge"
        | "no-payment" => free(c, k, false),
        _ => panic!("unknown grant {k}"),
    }
}
