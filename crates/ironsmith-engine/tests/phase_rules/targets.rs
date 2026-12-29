use ironsmith::{
    decision::{DecisionMaker, LegalAction},
    game_loop::*,
    *,
};
use ironsmith_compiler_runtime::compile_to_runtime_definition as compile;
const A: PlayerId = PlayerId(0);
struct Accept {
    prompts: Vec<usize>,
}
impl DecisionMaker for Accept {
    fn decide_boolean(&mut self, _: &GameState, c: &BooleanContext) -> bool {
        c.can_accept
    }
    fn decide_objects(&mut self, _: &GameState, c: &SelectObjectsContext) -> Vec<ObjectId> {
        self.prompts.push(c.candidates.len());
        c.candidates
            .iter()
            .filter(|x| x.legal)
            .take(c.max.unwrap_or(c.min))
            .map(|x| x.id)
            .collect()
    }
}

fn table() -> GameState {
    let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
    g.turn.phase = Phase::FirstMain;
    g.turn.step = None;
    g.turn.priority_player = Some(A);
    g
}

fn spell_action(g: &mut GameState) -> LegalAction {
    g.refresh_continuous_state().unwrap();
    compute_legal_actions(g, A)
        .unwrap()
        .into_iter()
        .find(|x| matches!(x, LegalAction::CastSpell { .. }))
        .expect("legal spell")
}

fn bear() -> cards::CardDefinition {
    compile(
        "Grizzly Bears",
        "Mana cost: {1}{G}\nType: Creature — Bear\nPower/Toughness: 2/2",
        false,
    )
    .unwrap()
}

#[test]
fn phase_rules_sunder_can_make_its_own_incubator() {
    use ironsmith::effects::{ConvertEffect, TargetingCapability, TransformEffect};
    assert!(
        TransformEffect::target_permanent()
            .get_target_spec()
            .is_some()
    );
    assert!(
        ConvertEffect::target_permanent()
            .get_target_spec()
            .is_some()
    );
    let mut g = table();
    let card = compile(
        "Sunder the Gateway",
        "Mana cost: {1}{W}\nType: Sorcery\nChoose one —\n• Destroy target nontoken artifact or enchantment an opponent controls. Incubate 2.\n• Incubate 2, then transform an Incubator token you control.",
        false,
    ).unwrap();
    g.create_object_from_definition(&card, A, Zone::Hand);
    g.players[0].mana_pool.add(ManaSymbol::White, 2);
    spell_action(&mut g);
}

#[test]
fn phase_rules_conditional_target_after_division() {
    let mut g = table();
    let card = compile(
        "Probe",
        "Mana cost: {R}\nType: Sorcery\nProbe deals 1 damage divided as you choose among up to two target creatures. Flip a coin. If you lose the flip, destroy target creature.",
        false,
    ).unwrap();
    g.create_object_from_definition(&card, A, Zone::Hand);
    let [x, y] = [0, 1].map(|_| g.create_object_from_definition(&bear(), A, Zone::Battlefield));
    g.players[0].mana_pool.add(ManaSymbol::Red, 1);
    let action = spell_action(&mut g);
    let mut q = TriggerQueue::new();
    let mut st = PriorityLoopState::new(2);
    let mut r = PriorityResponse::PriorityAction(action);
    let mut targets = [Target::Object(x), Target::Object(y)].into_iter();
    for _ in 0..12 {
        let res = apply_priority_response_with_dm(
            &mut g,
            &mut q,
            &mut st,
            &r,
            &mut Accept {
                prompts: Vec::new(),
            },
        )
        .unwrap();
        r = match res {
            GameProgress::NeedsDecisionCtx(DecisionContext::Distribute(_)) => {
                PriorityResponse::Distribution(vec![(Target::Object(x), 1)])
            }
            GameProgress::NeedsDecisionCtx(DecisionContext::Number(n)) => {
                PriorityResponse::NumberChoice(n.max)
            }
            GameProgress::NeedsDecisionCtx(DecisionContext::Targets(t)) => {
                PriorityResponse::Targets(targets.by_ref().take(t.requirements.len()).collect())
            }
            GameProgress::NeedsDecisionCtx(DecisionContext::ManaPayment(p)) => {
                PriorityResponse::ManaPaymentPlan(mana_payment::ManaPaymentResponse::Confirm {
                    plan_id: p.plan.id,
                    request_hash: p.plan.request_hash,
                })
            }
            _ => break,
        };
    }
    assert_eq!(
        g.stack.last().unwrap().targets,
        vec![Target::Object(x), Target::Object(y)]
    );
}

