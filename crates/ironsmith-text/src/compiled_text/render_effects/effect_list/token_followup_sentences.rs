use super::*;

fn rendered_clause(effect: &Effect) -> String {
    describe_effect(effect)
        .trim()
        .trim_end_matches('.')
        .to_string()
}

fn create_token_for_you(
    effect: &Effect,
    actor_surface_explicit: bool,
) -> Option<&crate::effects::CreateTokenEffect> {
    let create = structural_unwrap_render_wrappers(effect)
        .downcast_ref::<crate::effects::CreateTokenEffect>()?;
    (create.controller == PlayerFilter::You
        && create.controller_target.is_none()
        && create.actor_surface_explicit == actor_surface_explicit)
        .then_some(create)
}

fn describe_damage_then_create_sentence(effects: &[Effect]) -> Option<String> {
    let [damage_effect, create_effect] = effects else {
        return None;
    };
    let for_players = structural_unwrap_render_wrappers(damage_effect)
        .downcast_ref::<crate::effects::ForPlayersEffect>()?;
    if for_players.filter != PlayerFilter::Opponent
        || for_players.starting_with_controller
        || for_players.stop_after_first_happened
    {
        return None;
    }
    let [inner] = for_players.effects.as_slice() else {
        return None;
    };
    let damage = structural_unwrap_render_wrappers(inner)
        .downcast_ref::<crate::effects::DealDamageEffect>()?;
    if !matches!(
        damage.target.base(),
        ChooseSpec::Player(PlayerFilter::IteratedPlayer)
    ) {
        return None;
    }
    let create = create_token_for_you(create_effect, false)?;
    if create.count.unhinted() != &Value::Fixed(1) {
        return None;
    }
    Some(format!(
        "{}. {}",
        rendered_clause(damage_effect),
        rendered_clause(create_effect)
    ))
}

fn describe_sacrifice_then_create_for_result_sentence(effects: &[Effect]) -> Option<String> {
    let [producer_effect, create_effect] = effects else {
        return None;
    };
    let producer = producer_effect.downcast_ref::<crate::effects::WithIdEffect>()?;
    let for_players = structural_unwrap_render_wrappers(&producer.effect)
        .downcast_ref::<crate::effects::ForPlayersEffect>()?;
    if for_players.filter != PlayerFilter::Opponent
        || for_players.starting_with_controller
        || for_players.stop_after_first_happened
        || !for_players.effects.iter().any(|effect| {
            structural_unwrap_render_wrappers(effect)
                .downcast_ref::<ironsmith_core::SacrificePlayerEffect>()
                .is_some_and(|sacrifice| sacrifice.player == PlayerFilter::IteratedPlayer)
        })
    {
        return None;
    }
    let create = create_token_for_you(create_effect, false)?;
    let Value::PriorEffectMetric { effect_id, query } = create.count.unhinted() else {
        return None;
    };
    if *effect_id != producer.id
        || query.source != ironsmith_core::EffectMetricSource::AffectedObjects
        || query.metric != ironsmith_core::EffectMetric::Count
        || query.action != Some(ironsmith_core::PriorEffectAction::Sacrificed)
        || !query.filter.as_ref().is_some_and(|filter| {
            filter.card_types == [CardType::Creature] && filter.zone == Some(Zone::Battlefield)
        })
    {
        return None;
    }

    Some(format!(
        "{}. {}",
        rendered_clause(producer_effect),
        rendered_clause(create_effect)
    ))
}

