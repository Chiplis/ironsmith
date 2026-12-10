use super::*;

struct SyntheticTargetIdentity<'a> {
    target: &'a ChooseSpec,
    tag: Option<&'a TagKey>,
}

fn object_ref_references_identity(
    object_ref: &crate::target::ObjectRef,
    identity: &SyntheticTargetIdentity<'_>,
) -> bool {
    matches!(
        (object_ref, identity.tag),
        (crate::target::ObjectRef::Tagged(found), Some(expected)) if found == expected
    )
}

fn player_filter_references_identity(
    player: &PlayerFilter,
    identity: &SyntheticTargetIdentity<'_>,
) -> bool {
    if let Some(target_player) = choose_spec_player_filter(identity.target) {
        if target_player == *player {
            return true;
        }
        if let (PlayerFilter::Target(target_base), PlayerFilter::AliasedTarget(candidate_base)) =
            (&target_player, player)
            && target_base == candidate_base
        {
            return true;
        }
    }

    match player {
        PlayerFilter::TaggedPlayer(found) => identity.tag.is_some_and(|tag| found == tag),
        PlayerFilter::QuantityGreaterThanPlayer { base, other, .. } => {
            player_filter_references_identity(base, identity)
                || player_filter_references_identity(other, identity)
        }
        PlayerFilter::Target(inner)
        | PlayerFilter::AliasedTarget(inner)
        | PlayerFilter::CardsInHandAtLeastMoreThanYou { base: inner, .. }
        | PlayerFilter::HasMoreLifeThanYou { base: inner }
        | PlayerFilter::MostLifeTiedAmong { base: inner }
        | PlayerFilter::LostLifeThisTurn { base: inner }
        | PlayerFilter::OpponentOf(inner)
        | PlayerFilter::PlayerToLeftOf(inner)
        | PlayerFilter::MaxSpeed { base: inner, .. } => {
            player_filter_references_identity(inner, identity)
        }
        PlayerFilter::OpponentWithMoreControlledObjectsThan { player, filter, .. } => {
            player_filter_references_identity(player, identity)
                || object_filter_references_identity(filter, identity)
        }
        PlayerFilter::WithMatchingAttachments { base, filter } => {
            player_filter_references_identity(base, identity)
                || object_filter_references_identity(filter, identity)
        }
        PlayerFilter::ControlsMost { filter } | PlayerFilter::ControlsFewestTied { filter } | PlayerFilter::OwnsMatchingObject { filter } | PlayerFilter::ControlsMatchingObject { filter } => {
            object_filter_references_identity(filter, identity)
        }
        PlayerFilter::Excluding { base, excluded } => {
            player_filter_references_identity(base, identity)
                || player_filter_references_identity(excluded, identity)
        }
        PlayerFilter::ControllerOf(object_ref)
        | PlayerFilter::OwnerOf(object_ref)
        | PlayerFilter::AliasedOwnerOf(object_ref)
        | PlayerFilter::AliasedControllerOf(object_ref) => {
            object_ref_references_identity(object_ref, identity)
        }
        _ => false,
    }
}

fn object_filter_references_identity(
    filter: &ObjectFilter,
    identity: &SyntheticTargetIdentity<'_>,
) -> bool {
    identity.tag.is_some_and(|tag| {
        filter
            .tagged_constraints
            .iter()
            .any(|constraint| constraint.tag == *tag)
    }) || (identity.tag.is_none()
        && matches!(identity.target.base(), ChooseSpec::Object(_))
        // An untagged object declaration is read back through the implicit
        // "it" reference ("Up to one target creature an opponent controls
        // attacks Gideon ...", Gideon, Battle-Forged).
        && filter.tagged_constraints.iter().any(|constraint| {
            constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                && constraint.tag.as_str() == "__it__"
        }))
        || filter
        .controller
        .as_ref()
        .is_some_and(|player| player_filter_references_identity(player, identity))
        || filter
            .owner
            .as_ref()
            .is_some_and(|player| player_filter_references_identity(player, identity))
        || filter
            .targets_player
            .as_ref()
            .is_some_and(|player| player_filter_references_identity(player, identity))
        || filter
            .targets_only_player
            .as_ref()
            .is_some_and(|player| player_filter_references_identity(player, identity))
        || filter
            .attached_to_player
            .as_ref()
            .is_some_and(|player| player_filter_references_identity(player, identity))
        || filter
            .entered_battlefield_controller
            .as_ref()
            .is_some_and(|player| player_filter_references_identity(player, identity))
        || filter
            .counters_put_on_this_turn
            .as_ref()
            .is_some_and(|constraint| {
                player_filter_references_identity(&constraint.source_controller, identity)
            })
        || filter
            .attached_to_object
            .as_deref()
            .is_some_and(|object| object_filter_references_identity(object, identity))
        || filter
            .any_of
            .iter()
            .any(|candidate| object_filter_references_identity(candidate, identity))
}

fn choose_spec_references_identity(
    spec: &ChooseSpec,
    identity: &SyntheticTargetIdentity<'_>,
) -> bool {
    if target_specs_select_same_objects(spec, identity.target) {
        return true;
    }

    match spec {
        ChooseSpec::SurfaceHinted { spec, .. }
        | ChooseSpec::Target(spec)
        | ChooseSpec::WithCount(spec, _) => choose_spec_references_identity(spec, identity),
        ChooseSpec::WithCountValue(spec, _, count) => {
            choose_spec_references_identity(spec, identity)
                || value_references_identity(count, identity)
        }
        ChooseSpec::Tagged(found) => identity.tag.is_some_and(|tag| found == tag),
        ChooseSpec::Object(filter) | ChooseSpec::All(filter) => {
            object_filter_references_identity(filter, identity)
        }
        ChooseSpec::ObjectOrPlayer(filter, player) => {
            object_filter_references_identity(filter, identity)
                || player_filter_references_identity(player, identity)
        }
        ChooseSpec::Player(player)
        | ChooseSpec::EachPlayer(player)
        | ChooseSpec::PlayerOrPlaneswalker(player) => {
            player_filter_references_identity(player, identity)
        }
        _ => false,
    }
}