#[test]
fn phase_rules_birthing_ritual_private_look_always_prompts() {
    let ritual = compile(
        "Birthing Ritual",
        "Mana cost: {1}{G}\nType: Enchantment\nAt the beginning of your end step, if you control a creature, look at the top seven cards of your library. Then you may sacrifice a creature. If you do, you may put a creature card with mana value X or less from among those cards onto the battlefield, where X is 1 plus the sacrificed creature's mana value. Put the rest on the bottom of your library in a random order.",
        false,
    ).unwrap();
    for eligible in [true, false] {
        let mut g = table();
        g.create_object_from_definition(&ritual, A, Zone::Battlefield);
        g.create_object_from_definition(&bear(), A, Zone::Battlefield);
        let top = if eligible {
            bear()
        } else {
            compile("Island", "Type: Basic Land — Island", false).unwrap()
        };
        for _ in 0..7 {
            g.create_object_from_definition(&top, A, Zone::Library);
        }
        g.turn.phase = Phase::Ending;
        g.turn.step = Some(Step::End);
        let mut q = TriggerQueue::new();
        generate_and_queue_step_triggers(&mut g, &mut q);
        let mut dm = Accept {
            prompts: Vec::new(),
        };
        put_triggers_on_stack_with_dm(&mut g, &mut q, &mut dm).unwrap();
        resolve_stack_entry_with(&mut g, &mut dm)
            .unwrap()
            .expect_complete();
        assert_eq!(dm.prompts, vec![if eligible { 7 } else { 0 }]);
    }
}

#[test]
fn phase_rules_reject_unhandled_relative_target() {
    for prefix in [
        "Type: Artifact — Attraction\nVisit — ",
        "Type: Enchantment — Saga\nI — ",
        "Type: Instant\n",
    ] {
        let parse = |suffix: &str| {
            compile(
                "Target test",
                &format!("{prefix}Choose target creature that {suffix}. That creature phases out."),
                false,
            )
        };
        assert!(parse("entered the battlefield this turn").is_ok());
        assert!(parse("dealt damage to a player this turn").is_ok());
        assert!(
            parse("dealt damage to three different opponents this turn").is_err(),
            "{prefix}"
        );
    }
}

#[test]
fn phase_rules_failed_entry_goes_with_the_rest() {
    use ironsmith::{
        CardBuilder, CardId, CardType, EffectContext, GameState, PlayerId, Zone,
        decision::AutoPassDecisionMaker,
        effects::{
            EffectExecutor, PutTaggedRemainderOnLibraryBottomEffect,
            consult_helpers::LibraryBottomOrder,
        },
        snapshot::ObjectSnapshot,
        target::PlayerFilter,
    };

    let mut g = GameState::new(vec!["A".into(), "B".into()], 20);
    let a = PlayerId::from_index(0);
    let [other, rest, blocked] = ["Unseen", "Remainder", "Blocked"].map(|n| {
        g.create_object_from_card(
            &CardBuilder::new(CardId::new(), n)
                .card_types(vec![CardType::Enchantment])
                .subtypes(vec![ironsmith::types::Subtype::Aura])
                .build(),
            a,
            Zone::Library,
        )
    });
    g.object_mut(blocked).unwrap().aura_attach_filter = Some(
        ironsmith::object::AuraAttachmentFilter::from(ironsmith::target::ObjectFilter::creature())
            .into(),
    );
    let mut dm = AutoPassDecisionMaker;
    let mut ctx = EffectContext::new(other, a, &mut dm);
    let snap = |id| ObjectSnapshot::from_object(g.object(id).unwrap(), &g);
    ctx.set_tagged_objects("looked", vec![snap(blocked), snap(rest)]);
    ctx.set_tagged_objects("chosen", vec![snap(blocked)]);
    let mv = ironsmith::effects::MoveToZoneEffect::new(
        ironsmith::target::ChooseSpec::Iterated,
        Zone::Battlefield,
        false,
    );
    ironsmith::effects::ForEachTaggedEffect::new("chosen", vec![ironsmith::Effect::new(mv)])
        .execute(&mut g, &mut ctx)
        .unwrap();
    assert_eq!(g.object(blocked).unwrap().zone, Zone::Library);
    PutTaggedRemainderOnLibraryBottomEffect::new(
        "looked",
        Some("chosen".into()),
        LibraryBottomOrder::Random,
        PlayerFilter::You,
    )
    .execute(&mut g, &mut ctx)
    .unwrap();
    assert_eq!(g.player(a).unwrap().library.last(), Some(&other));
}

#[test]
fn phase_rules_cage_bottoms_all_six_collected_company_cards() {
    let mut g = table();
    let cage=compile("Grafdigger's Cage",
"Mana cost: {1}\nType: Artifact\nCreature cards in graveyards and libraries can't enter the battlefield.\nPlayers can't cast spells from graveyards or libraries.",
false).unwrap();
    let company=compile("Collected Company",
"Mana cost: {3}{G}\nType: Instant\nLook at the top six cards of your library. Put up to two creature cards with mana value 3 or less from among them onto the battlefield. Put the rest on the bottom of your library in any order.",
false).unwrap();
    g.create_object_from_definition(&cage, A, Zone::Battlefield);
    let land = compile("Forest", "Type: Basic Land — Forest", false).unwrap();
    let unseen = g.create_object_from_definition(&land, A, Zone::Library);
    for _ in 0..5 {
        g.create_object_from_definition(&land, A, Zone::Library);
    }
    let creature = g.create_object_from_definition(&bear(), A, Zone::Library);
    let spell = g.create_object_from_definition(&company, A, Zone::Stack);
    g.push_to_stack(game_state::StackEntry::new(spell, A));
    let mut dm = Accept {
        prompts: Vec::new(),
    };
    resolve_stack_entry_with(&mut g, &mut dm)
        .unwrap()
        .expect_complete();
    assert!(g.players[0].library.contains(&creature));
    assert_eq!(g.players[0].library.last(), Some(&unseen));
}