pub(in crate::compiled_text) fn describe_quantified_created_tokens_goaded_forever(
    effects: &[Effect],
) -> Option<String> {
    let [producer, consumer] = effects else {
        return None;
    };
    let players = structural_unwrap_render_wrappers(producer)
        .downcast_ref::<crate::effects::ForPlayersEffect>()?;
    if players.stop_after_first_happened {
        return None;
    }
    let [created] = players.effects.as_slice() else {
        return None;
    };
    let tagged = created.downcast_ref::<crate::effects::TaggedEffect>()?;
    let create = tagged
        .effect
        .downcast_ref::<crate::effects::CreateTokenEffect>()?;
    let goad =
        structural_unwrap_render_wrappers(consumer).downcast_ref::<crate::effects::GoadEffect>()?;
    if create.controller != PlayerFilter::IteratedPlayer
        || create.controller_target.is_some()
        || !choose_spec_references_exact_tag(&goad.target, &tagged.tag)
    {
        return None;
    }
    // "The tokens are goaded for as long as this Saga remains on the
    // battlefield." (The War Games): the same follow-up with a
    // source-lifetime duration.
    let duration = match &goad.duration {
        Until::Forever => "for the rest of the game".to_string(),
        duration @ Until::ForAsLongAs(
            ironsmith_core::ContinuousDurationPredicate::ObjectOnBattlefield(
                ironsmith_core::ContinuousDurationObject::Source,
            ),
        ) => describe_until(duration),
        _ => return None,
    };
    Some(format!(
        "{}. The tokens are goaded {duration}",
        rendered_clause(producer)
    ))
}

/// "If you do, create a token that's a copy of that creature. If you didn't
/// create a token this way, create a 1/1 green Insect creature token."
/// (Springheart Nantuko): a fallback gated on the gated creation's own result,
/// not on the original optional payment.
pub(in crate::compiled_text) fn describe_gated_creation_this_way_fallback(
    effects: &[Effect],
) -> Option<String> {
    let (fallback, rest) = effects.split_last()?;
    let (gate, _) = rest.split_last()?;
    let fallback = fallback.downcast_ref::<crate::effects::IfEffect>()?;
    let gate_with_id = gate.downcast_ref::<crate::effects::WithIdEffect>()?;
    let gate_if = gate_with_id
        .effect
        .downcast_ref::<crate::effects::IfEffect>()?;
    if fallback.condition != gate_with_id.id
        || fallback.predicate != crate::effect::EffectPredicate::DidNotHappen
        || !fallback.else_.is_empty()
        || gate_if.predicate != crate::effect::EffectPredicate::Happened
        || !gate_if.else_.is_empty()
    {
        return None;
    }
    let [created] = gate_if.then.as_slice() else {
        return None;
    };
    let created = structural_unwrap_render_wrappers(created);
    if created
        .downcast_ref::<crate::effects::CreateTokenCopyEffect>()
        .is_none()
        && created
            .downcast_ref::<crate::effects::CreateTokenEffect>()
            .is_none()
    {
        return None;
    }
    let prefix = describe_effect_list(rest);
    let prefix = prefix.trim().trim_end_matches('.');
    let body = describe_effect_list(&fallback.then);
    let body = body.trim().trim_end_matches('.');
    // "Flip a coin. If you win the flip, create ... If you lose the flip,
    // ..." (Bottle of Suleiman, Wirefly Hive): a creation gated on a coin
    // flip fails exactly when the flip is lost.
    let gated_on_flip = rest.iter().any(|effect| {
        effect
            .downcast_ref::<crate::effects::WithIdEffect>()
            .is_some_and(|flip| {
                flip.id == gate_if.condition
                    && flip
                        .effect
                        .downcast_ref::<crate::effects::FlipCoinEffect>()
                        .is_some()
            })
    });
    let otherwise = if gated_on_flip {
        "If you lose the flip"
    } else {
        "If you didn't create a token this way"
    };
    Some(format!("{prefix}. {otherwise}, {}", lowercase_first(body)))
}