fn value_references_identity(value: &Value, identity: &SyntheticTargetIdentity<'_>) -> bool {
    match value.unhinted() {
        Value::DamageHistory(query) => {
            query
                .reference_specs()
                .any(|spec| choose_spec_references_identity(spec, identity))
                || query
                    .object_filters()
                    .any(|filter| object_filter_references_identity(filter, identity))
                || query
                    .player_filter()
                    .is_some_and(|player| player_filter_references_identity(player, identity))
        }

        Value::Add(left, right) | Value::Min(left, right) => {
            value_references_identity(left, identity) || value_references_identity(right, identity)
        }
        Value::Scaled(value, _)
        | Value::DividedRoundedDown(value, _)
        | Value::HalfRoundedDown(value) => value_references_identity(value, identity),
        Value::PowerOf(spec)
        | Value::ToughnessOf(spec)
        | Value::ManaValueOf(spec)
        | Value::CommanderCastCountOf(spec)
        | Value::CountersOn(spec, _) => choose_spec_references_identity(spec, identity),
        Value::ManaSymbolsInManaCostOf { spec, .. } => {
            choose_spec_references_identity(spec, identity)
        }
        Value::Count(filter)
        | Value::CountScaled(filter, _)
        | Value::GreatestCount(filter)
        | Value::LeastCount(filter)
        | Value::GreatestSharedCreatureTypeCount(filter)
        | Value::TotalPower(filter)
        | Value::TotalToughness(filter)
        | Value::TotalManaValue(filter)
        | Value::GreatestPower(filter)
        | Value::GreatestToughness(filter)
        | Value::GreatestManaValue(filter)
        | Value::LeastPower(filter)
        | Value::LeastToughness(filter)
        | Value::LeastManaValue(filter)
        | Value::BasicLandTypesAmong(filter)
        | Value::CreatureTypesAmong(filter)
        | Value::SubtypesAmong { filter, .. }
        | Value::PermanentTypesAmong(filter)
        | Value::CardTypesAmong(filter)
        | Value::ColorsAmong(filter)
        | Value::DistinctNames(filter)
        | Value::DistinctManaValues(filter)
        | Value::DistinctManaCosts(filter)
        | Value::DistinctPowers(filter) => object_filter_references_identity(filter, identity),
        Value::StaticAbilitiesAmong { filter, .. } => {
            object_filter_references_identity(filter, identity)
        }
        Value::CountPlayers(player)
        | Value::CountPlayersWithCardsInHandAtLeast(player, _)
        | Value::CountPlayersWithCardsInLibraryAtMost(player, _)
        | Value::CountPlayersWithCardsInGraveyardAtLeast(player, _)
        | Value::CountPlayersWithPoisonCountersAtLeast(player, _)
        | Value::PartySize(player)
        | Value::LifeTotal(player)
        | Value::MaximumLifeTotal(player) | Value::MinimumLifeTotal(player)
        | Value::CountPlayersBelowHalfStartingLifeTotal(player)
        | Value::LifeTotalAsTurnBegan(player)
        | Value::LifeTotalDifference(player)
        | Value::UnspentMana(player)
        | Value::Speed(player)
        | Value::StartingLifeTotal(player)
        | Value::StartingDeckSize(player)
        | Value::HalfLifeTotalRoundedUp(player)
        | Value::HalfLifeTotalRoundedDown(player)
        | Value::HalfStartingLifeTotalRoundedUp(player)
        | Value::HalfStartingLifeTotalRoundedDown(player)
        | Value::CardsInHand(player)
        | Value::CardsInLibrary(player)
        | Value::DevotionToChosenColor(player)
        | Value::LifeGainedThisTurn(player)
        | Value::LifeLostThisTurn(player)
        | Value::CardsDiscardedThisTurn(player)
        | Value::AttractionsVisitedThisTurn(player)
        | Value::DamageDealtToPlayersThisTurn(player)
        | Value::NoncombatDamageDealtToPlayersThisTurn(player)
        | Value::MaxCardsDrawnThisTurn(player)
        | Value::MaxDiceRolledThisTurn(player)
        | Value::LandsEnteredBattlefieldThisTurn(player)
        | Value::MaxCardsInHand(player)
        | Value::MaxSpeed(player)
        | Value::CardsInGraveyard(player)
        | Value::SpellsCastThisTurn(player)
        | Value::SpellsCastBeforeThisTurn(player)
        | Value::CommanderCastCount(player)
        | Value::CommandersCastFromCommandZoneBy(player)
        | Value::CardTypesInGraveyard(player) => {
            player_filter_references_identity(player, identity)
        }
        Value::NoncombatDamageDealtBySourcesControlledThisTurn { player, .. }
        | Value::Devotion { player, .. }
        | Value::DevotionToColors { player, .. } => player_filter_references_identity(player, identity),
        Value::SpellsCastThisTurnMatching { player, filter, .. }
        | Value::TotalManaValueOfSpellsCastThisTurnMatching { player, filter, .. } => {
            player_filter_references_identity(player, identity)
                || object_filter_references_identity(filter, identity)
        }
        _ => false,
    }
}

fn restriction_references_identity(
    restriction: &crate::effect::Restriction,
    identity: &SyntheticTargetIdentity<'_>,
) -> bool {
    use crate::effect::Restriction;

    match restriction {
        Restriction::MoveBetweenZones { .. } => false,
        Restriction::CastOrActivatePayments { player, sacrifice, .. } => player_filter_references_identity(player, identity)
            || sacrifice.as_ref().is_some_and(|filter| object_filter_references_identity(filter, identity)),
        Restriction::AdditionalLandPlays(player, _)
        | Restriction::NoMaximumHandSize(player)
        | Restriction::ReduceMaximumHandSize(player, _)
        | Restriction::DrawFromBottom(player)
        | Restriction::ActivateAbilities(player)
        | Restriction::GainLife(player)
        | Restriction::SearchLibraries(player)
        | Restriction::SearchOwnLibraryFromOwnEffects(player)
        | Restriction::CastSpellsOnlyAsSorcery(player)
        | Restriction::ActivateNonManaAbilities(player)
        | Restriction::ActivateNonManaNonLoyaltyAbilities(player)
        | Restriction::DamageAsThoughInfect(player)
        | Restriction::DrawCards(player)
        | Restriction::DrawExtraCards(player)
        | Restriction::PoisonCounters(player)
        | Restriction::GetCounters(player)
        | Restriction::RadiationGainsLife(player)
        | Restriction::LoseLife(player)
        | Restriction::DamageCauseLifeLoss(player)
        | Restriction::DamageReduceLifeBelowOne(player)
        | Restriction::DamageReduceLifeBelow { player, .. }
        | Restriction::ChangeLifeTotal(player)
        | Restriction::LoseGame(player)
        | Restriction::LoseGameForZeroLife(player)
        | Restriction::WinGame(player)
        | Restriction::BecomeMonarch(player)
        | Restriction::VentureMoreThanOnceEachTurn(player)
        | Restriction::BlockWithMoreThan { player, .. }
        | Restriction::LoseUnspentMana(player, _)
        | Restriction::BeTargetedPlayer(player) => {
            player_filter_references_identity(player, identity)
        }
        Restriction::PlayLandsMatching(player, filter)
        | Restriction::CastSpellsMatching(player, filter)
        | Restriction::CastMoreThanOneSpellEachTurn(player, filter)
        | Restriction::CastMoreThanNSpellsEachTurn {
            player,
            spells: filter,
            ..
        } => {
            player_filter_references_identity(player, identity)
                || object_filter_references_identity(filter, identity)
        }
        Restriction::AttackPlayerOrPlaneswalkersControlledBy { attackers, player }
        | Restriction::AttackPlayerOrPermanentsControlledBy { attackers, player }
        | Restriction::AttackPlayer { attackers, player }
        | Restriction::MustAttackPlayer { attackers, player }
        | Restriction::GainControl(attackers, player) => {
            object_filter_references_identity(attackers, identity)
                || player_filter_references_identity(player, identity)
        }
        Restriction::ObjectRule { objects, rule } => {
            object_filter_references_identity(objects, identity)
                || matches!(
                    rule,
                    ironsmith_core::ObjectRule::FaceDownVisibleTo(player)
                        if player_filter_references_identity(player, identity)
                )
        }
        Restriction::BeTargetedPlayerFrom(player, source)
        | Restriction::PlayerHexproofFrom(player, source) => {
            player_filter_references_identity(player, identity)
                || object_filter_references_identity(source, identity)
        }
        Restriction::BlockSpecificAttacker { blockers, attacker }
        | Restriction::MustBlockSpecificAttacker { blockers, attacker }
        | Restriction::MustBeBlockedBy { blockers, attacker }
        | Restriction::BeCounteredFrom(blockers, attacker)
        | Restriction::BeTargetedFrom(blockers, attacker)
        | Restriction::BeTargetedByRequirementsLimitedTo(blockers, attacker)
        | Restriction::BeAttachedBy(blockers, attacker)
        | Restriction::BeAttachedByNew(blockers, attacker)
        | Restriction::AttackPermanents {
            attackers: blockers,
            permanents: attacker,
        }
        | Restriction::MustAttackPermanents {
            attackers: blockers,
            permanents: attacker,
        } => {
            object_filter_references_identity(blockers, identity)
                || object_filter_references_identity(attacker, identity)
        }
        Restriction::DiscardByCause { player, cause } => {
            player_filter_references_identity(player, identity)
                || cause
                    .source_filter
                    .as_ref()
                    .is_some_and(|source| object_filter_references_identity(source, identity))
        }
        Restriction::BeSacrificedByCause { filter, cause }
        | Restriction::BeExiledByCause { filter, cause } => {
            object_filter_references_identity(filter, identity)
                || cause
                    .source_filter
                    .as_ref()
                    .is_some_and(|source| object_filter_references_identity(source, identity))
        }
        Restriction::ActivateLoyaltyAbilitiesOf(filter)
        | Restriction::ActivateKeywordAbilitiesOf { filter, .. }
        | Restriction::ActivateAbilitiesOf(filter)
        | Restriction::ActivateTapAbilitiesOf(filter)
        | Restriction::ActivateNonManaAbilitiesOf(filter)
        | Restriction::Attack(filter)
        | Restriction::AttackAlone(filter)
        | Restriction::AttackOnlyAlone(filter)
        | Restriction::AttackOnlyNearestOpponentInChosenDirection { attackers: filter }
        | Restriction::Block(filter)
        | Restriction::MustBeBlocked(filter)
        | Restriction::MustBeBlockedByAtLeast {
            attacker: filter, ..
        }
        | Restriction::MustAttack(filter)
        | Restriction::MustBlock(filter)
        | Restriction::BlockAlone(filter)
        | Restriction::Untap(filter)
        | Restriction::BecomeUntapped(filter)
        | Restriction::AttackBlockOrCrew(filter)
        | Restriction::BeBlocked(filter)
        | Restriction::BeDestroyed(filter)
        | Restriction::BeRegenerated(filter)
        | Restriction::BeSacrificed(filter)
        | Restriction::BecomeSuspected(filter)
        | Restriction::MaximumBlockers { filter, .. }
        | Restriction::HaveCountersPlaced(filter)
        | Restriction::HaveCounterTypePlaced(filter, _)
        | Restriction::HaveCounterTypeRemoved(filter, _)
        | Restriction::DamageSourcesAreColorless(filter)
        | Restriction::BeTargeted(filter)
        | Restriction::BeCountered(filter)
        | Restriction::TurnFaceUp(filter)
        | Restriction::Transform(filter)
        | Restriction::PhaseOut(filter)
        | Restriction::PhaseIn(filter)
        | Restriction::EnterBattlefield(filter)
        | Restriction::AttackOrBlock(filter)
        | Restriction::AttackOrBlockAlone(filter) => {
            object_filter_references_identity(filter, identity)
        }
        Restriction::PreventDamageFrom { sources, .. }
        | Restriction::PreventDamageTo { recipients: sources, .. } => {
            object_filter_references_identity(sources, identity)
        }
        Restriction::PreventDamageFromTo {
            sources,
            recipients,
            ..
        } => {
            object_filter_references_identity(sources, identity)
                || object_filter_references_identity(recipients, identity)
        }
        Restriction::AttackTax(rule) => object_filter_references_identity(&rule.attackers, identity),
        Restriction::SetSchemesInMotion
        | Restriction::PreventDamage
        | Restriction::PreventCombatDamage
        | Restriction::AllDamageAsThoughWither
        | Restriction::AttackYouUnlessControllerPaysPerAttacker(..) => false,
    }
}