pub(in crate::compiled_text) fn describe_token_followup_sentence_surface(
    effects: &[Effect],
) -> Option<String> {
    if let [only] = effects
        && let Some(sequence) = only.downcast_ref::<crate::effects::SequenceEffect>()
        && sequence.surface == ironsmith_core::SequenceSurface::Coordinated
        && let [draw, loss, creation] = sequence.effects.as_slice()
        && create_token_for_you(creation, true).is_some()
        && let Some(draw) = draw.downcast_ref::<crate::effects::DrawCardsEffect>()
        && draw.player == PlayerFilter::You
        && let Some(loss) = loss.downcast_ref::<crate::effects::LoseLifeEffect>()
        && loss.player == ChooseSpec::Player(PlayerFilter::You)
        && let Value::Fixed(amount) = loss.amount
    {
        let creation = lowercase_first(&rendered_clause(creation));
        let action = creation.strip_prefix("you ").unwrap_or(&creation);
        return Some(format!(
            "You draw {}, lose {amount} life, then {action}",
            describe_card_count(&draw.count)
        ));
    }

    describe_quantified_created_tokens_goaded_forever(effects)
        .or_else(|| describe_damage_then_create_sentence(effects))
        .or_else(|| describe_sacrifice_then_create_for_result_sentence(effects))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blood(actor_surface_explicit: bool) -> Effect {
        let mut create = crate::effects::CreateTokenEffect::new(
            crate::cards::tokens::blood_token_definition(),
            1,
            PlayerFilter::You,
        );
        create.actor_surface_explicit = actor_surface_explicit;
        Effect::new(create)
    }

    #[test]
    fn draw_lose_create_requires_one_explicit_controller_subject() {
        let effects = vec![Effect::new(crate::effects::SequenceEffect::coordinated(
            vec![
                Effect::new(crate::effects::DrawCardsEffect::you(2)),
                Effect::new(crate::effects::LoseLifeEffect {
                    amount: Value::Fixed(2),
                    player: ChooseSpec::Player(PlayerFilter::You),
                }),
                blood(true),
            ],
        ))];
        assert_eq!(
            describe_token_followup_sentence_surface(&effects).as_deref(),
            Some("You draw two cards, lose 2 life, then create a Blood token")
        );

        let mut wrong_actor = effects;
        wrong_actor[0] = Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            Effect::new(crate::effects::DrawCardsEffect::you(2)),
            Effect::new(crate::effects::LoseLifeEffect {
                amount: Value::Fixed(2),
                player: ChooseSpec::Player(PlayerFilter::Opponent),
            }),
            blood(true),
        ]));
        assert!(describe_token_followup_sentence_surface(&wrong_actor).is_none());
    }

    #[test]
    fn damage_and_sacrifice_followups_require_the_same_quantified_actor_and_result_id() {
        let damage = Effect::for_players(
            PlayerFilter::Opponent,
            vec![Effect::deal_damage(
                1,
                ChooseSpec::Player(PlayerFilter::IteratedPlayer),
            )],
        );
        assert!(
            describe_token_followup_sentence_surface(&[damage.clone(), blood(false)]).is_some()
        );
        let wrong_recipient = Effect::for_players(
            PlayerFilter::Opponent,
            vec![Effect::deal_damage(
                1,
                ChooseSpec::Player(PlayerFilter::You),
            )],
        );
        assert!(
            describe_token_followup_sentence_surface(&[wrong_recipient, blood(false)]).is_none()
        );

        let mut creature = ObjectFilter::creature().in_zone(Zone::Battlefield);
        creature.controller = Some(PlayerFilter::IteratedPlayer);
        let producer = Effect::with_id(
            7,
            Effect::for_players(
                PlayerFilter::Opponent,
                vec![Effect::new(ironsmith_core::SacrificePlayerEffect::new(
                    creature.clone(),
                    1,
                    PlayerFilter::IteratedPlayer,
                ))],
            ),
        );
        let result_count = |effect_id| Value::PriorEffectMetric {
            effect_id: crate::effect::EffectId(effect_id),
            query: ironsmith_core::PriorEffectMetricQuery::new(
                ironsmith_core::EffectMetricSource::AffectedObjects,
                ironsmith_core::EffectMetric::Count,
            )
            .with_filter(ObjectFilter::creature().in_zone(Zone::Battlefield))
            .with_action(ironsmith_core::PriorEffectAction::Sacrificed),
        };
        let food = |effect_id| {
            Effect::new(crate::effects::CreateTokenEffect::new(
                crate::cards::tokens::food_token_definition(),
                result_count(effect_id),
                PlayerFilter::You,
            ))
        };
        assert!(describe_token_followup_sentence_surface(&[producer.clone(), food(7)]).is_some());
        assert!(describe_token_followup_sentence_surface(&[producer, food(8)]).is_none());
    }
}