fn effect_references_identity(effect: &Effect, identity: &SyntheticTargetIdentity<'_>) -> bool {
    let effect = structural_unwrap_render_wrappers(effect);

    if rendered_action_target(effect)
        .is_some_and(|spec| choose_spec_references_identity(spec, identity))
    {
        return true;
    }
    if let Some(apply) = effect.downcast_ref::<crate::effects::ApplyContinuousEffect>()
        && matches!(
            &apply.target,
            crate::continuous::EffectTarget::Filter(filter)
                if object_filter_references_identity(filter, identity)
        )
    {
        return true;
    }
    if let Some(gain) = effect.downcast_ref::<crate::effects::GainLifeEffect>() {
        return value_references_identity(&gain.amount, identity)
            || choose_spec_references_identity(&gain.player, identity);
    }
    if let Some(draw) = effect.downcast_ref::<crate::effects::DrawCardsEffect>() {
        return value_references_identity(&draw.count, identity)
            || player_filter_references_identity(&draw.player, identity);
    }
    // "up to one target player's life total becomes half their starting life
    // total" (Torgaar): the declared player is the life-total change's player.
    if let Some(set_life) = effect.downcast_ref::<crate::effects::SetLifeTotalEffect>() {
        // An optional single declaration ("up to one target player") wraps
        // the target in a count, which the generic player-filter matcher
        // does not unwrap; the aliased life-total player names it.
        if let PlayerFilter::AliasedTarget(aliased) = &set_life.player
            && identity.target.is_target()
            && matches!(identity.target.base(), ChooseSpec::Player(declared) if declared == aliased.as_ref())
        {
            return true;
        }
        return value_references_identity(&set_life.amount, identity)
            || player_filter_references_identity(&set_life.player, identity);
    }
    if let Some(damage) = effect.downcast_ref::<crate::effects::DealDamageEffect>() {
        return value_references_identity(&damage.amount, identity)
            || choose_spec_references_identity(&damage.target, identity);
    }
    if let Some(move_to_zone) = effect.downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move) {
        return choose_spec_references_identity(&move_to_zone.target, identity);
    }
    if let Some(exile) = effect.downcast_ref::<crate::effects::ExileEffect>() {
        return choose_spec_references_identity(&exile.spec, identity);
    }
    if let Some(retarget) = effect.downcast_ref::<crate::effects::RetargetStackObjectEffect>() {
        return choose_spec_references_identity(&retarget.target, identity);
    }
    if let Some(attach) = effect.downcast_ref::<crate::effects::AttachObjectsEffect>() {
        return choose_spec_references_identity(&attach.objects, identity)
            || choose_spec_references_identity(&attach.target, identity);
    }
    if let Some(fight) = effect.downcast_ref::<crate::effects::FightEffect>() {
        return choose_spec_references_identity(&fight.creature1, identity)
            || choose_spec_references_identity(&fight.creature2, identity);
    }
    if let Some(damage) = effect.downcast_ref::<crate::effects::DealDamageBySourcesEffect>() {
        return damage
            .sources
            .iter()
            .chain(&damage.source_declarations)
            .any(|spec| choose_spec_references_identity(spec, identity))
            || choose_spec_references_identity(&damage.target, identity)
            || value_references_identity(&damage.amount, identity);
    }
    if let Some(execute) = effect.downcast_ref::<crate::effects::ExecuteWithSourceEffect>() {
        return choose_spec_references_identity(&execute.source, identity)
            || effect_references_identity(&execute.effect, identity);
    }
    if let Some(cast) = effect
        .downcast_ref::<crate::effects::CastTaggedEffect>()
        .filter(|permission| permission.alternative_cost.is_none())
    {
        return identity.tag.is_some_and(|tag| cast.tag == *tag)
            || player_filter_references_identity(&cast.player, identity);
    }
    if let Some(exile_top) = effect.downcast_ref::<crate::effects::ExileTopOfLibraryEffect>() {
        return value_references_identity(&exile_top.count, identity)
            || player_filter_references_identity(&exile_top.player, identity);
    }
    if let Some(create) = effect.downcast_ref::<crate::effects::CreateTokenEffect>() {
        return value_references_identity(&create.count, identity)
            || player_filter_references_identity(&create.controller, identity);
    }
    if let Some(grant) = effect
        .downcast_ref::<crate::effects::GrantPlayTaggedEffect>()
        .filter(|permission| permission.alternative_cost.is_none())
    {
        return identity.tag.is_some_and(|tag| grant.tag == *tag)
            || player_filter_references_identity(&grant.player, identity);
    }
    if let Some(choose) = effect.downcast_ref::<crate::effects::ChooseObjectsEffect>() {
        return object_filter_references_identity(&choose.filter, identity)
            || player_filter_references_identity(&choose.chooser, identity);
    }
    if let Some(prevent) = effect.downcast_ref::<crate::effects::PreventNextTimeDamageEffect>() {
        let source_references = matches!(
            &prevent.source,
            crate::effects::PreventNextTimeDamageSource::Target(spec)
                if choose_spec_references_identity(spec, identity)
        ) || matches!(
            &prevent.source,
            crate::effects::PreventNextTimeDamageSource::ChoiceMatching(filter)
                | crate::effects::PreventNextTimeDamageSource::Filter(filter)
                if object_filter_references_identity(filter, identity)
        );
        let target_references = matches!(
            &prevent.target,
            crate::effects::PreventNextTimeDamageTarget::Target(spec)
                if choose_spec_references_identity(spec, identity)
        );
        if source_references || target_references {
            return true;
        }
    }
    if let Some(cant) = effect.downcast_ref::<crate::effects::CantEffect>() {
        let start_references = matches!(
            &cant.start,
            crate::effect::RestrictionStart::NextTurn(player)
                if player_filter_references_identity(player, identity)
        );
        if start_references || restriction_references_identity(&cant.restriction, identity) {
            return true;
        }
    }

    let mut child_references = false;
    effect.visit_child_effects(&mut |child| {
        child_references |= effect_references_identity(child, identity);
    });
    child_references
}

fn synthetic_target_identity<'a>(effect: &'a Effect) -> Option<SyntheticTargetIdentity<'a>> {
    // A noted-name capture is an authored semantic action, even though its
    // runtime implementation reuses a target-only snapshot producer.
    if wrapped_effect_tag(effect).is_some_and(|tag| tag.as_str() == "__noted_card_name__") {
        return None;
    }
    let target_only = structural_unwrap_render_wrappers(effect)
        .downcast_ref::<crate::effects::TargetOnlyEffect>()?;
    let count = target_only.target.count();
    if target_only.explicit_declaration
        || target_only.chooser.is_some()
        || !target_only.target.is_target()
        || count.max != Some(1)
        || count.dynamic_x
        || count.random
    {
        return None;
    }
    Some(SyntheticTargetIdentity {
        target: &target_only.target,
        tag: wrapped_effect_tag(effect),
    })
}

/// The single search consumer of a declared target player whose owner is the
/// anaphoric alias of that declaration, re-pointed at the declaration itself.
fn declared_player_search_consumer(
    consumer: &Effect,
    identity: &SyntheticTargetIdentity<'_>,
) -> Option<Effect> {
    let ChooseSpec::Player(declared) = identity.target.base() else {
        return None;
    };
    if !identity.target.is_target() {
        return None;
    }
    let choose = consumer.downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    if !choose.is_search
        || choose.filter.owner.as_ref()
            != Some(&PlayerFilter::AliasedTarget(Box::new(declared.clone())))
    {
        return None;
    }
    let mut declared_choose = choose.clone();
    declared_choose.filter.owner = Some(PlayerFilter::Target(Box::new(declared.clone())));
    Some(Effect::new(declared_choose))
}

fn single_synthetic_target_consumer(
    effects: &[Effect],
) -> Option<(usize, SyntheticTargetIdentity<'_>, usize)> {
    let target_entries = effects
        .iter()
        .enumerate()
        .filter_map(|(index, effect)| {
            structural_unwrap_render_wrappers(effect)
                .downcast_ref::<crate::effects::TargetOnlyEffect>()
                .map(|target| (index, effect, target))
        })
        .collect::<Vec<_>>();
    let [(target_index, target_effect, _)] = target_entries.as_slice() else {
        return None;
    };
    let identity = synthetic_target_identity(target_effect)?;
    let consumers_of = |identity: &SyntheticTargetIdentity<'_>| {
        effects
            .iter()
            .enumerate()
            .filter(|(index, effect)| {
                *index != *target_index && effect_references_identity(effect, identity)
            })
            .map(|(index, _)| index)
            .collect::<Vec<_>>()
    };
    let mut consumers = consumers_of(&identity);
    // "Up to one target creature an opponent controls attacks Gideon ..."
    // (Gideon, Battle-Forged): a tagged declaration whose only reader is the
    // implicit "it" anaphor is read back as an untagged declaration.
    let identity = if consumers.is_empty() && identity.tag.is_some() {
        let untagged = SyntheticTargetIdentity { target: identity.target, tag: None };
        consumers = consumers_of(&untagged);
        untagged
    } else {
        identity
    };
    let [consumer_index] = consumers.as_slice() else {
        return None;
    };
    (*target_index < *consumer_index).then_some((*target_index, identity, *consumer_index))
}

fn sole_synthetic_target_entry(
    effects: &[Effect],
) -> Option<(usize, &Effect, SyntheticTargetIdentity<'_>)> {
    let entries = effects
        .iter()
        .enumerate()
        .filter_map(|(index, effect)| {
            structural_unwrap_render_wrappers(effect)
                .downcast_ref::<crate::effects::TargetOnlyEffect>()
                .map(|_| (index, effect))
        })
        .collect::<Vec<_>>();
    let [(target_index, target_effect)] = entries.as_slice() else {
        return None;
    };
    Some((
        *target_index,
        *target_effect,
        synthetic_target_identity(target_effect)?,
    ))
}

pub(super) fn synthetic_target_has_single_consumer(
    effects: &[Effect],
    target_effect: &Effect,
) -> bool {
    let Some(identity) = synthetic_target_identity(target_effect) else {
        return false;
    };
    effects
        .iter()
        .filter(|candidate| {
            !std::ptr::eq(*candidate, target_effect)
                && effect_references_identity(candidate, &identity)
        })
        .take(2)
        .count()
        == 1
}

pub(super) fn synthetic_target_has_multiple_consumers(
    effects: &[Effect],
    target_effect: &Effect,
) -> bool {
    let Some(identity) = synthetic_target_identity(target_effect) else {
        return false;
    };
    effects
        .iter()
        .filter(|candidate| {
            !std::ptr::eq(*candidate, target_effect)
                && effect_references_identity(candidate, &identity)
        })
        .take(2)
        .count()
        > 1
}

pub(super) fn target_only_pair_can_fold(effects: &[Effect], target_effect: &Effect) -> bool {
    structural_unwrap_render_wrappers(target_effect)
        .downcast_ref::<crate::effects::TargetOnlyEffect>()
        .is_some_and(|target| {
            target.explicit_declaration
                || synthetic_target_has_single_consumer(effects, target_effect)
        })
}

/// Keep a lowering-only declaration visible when multiple top-level effect
/// trees share its target identity, unless the consumer surface already
/// carries the complete target phrase.
///
/// A tagged `TargetOnlyEffect` renders as bookkeeping in the generic list
/// loop, so merely retaining it in the filtered list is insufficient. Render
/// its unwrapped declaration explicitly, then let the ordinary list renderer
/// compact the consumers without the producer.
pub(in crate::compiled_text) fn describe_multi_consumer_synthetic_target_declaration(
    effects: &[Effect],
) -> Option<String> {
    let (target_index, target_effect, identity) = sole_synthetic_target_entry(effects)?;
    let consumers = effects
        .iter()
        .enumerate()
        .filter(|(index, effect)| {
            *index != target_index && effect_references_identity(effect, &identity)
        })
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    if consumers.len() < 2
        || consumers.iter().any(|consumer| *consumer < target_index)
        || (target_index > 0
            && !describe_effect_list(&effects[..target_index])
                .trim()
                .is_empty())
    {
        return None;
    }

    if let Some(text) = describe_target_and_attached_return_to_hand(effects, target_index, &identity) {
        return Some(text);
    }
    let declaration = describe_effect(structural_unwrap_render_wrappers(target_effect));
    if declaration.trim().is_empty() {
        return None;
    }
    let without_target = effects
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != target_index)
        .map(|(_, effect)| effect.clone())
        .collect::<Vec<_>>();
    let rendered_consumers = describe_effect_list(&without_target);
    if rendered_consumers.trim().is_empty() {
        return None;
    }

    // Many coordinated clauses lower one authored target declaration into a
    // bookkeeping `TargetOnlyEffect` followed by multiple consumers.  When
    // those consumers already render the exact target spec (for example,
    // "Target player draws ... and loses ..."), exposing the synthetic
    // declaration produces the regression "Choose target player. Target
    // player ...".  Only elide it when the full typed target description is
    // visibly present; anaphoric-only consumers still keep the declaration.
    let target_surface = describe_choose_spec(identity.target);
    if !target_surface.trim().is_empty()
        && rendered_consumers
            .to_ascii_lowercase()
            .contains(&target_surface.to_ascii_lowercase())
    {
        return Some(capitalize_first(
            rendered_consumers.trim().trim_end_matches('.'),
        ));
    }

    // A coordinated continuous-change clause often lowers one target
    // declaration followed by two anaphoric consumers, for example
    // `Target creature gains flying and gets +X/+X`.  The declaration is
    // lowering bookkeeping, while the leading `It` already proves that the
    // rendered consumer list has preserved one shared identity.  Reattach
    // the complete typed target phrase to that subject instead of exposing
    // the synthetic `Choose ..., then ...` surface.
    if consumers.len() + 1 == effects.len()
        && let Some(predicate) = rendered_consumers
            .strip_prefix("It ")
            .or_else(|| rendered_consumers.strip_prefix("it "))
    {
        return Some(format!(
            "{} {}",
            capitalize_first(&target_surface),
            predicate.trim_end_matches('.')
        ));
    }

    // "Flip a coin. If you win the flip, target Orc creature gets +2/+0 ...
    // If you lose the flip, it gets -0/-2" (Orcish Captain): when the first
    // reference to the target is the subject anaphor of a leading
    // conditional, that anaphor is where the declaration is printed.
    if target_index == 0
        && let Some(first_reference) = rendered_consumers.find(", it ")
        && !rendered_consumers[..first_reference].contains(" it")
        && !rendered_consumers[..first_reference].contains(" its ")
    {
        let mut folded = rendered_consumers.clone();
        folded.replace_range(
            first_reference + 2..first_reference + 4,
            &target_surface,
        );
        return Some(capitalize_first(folded.trim().trim_end_matches('.')));
    }

    // Player-filter consumers naturally render their correlated controller as
    // "that player".  When every effect after the sole synthetic player
    // target consumes that same identity, the anaphor is the authored target
    // declaration rather than a reason to expose lowering bookkeeping as a
    // separate "Choose target player" sentence.  Reattach the typed target
    // phrase at the first correlated controller reference.  Keep this narrow
    // to the exact player surface; object anaphors have additional ownership
    // and attachment meanings handled by the branches above.
    if consumers.len() + 1 == effects.len()
        && target_surface.eq_ignore_ascii_case("target player")
        && let Some(anaphor_start) = rendered_consumers.to_ascii_lowercase().find("that player")
    {
        let mut folded = rendered_consumers.clone();
        folded.replace_range(
            anaphor_start..anaphor_start + "that player".len(),
            &target_surface,
        );
        return Some(capitalize_first(folded.trim().trim_end_matches('.')));
    }

    Some(format!(
        "{}. {}",
        declaration.trim().trim_end_matches('.'),
        capitalize_first(rendered_consumers.trim().trim_end_matches('.'))
    ))
}

fn describe_target_destroy_attached(
    identity: &SyntheticTargetIdentity<'_>,
    consumer: &Effect,
) -> Option<String> {
    let tag = identity.tag?;
    let destroy = structural_unwrap_render_wrappers(consumer)
        .downcast_ref::<crate::effects::DestroyEffect>()?;
    let ChooseSpec::All(filter) = destroy.spec.base() else {
        return None;
    };
    let matching = filter
        .tagged_constraints
        .iter()
        .filter(|constraint| {
            constraint.tag == *tag
                && constraint.relation
                    == crate::filter::TaggedOpbjectRelation::AttachedToTaggedObject
        })
        .count();
    if matching != 1
        || filter.tagged_constraints.iter().any(|constraint| {
            constraint.tag != *tag
                || constraint.relation
                    != crate::filter::TaggedOpbjectRelation::AttachedToTaggedObject
        })
    {
        return None;
    }

    let mut attachment = filter.clone();
    attachment.tagged_constraints.clear();
    attachment.zone = None;
    let described = attachment.description();
    let noun = strip_indefinite_article(&described).trim();
    if noun.is_empty() || noun == "permanent" {
        return None;
    }
    Some(format!(
        "Destroy all {} attached to {}",
        pluralize_noun_phrase(noun),
        describe_choose_spec(identity.target)
    ))
}

fn describe_target_controller_characteristic_damage(
    identity: &SyntheticTargetIdentity<'_>,
    consumer: &Effect,
) -> Option<String> {
    let tag = identity.tag?;
    let damage = structural_unwrap_render_wrappers(consumer)
        .downcast_ref::<crate::effects::DealDamageEffect>()?;
    if damage.source_is_combat || damage.unpreventable {
        return None;
    }
    let recipient_ref = match damage.target.unhinted() {
        ChooseSpec::Player(
            PlayerFilter::ControllerOf(reference) | PlayerFilter::AliasedControllerOf(reference),
        ) => reference,
        _ => return None,
    };
    if !matches!(
        recipient_ref,
        crate::target::ObjectRef::Tagged(found) if found == tag
    ) {
        return None;
    }

    let (spec, characteristic) = match damage.amount.unhinted() {
        Value::PowerOf(spec) => (spec.as_ref(), "power"),
        Value::ToughnessOf(spec) => (spec.as_ref(), "toughness"),
        Value::ManaValueOf(spec) => (spec.as_ref(), "mana value"),
        _ => return None,
    };
    if !damage
        .amount
        .has_surface_hint(ironsmith_core::ValueSurfaceHint::EqualTo)
        || !choose_spec_references_identity(spec, identity)
    {
        return None;
    }

    let target = describe_choose_spec(identity.target);
    let reference = tagged_reference_noun_from_target(identity.target)?;
    Some(format!(
        "{} damage to {target}'s controller equal to {reference}'s {characteristic}", crate::compiled_text::render_effects::deal_lead()
    ))
}

fn effect_tree_has_same_name_reference(effect: &Effect, tag: &TagKey) -> bool {
    let effect = structural_unwrap_render_wrappers(effect);
    if effect
        .downcast_ref::<crate::effects::ChooseObjectsEffect>()
        .is_some_and(|choose| {
            choose.filter.tagged_constraints.iter().any(|constraint| {
                constraint.tag == *tag
                    && constraint.relation == crate::filter::TaggedOpbjectRelation::SameNameAsTagged
            })
        })
    {
        return true;
    }
    let mut found = false;
    effect.visit_child_effects(&mut |child| {
        found |= effect_tree_has_same_name_reference(child, tag);
    });
    found
}

fn effect_tree_casts_tag(effect: &Effect, tag: &TagKey) -> bool {
    let effect = structural_unwrap_render_wrappers(effect);
    if effect
        .downcast_ref::<crate::effects::CastTaggedEffect>()
        .filter(|permission| permission.alternative_cost.is_none())
        .is_some_and(|cast| cast.tag == *tag)
    {
        return true;
    }
    let mut found = false;
    effect.visit_child_effects(&mut |child| {
        found |= effect_tree_casts_tag(child, tag);
    });
    found
}

fn effect_tree_executes_with_tagged_source(effect: &Effect, tag: &TagKey) -> bool {
    let effect = structural_unwrap_render_wrappers(effect);
    if effect
        .downcast_ref::<crate::effects::ExecuteWithSourceEffect>()
        .is_some_and(
            |execute| matches!(execute.source.base(), ChooseSpec::Tagged(found) if found == tag),
        )
    {
        return true;
    }
    let mut found = false;
    effect.visit_child_effects(&mut |child| {
        found |= effect_tree_executes_with_tagged_source(child, tag);
    });
    found
}

fn replace_tagged_source_subject(
    rendered: &str,
    identity: &SyntheticTargetIdentity<'_>,
) -> Option<String> {
    let reference = tagged_reference_noun_from_target(identity.target)?;
    let target = describe_choose_spec(identity.target);
    let capitalized_reference = capitalize_first(reference);
    if rendered.contains(&capitalized_reference) {
        return Some(rendered.replacen(&capitalized_reference, &capitalize_first(&target), 1));
    }
    rendered
        .contains(reference)
        .then(|| rendered.replacen(reference, &target, 1))
}

fn describe_target_player_token_creation(
    identity: &SyntheticTargetIdentity<'_>,
    consumer: &Effect,
) -> Option<String> {
    let create = structural_unwrap_render_wrappers(consumer)
        .downcast_ref::<crate::effects::CreateTokenEffect>()?;
    let PlayerFilter::AliasedTarget(actor_filter) = &create.controller else {
        return None;
    };
    let PlayerFilter::Target(target_filter) = choose_spec_player_filter(identity.target)? else {
        return None;
    };
    if actor_filter != &target_filter {
        return None;
    }

    let rendered = describe_effect(consumer);
    let token_text = rendered.strip_prefix("That player creates ")?;
    Some(format!(
        "{} creates {token_text}",
        capitalize_first(&describe_choose_spec(identity.target))
    ))
}

/// Fold a lowering-only target declaration into its sole consumer.
///
/// The runtime target producer remains untouched. Rendering elides it only
/// when one later top-level effect tree consumes the exact target identity.
/// Multiple consumers retain the declaration so their shared tag remains
/// visible and unambiguous.
pub(super) fn describe_single_consumer_synthetic_target_fold(effects: &[Effect]) -> Option<String> {
    if let Some(last)=effects.last()
        && let Some(damage)=structural_unwrap_render_wrappers(last).downcast_ref::<crate::effects::DealDamageBySourcesEffect>()
        && effects.len()==damage.sources.len()+1
        && damage.sources.len()==damage.source_declarations.len()
        && effects[..effects.len()-1].iter().zip(damage.sources.iter().zip(&damage.source_declarations)).all(|(effect,(source,declaration))| {
            let Some(target)=structural_unwrap_render_wrappers(effect).downcast_ref::<crate::effects::TargetOnlyEffect>() else {return false;};
            !target.explicit_declaration && target.chooser.is_none() && &target.target==declaration
                && matches!(source.base(),ChooseSpec::Tagged(tag) if wrapped_effect_tag(effect)==Some(tag))
        })
    {return Some(describe_effect(last));}
    let (target_index, identity, consumer_index) = single_synthetic_target_consumer(effects)?;
    let consumer = &effects[consumer_index];

    if effects.len() == 2
        && let Some(tagged) = effects[target_index].downcast_ref::<crate::effects::TaggedEffect>()
        && let Some(cant) = consumer.downcast_ref::<crate::effects::CantEffect>()
        && let Some(rendered) = describe_tagged_target_then_cant_restriction(tagged, cant)
    {
        // Preserve authored "can't be blocked ... except by ..." surfaces
        // before the generic synthetic-target fold inverts the blocker
        // filter into a "can't block" subject.
        return Some(rendered);
    }

    if effects.len() == 2
        && let Some(rendered) = describe_target_destroy_attached(&identity, consumer)
    {
        return Some(rendered);
    }

    if effects.len() == 2
        && let Some(rendered) =
            describe_target_controller_characteristic_damage(&identity, consumer)
    {
        return Some(rendered);
    }

    if effects.len() == 2
        && let Some(rendered) = describe_target_player_token_creation(&identity, consumer)
    {
        return Some(rendered);
    }

    if effects.len() == 2
        && let Some(tag) = identity.tag
        && let Some(choice) = consumer.downcast_ref::<crate::effects::ChooseModeEffect>()
        && choice.modes.iter().all(|mode| matches!(mode.effects.as_slice(), [effect]
            if effect.downcast_ref::<crate::effects::ApplyContinuousEffect>()
                .is_some_and(|apply| matches!(apply.target_spec.as_ref().map(ChooseSpec::unhinted),
                    Some(ChooseSpec::Tagged(found)) if found == tag))))
        && let Some(compact) = describe_compact_keyword_change_choice(consumer)
        && let Some(predicate) = compact.strip_prefix("It ").or_else(|| compact.strip_prefix("it "))
    {
        return Some(format!("{} {predicate}", capitalize_first(&describe_choose_spec(identity.target))));
    }

    if effects.len() == 2
        && let Some(draw) = structural_unwrap_render_wrappers(consumer)
            .downcast_ref::<crate::effects::DrawCardsEffect>()
        && draw.player == PlayerFilter::You
    {
        if let Some(for_each) = describe_draw_for_each(draw) {
            let imperative = for_each
                .strip_prefix("you draw ")
                .or_else(|| for_each.strip_prefix("draw "))
                .unwrap_or(&for_each);
            return Some(format!("Draw {imperative}"));
        }
        return Some(format!(
            "Draw cards equal to {}",
            describe_value(&draw.count)
        ));
    }

    // "Up to one target player's life total becomes half their starting life
    // total, rounded down." (Torgaar): the declared player is the possessive
    // subject of the life-total change.
    if effects.len() == 2
        && let Some(set_life) = structural_unwrap_render_wrappers(consumer)
            .downcast_ref::<crate::effects::SetLifeTotalEffect>()
        && matches!(set_life.player, PlayerFilter::AliasedTarget(_))
        && matches!(identity.target.base(), ChooseSpec::Player(_))
        && let Some(rest) = describe_effect(consumer).strip_prefix("their life total becomes ")
            .map(str::to_string)
            .or_else(|| describe_effect(consumer).strip_prefix("Their life total becomes ").map(str::to_string))
    {
        return Some(format!(
            "{}'s life total becomes {rest}",
            capitalize_first(&describe_choose_spec(identity.target))
        ));
    }

    // "Search target opponent's library for ..." (Eternal Dominion): the
    // search filter names the declared player only through the anaphoric
    // alias of the declaration, so its first mention is the declaration.
    let declared_consumer = declared_player_search_consumer(consumer, &identity);
    let without_target = effects
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != target_index)
        .map(|(index, effect)| match &declared_consumer {
            Some(declared) if index == consumer_index => declared.clone(),
            _ => effect.clone(),
        })
        .collect::<Vec<_>>();
    let rendered = capitalize_first(&describe_effect_list(&without_target));
    let target_text = describe_choose_spec(identity.target);
    if declared_consumer.is_some()
        && rendered
            .to_ascii_lowercase()
            .contains(&target_text.to_ascii_lowercase())
    {
        return Some(rendered);
    }
    let rendered_consumer = describe_effect(consumer);
    if rendered_consumer
        .to_ascii_lowercase()
        .contains(&target_text.to_ascii_lowercase())
    {
        return Some(rendered);
    }
    // The sole consumer leads the list and names the declared player only
    // through the anaphor "that player" ("Creatures that player controls
    // can't block this turn"); its first mention is the target declaration.
    if target_text.eq_ignore_ascii_case("target player")
        && consumer_index == target_index + 1
        && target_index == 0
        && rendered.starts_with(&capitalize_first(rendered_consumer.trim_end_matches('.')))
        && let Some(anaphor_start) = rendered.to_ascii_lowercase().find("that player")
    {
        let mut folded = rendered.clone();
        folded.replace_range(anaphor_start..anaphor_start + "that player".len(), &target_text);
        return Some(capitalize_first(&folded));
    }

    if let Some(tag) = identity.tag
        && effect_tree_has_same_name_reference(consumer, tag)
    {
        return Some(ironsmith_core::filter_model::with_folded_target_declaration(
            tag.as_str(),
            &target_text,
            || capitalize_first(&describe_effect_list(&without_target)),
        ));
    }
    if let Some(tag) = identity.tag
        && effect_tree_casts_tag(consumer, tag)
    {
        return Some(with_folded_cast_target(tag, target_text, || {
            capitalize_first(&describe_effect_list(&without_target))
        }));
    }
    if let Some(tag) = identity.tag
        && effect_tree_executes_with_tagged_source(consumer, tag)
    {
        let replaced = replace_tagged_source_subject(&rendered, &identity)?;
        // "target creature an opponent controls deals damage equal to its
        // power to that player" (Dong Zhou): the source's controller is the
        // opponent the declaration just named.
        if let ChooseSpec::Object(filter) = identity.target.base()
            && filter.controller == Some(PlayerFilter::Opponent)
            && identity.target.is_target()
        {
            for ending in [" to its controller.", " to its controller"] {
                if let Some(head) = replaced.strip_suffix(ending) {
                    let period = if ending.ends_with('.') { "." } else { "" };
                    return Some(format!("{head} to that player{period}"));
                }
            }
        }
        return Some(replaced);
    }
    // The consumer names the declared object only through its tagged
    // reference, which describes as a bare "target permanent" ("Until the
    // end of your next turn, target creature attacks that player each combat
    // if able" — Silver Surfer). The declaration is that reference's noun.
    // "Until your next turn, up to one target creature attacks a player each
    // combat if able" (Nahiri, the Unforgiving): an optional single target
    // folds the same way.
    if (target_text.starts_with("target ") || target_text.starts_with("up to one target "))
        && !target_text.eq_ignore_ascii_case("target permanent")
        && matches!(identity.target.base(), ChooseSpec::Object(_))
        && let Some(tag) = identity.tag
        && rendered_consumer
            .to_ascii_lowercase()
            .contains("target permanent")
        && rendered
            .to_ascii_lowercase()
            .matches("target permanent")
            .count()
            == 1
        && !rendered
            .to_ascii_lowercase()
            .contains(&target_text.to_ascii_lowercase())
    {
        return Some(ironsmith_core::filter_model::with_folded_target_declaration(
            tag.as_str(),
            &target_text,
            || capitalize_first(&describe_effect_list(&without_target)),
        ));
    }
    // The sole consumer leads with the anaphor for the declared creature
    // ("That creature attacks this planeswalker ... if able"): its first
    // mention is the target declaration.
    if identity.tag.is_none()
        && consumer_index == target_index + 1
        && target_index == 0
        && matches!(identity.target.base(), ChooseSpec::Object(_))
        && let Some(rest) = rendered.strip_prefix("That creature ")
        && !rendered
            .to_ascii_lowercase()
            .contains(&target_text.to_ascii_lowercase())
    {
        return Some(format!("{} {rest}", capitalize_first(&target_text)));
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filter::{TaggedObjectConstraint, TaggedOpbjectRelation};

    #[test]
    fn target_keyword_loss_choice_keeps_chooser_and_shared_identity() {
        let oracle = "{T}: Target creature loses your choice of flying, first strike, or trample until end of turn.";
        let definition = crate::compiler_test_support::CardDefinitionBuilder::new(
            crate::ids::CardId::new(), "Keyword Loss Probe")
            .card_types(vec![CardType::Creature]).parse_text(oracle).expect("keyword choice parses");
        assert_eq!(crate::compiled_text::compiled_text_lines(&definition), vec![oracle.to_string()]);
        let program = definition.abilities.iter().find_map(|ability| match &ability.kind {
            AbilityKind::Activated(ability) => Some(&ability.effects), _ => None,
        }).unwrap();
        let effects = &program.segments[0].default_effects;
        let mut choice = effects[1].downcast_ref::<crate::effects::ChooseModeEffect>().unwrap().clone();
        let mut changed = choice.modes[1].effects[0]
            .downcast_ref::<crate::effects::ApplyContinuousEffect>().unwrap().clone();
        changed.grant_only_if_absent = true;
        choice.modes[1].effects[0] = Effect::new(changed);
        assert!(describe_compact_keyword_change_choice(&Effect::new(choice)).is_none());
    }

    #[test]
    fn characteristic_except_by_restriction_folds_to_target_subject() {
        let targeted = TagKey::from("targeted_0");
        let tagged = Effect::new(crate::effects::TargetOnlyEffect::new(
            ChooseSpec::target_creature(),
        ))
        .tag(targeted.clone());
        let mut attacker = ObjectFilter::creature();
        attacker.tagged_constraints.push(TaggedObjectConstraint {
            tag: targeted,
            relation: TaggedOpbjectRelation::IsTaggedObject,
        });
        let mut blockers = ObjectFilter::creature()
            .without_type(CardType::Artifact)
            .without_colors(crate::color::ColorSet::RED);
        blockers.set_union_connective(crate::filter::ObjectFilterUnionConnective::AndOr);
        let cant = Effect::new(crate::effects::CantEffect::until_end_of_turn(
            crate::effect::Restriction::BlockSpecificAttacker { blockers, attacker },
        ));

        assert_eq!(
            describe_effect_list(&[tagged, cant]),
            "Target creature can't be blocked this turn except by artifact creatures and/or red creatures"
        );
    }

    #[test]
    fn relative_player_target_folds_into_its_token_creation_actor() {
        let relative_player =
            PlayerFilter::excluding(PlayerFilter::Any, PlayerFilter::target_player());
        let target = Effect::new(crate::effects::TargetOnlyEffect::new(ChooseSpec::target(
            ChooseSpec::Player(relative_player.clone()),
        )));
        let create = Effect::new(crate::effects::CreateTokenEffect::new(
            crate::cards::tokens::treasure_token_definition(),
            1,
            PlayerFilter::AliasedTarget(Box::new(relative_player)),
        ));

        assert_eq!(
            describe_effect_list(&[target, create]),
            "Another target player creates a Treasure token"
        );
    }

    #[test]
    fn targeted_player_history_value_folds_the_declaration_into_the_draw_count() {
        let target = Effect::new(crate::effects::TargetOnlyEffect::new(
            ChooseSpec::target_opponent(),
        ));
        let draw = Effect::new(crate::effects::DrawCardsEffect::you(
            Value::CardsDiscardedThisTurn(PlayerFilter::target_opponent()),
        ));

        assert_eq!(
            describe_effect_list(&[target, draw]),
            "Draw cards equal to the number of cards target opponent discarded this turn"
        );
    }
}

/// "Return target creature you control and all Auras you control attached
/// to it to their owner's hand." (Orzhov Charm): the declared target, a sweep
/// of the objects attached to that same target, then the target itself, all
/// returned to hand.
fn describe_target_and_attached_return_to_hand(
    effects: &[Effect],
    target_index: usize,
    identity: &SyntheticTargetIdentity<'_>,
) -> Option<String> {
    let tag = identity.tag?;
    let [_, attached_effect, returned_effect] = effects else {
        return None;
    };
    if target_index != 0 {
        return None;
    }
    let attached = structural_unwrap_render_wrappers(attached_effect)
        .downcast_ref::<crate::effects::ReturnToHandEffect>()?;
    let returned = structural_unwrap_render_wrappers(returned_effect)
        .downcast_ref::<crate::effects::ReturnToHandEffect>()?;
    if attached.actor_surface.is_some()
        || returned.actor_surface.is_some()
        || !matches!(returned.spec.base(), ChooseSpec::Tagged(found) if found == tag)
    {
        return None;
    }
    let ChooseSpec::All(filter) = attached.spec.base() else {
        return None;
    };
    let [constraint] = filter.tagged_constraints.as_slice() else {
        return None;
    };
    if constraint.tag != *tag
        || constraint.relation != crate::filter::TaggedOpbjectRelation::AttachedToTaggedObject
    {
        return None;
    }
    let mut attachment = filter.clone();
    attachment.tagged_constraints.clear();
    attachment.zone = None;
    let described = attachment.description();
    let noun = strip_indefinite_article(&described).trim();
    if noun.is_empty() || noun == "permanent" || noun.starts_with("all ") {
        return None;
    }
    Some(format!(
        "Return {} and all {} attached to it to their owner's hand",
        describe_choose_spec(identity.target),
        pluralize_noun_phrase(noun)
    ))
}
