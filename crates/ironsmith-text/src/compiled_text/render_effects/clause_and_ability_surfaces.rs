use super::*;

const COPIED_STACK_OBJECT_TAG: &str = "__copied_stack_object__";

/// Render the common ordered library-selection prefix as its own Oracle
/// sentence: "Scry/Surveil N, then draw ...".  The effect tree intentionally
/// stores only execution order, so without this structural boundary a later
/// action (life loss, energy, damage, and so on) can absorb the draw into the
/// wrong conjunction.
pub(super) fn describe_leading_selection_then_draw_sequence(effects: &[Effect]) -> Option<String> {
    let [selection_effect, draw_effect, rest @ ..] = effects else {
        return None;
    };
    let draw = draw_effect.downcast_ref::<crate::effects::DrawCardsEffect>()?;

    let selection_then_draw = if let Some(scry) =
        selection_effect.downcast_ref::<crate::effects::ScryEffect>()
    {
        describe_scry_then_draw(scry, draw)?
    } else if let Some(surveil) = selection_effect.downcast_ref::<crate::effects::SurveilEffect>() {
        if surveil.player != draw.player {
            return None;
        }
        let selection = describe_effect(selection_effect);
        let draw = describe_effect(draw_effect);
        let draw = normalize_imperative_you_clause(draw.trim_end_matches('.'));
        format!(
            "{}, then {}",
            selection.trim_end_matches('.'),
            lowercase_first(&draw)
        )
    } else {
        return None;
    };

    let mut rendered = lowercase_first(selection_then_draw.trim_end_matches('.'));
    if !rest.is_empty() {
        let rest_text =
            describe_effect_clause_list(rest).unwrap_or_else(|| describe_effect_list(rest));
        if !rest_text.trim().is_empty() {
            rendered.push_str(". ");
            rendered.push_str(&capitalize_first(rest_text.trim().trim_end_matches('.')));
        }
    }
    Some(rendered)
}

pub(super) fn normalize_imperative_you_clause(text: &str) -> String {
    for prefix in ["You ", "you "] {
        if let Some(rest) = text.strip_prefix(prefix) {
            // Energy is a player counter, so Oracle keeps the shared player
            // subject on a coordinated life-gain clause: "you gain ... and
            // get {E}". Dropping it turns the first finite verb into an
            // imperative while the second action still belongs to that
            // player.
            // Keep it as well when the conjunction introduces a different
            // explicit subject. Otherwise the first clause becomes an
            // imperative while the second remains finite (for example,
            // "lose 1 life and this creature endures 1").
            let changes_subject = rest.split_once(" and ").is_some_and(|(_, tail)| {
                ["this ", "that ", "it ", "they ", "each ", "all ", "target "]
                    .iter()
                    .any(|subject| tail.starts_with(subject))
            });
            if rest.contains(" and get {E}") || changes_subject {
                return text.to_string();
            }
            const IMPERATIVE_VERBS: &[&str] = &[
                "pay ",
                "lose ",
                "gain ",
                "draw ",
                "put ",
                "discard ",
                "sacrifice ",
                "choose ",
                "mill ",
                "reveal ",
                "scry ",
                "search ",
                "shuffle ",
                "surveil ",
                "attach ",
            ];
            if IMPERATIVE_VERBS.iter().any(|verb| rest.starts_with(verb)) {
                return rest.to_string();
            }
            let normalized = normalize_you_verb_phrase(rest);
            if normalized != rest {
                return normalized;
            }
        }
    }
    text.to_string()
}

/// Compact two ordinary resolution actions when the trailing action is the
/// common counter-or-card-draw follow-up. These are simultaneous sequential
/// instructions in Oracle text ("exile ... and put a counter", "put a
/// counter ... and draw"), so rendering them as separate sentences or with
/// an invented "then" loses the source clause's composition.
pub(super) fn describe_conjoined_counter_or_draw_sequence(effects: &[&Effect]) -> Option<String> {
    if !(2..=4).contains(&effects.len()) {
        return None;
    }
    let second_action = unwrap_basic_tag_wrappers(effects.last()?);
    let is_counter_followup = second_action
        .downcast_ref::<crate::effects::PutCountersEffect>()
        .is_some();
    let is_your_draw_followup = second_action
        .downcast_ref::<crate::effects::DrawCardsEffect>()
        .is_some_and(|draw| draw.player == PlayerFilter::You);
    let is_counter_then_your_life_gain = second_action
        .downcast_ref::<crate::effects::GainLifeEffect>()
        .is_some_and(|gain| gain.player == ChooseSpec::Player(PlayerFilter::You))
        && effects[..effects.len() - 1].iter().any(|effect| {
            unwrap_basic_tag_wrappers(effect)
                .downcast_ref::<crate::effects::PutCountersEffect>()
                .is_some()
        });
    if !is_counter_followup && !is_your_draw_followup && !is_counter_then_your_life_gain {
        return None;
    }

    fn simple_imperative_clause(effect: &Effect) -> Option<String> {
        let rendered = describe_effect(effect);
        let trimmed = rendered.trim().trim_end_matches('.');
        if trimmed.is_empty()
            || trimmed.contains(". ")
            || trimmed.contains(": ")
            || trimmed.starts_with("If ")
            || trimmed.starts_with("When ")
            || trimmed.starts_with("Whenever ")
            || trimmed.starts_with("At ")
        {
            return None;
        }

        let normalized = lowercase_first(&normalize_imperative_you_clause(trimmed));
        const IMPERATIVE_ACTIONS: &[&str] = &[
            "add ",
            "choose ",
            "counter ",
            "create ",
            "destroy ",
            "discard ",
            "draw ",
            "exile ",
            "gain ",
            "lose ",
            "mill ",
            "put ",
            "remove ",
            "return ",
            "sacrifice ",
            "scry ",
            "search ",
            "surveil ",
            "tap ",
            "untap ",
            "reveal ",
        ];
        IMPERATIVE_ACTIONS
            .iter()
            .any(|prefix| normalized.starts_with(prefix))
            .then_some(normalized)
    }

    // Scry followed by a draw is conventionally ordered with "then" and has
    // an existing dedicated renderer. Keep that temporal surface distinct
    // while allowing the common "scry ... and put a counter" sequence.
    if is_your_draw_followup
        && effects[..effects.len() - 1].iter().any(|effect| {
            unwrap_basic_tag_wrappers(effect)
                .downcast_ref::<crate::effects::ScryEffect>()
                .is_some()
        })
    {
        return None;
    }

    let mut clauses = effects
        .iter()
        .map(|effect| simple_imperative_clause(effect))
        .collect::<Option<Vec<_>>>()?;
    let mut last = clauses.pop()?;
    if is_counter_then_your_life_gain {
        last = format!("you {last}");
    }
    // The parse records ", then" sequencing on the trailing counter
    // placement; keep that authored surface instead of "and".
    let then_followup = second_action
        .downcast_ref::<crate::effects::PutCountersEffect>()
        .is_some_and(|put| {
            put.amount
                .has_surface_hint(ironsmith_core::ValueSurfaceHint::CounterFollowupThen)
        });
    let body = if then_followup {
        format!("{}, then {last}", clauses.join(", "))
    } else if clauses.len() == 1 {
        format!("{} and {last}", clauses[0])
    } else {
        format!("{}, and {last}", clauses.join(", "))
    };
    Some(capitalize_first(&body))
}

pub(super) fn describe_longest_conjoined_counter_or_draw_sequence(
    effects: &[&Effect],
) -> Option<(String, usize)> {
    for sequence_len in (2..=4.min(effects.len())).rev() {
        if let Some(rendered) =
            describe_conjoined_counter_or_draw_sequence(&effects[..sequence_len])
        {
            return Some((rendered, sequence_len));
        }
    }
    None
}

pub(super) fn describe_linked_same_source_damage_pair(
    first: &Effect,
    second: &Effect,
) -> Option<String> {
    // A targeted damage clause followed by damage to that same permanent's
    // controller is the lowered form of a single conjoined Oracle sentence
    // (for example, "... to target creature or planeswalker and 1 damage to
    // that permanent's controller"). Preserve the shared source and omit the
    // synthetic temporal "then" between simultaneous damage instructions.
    if let Some(tagged) = first.downcast_ref::<crate::effects::TaggedEffect>()
        && let Some(first_damage) = unwrap_basic_tag_wrappers(&tagged.effect)
            .downcast_ref::<crate::effects::DealDamageEffect>()
        && let Some(second_damage) =
            unwrap_basic_tag_wrappers(second).downcast_ref::<crate::effects::DealDamageEffect>()
        && first_damage.source_is_combat == second_damage.source_is_combat
        && first_damage.unpreventable == second_damage.unpreventable
        && matches!(
            second_damage.target.base(),
            ChooseSpec::Player(PlayerFilter::ControllerOf(crate::target::ObjectRef::Tagged(tag)))
                | ChooseSpec::Player(PlayerFilter::OwnerOf(crate::target::ObjectRef::Tagged(tag)))
                if *tag == tagged.tag
        )
    {
        let first_clause = describe_effect(first)
            .trim()
            .trim_end_matches('.')
            .to_string();
        let (amount, where_x) = describe_damage_amount_clause(&second_damage.amount);
        let mut rendered = format!(
            "{first_clause} and {amount} to {}",
            describe_damage_target(&second_damage.target)
        );
        if let Some(where_x) = where_x {
            rendered.push_str(&format!(", where X is {where_x}"));
        }
        return Some(rendered);
    }

    // Adjacent same-source damage effects whose second amount is explicitly
    // derived from the first are the structural form of an elided conjoined
    // clause: "... to target player and that much damage to target creature."
    // Keep the first clause's source surface, but omit the repeated verb and
    // source from the linked follow-up.
    let (first_inner, first_id) = unwrap_with_id(first);
    if let Some(first_id) = first_id
        && let Some(first_exec) = unwrap_basic_tag_wrappers(first_inner)
            .downcast_ref::<crate::effects::ExecuteWithSourceEffect>()
        && let Some(first_damage) = unwrap_basic_tag_wrappers(&first_exec.effect)
            .downcast_ref::<crate::effects::DealDamageEffect>()
        && let Some(second_exec) = unwrap_basic_tag_wrappers(second)
            .downcast_ref::<crate::effects::ExecuteWithSourceEffect>()
        && let Some(second_damage) = unwrap_basic_tag_wrappers(&second_exec.effect)
            .downcast_ref::<crate::effects::DealDamageEffect>()
        && first_exec.source.unhinted() == second_exec.source.unhinted()
        && first_damage.source_is_combat == second_damage.source_is_combat
        && first_damage.unpreventable == second_damage.unpreventable
        && matches!(second_damage.amount.unhinted(), Value::EffectValue(id) if *id == first_id)
    {
        let first_clause = describe_effect(first);
        let first_clause = capitalize_first(first_clause.trim().trim_end_matches('.'));
        return Some(format!(
            "{first_clause} and that much damage to {}",
            describe_choose_spec(&second_damage.target)
        ));
    }

    // A paired damage instruction may define X once and use a rounded
    // fraction of that same value for its second recipient:
    // "... deals X damage to ... and half X damage, rounded up, to ...,
    // where X is ...". Runtime arithmetic represents rounded-up halves as
    // floor((X + 1) / 2); recognize that reusable shape without exposing the
    // implementation formula in compiled text.
    if let Some(first_damage) = deal_damage_effect_view(first)
        && let Some(second_damage) = deal_damage_effect_view(second)
        && first_damage.source_is_combat == second_damage.source_is_combat
        && first_damage.unpreventable == second_damage.unpreventable
        && let Value::HalfRoundedDown(rounded_inner) = second_damage.amount.unhinted()
        && let Value::Add(left, right) = rounded_inner.unhinted()
    {
        let rounded_basis = match (left.unhinted(), right.unhinted()) {
            (basis, Value::Fixed(1)) | (Value::Fixed(1), basis) => Some(basis.unhinted()),
            _ => None,
        };
        if rounded_basis == Some(first_damage.amount.unhinted()) {
            let first_clause = describe_effect(first)
                .trim()
                .trim_end_matches('.')
                .to_string();
            if let Some((first_head, where_x)) = first_clause.rsplit_once(", where X is ") {
                return Some(format!(
                    "{first_head} and half X damage, rounded up, to {}, where X is {where_x}",
                    describe_damage_target(&second_damage.target)
                ));
            }
            if let Some(where_x) = describe_where_x_basis(&first_damage.amount) {
                return Some(format!(
                    "{first_clause} and half X damage, rounded up, to {}, where X is {where_x}",
                    describe_damage_target(&second_damage.target)
                ));
            }
        }
    }

    None
}

/// Render the common enter-trigger shape where the triggering object is the
/// source of two or more simultaneous damage instructions. Lowering keeps an
/// invisible triggering-object tag followed by one `ExecuteWithSourceEffect`
/// per recipient; without this structural view the generic list renderer
/// repeats "that creature" and invents sentence boundaries between the
/// independently targeted damage effects.
fn triggering_reference_tag(effect: &Effect) -> Option<&TagKey> {
    if let Some(tag) = effect.downcast_ref::<crate::effects::TagTriggeringObjectEffect>() {
        return Some(&tag.tag);
    }
    if let Some(tag) = effect.downcast_ref::<crate::effects::TagTriggeringDamageTargetEffect>() {
        return Some(&tag.tag);
    }
    effect
        .downcast_ref::<crate::effects::TagTriggeringSourceEffect>()
        .map(|tag| &tag.tag)
}

pub(super) fn describe_triggering_object_coordinated_damage(effects: &[Effect]) -> Option<String> {
    let [tag_effect, trailing @ ..] = effects else {
        return None;
    };
    let triggering_tag = triggering_reference_tag(tag_effect)?;
    let nested_effects = match trailing {
        [effect] => effect
            .downcast_ref::<crate::effects::SequenceEffect>()
            .filter(|sequence| sequence.surface.is_coordinated())
            .map(|sequence| sequence.effects.as_slice())
            .unwrap_or(trailing),
        _ => trailing,
    };
    let damage_effects = nested_effects
        .iter()
        .filter(|effect| {
            structural_unwrap_render_wrappers(effect)
                .downcast_ref::<crate::effects::TargetOnlyEffect>()
                .is_none()
        })
        .collect::<Vec<_>>();
    if damage_effects.len() < 2 {
        return None;
    }

    let mut damages = Vec::with_capacity(damage_effects.len());
    for effect in damage_effects {
        let execute = structural_unwrap_render_wrappers(effect)
            .downcast_ref::<crate::effects::ExecuteWithSourceEffect>()?;
        if !matches!(
            execute.source.unhinted(),
            ChooseSpec::Tagged(tag) if tag == triggering_tag
        ) {
            return None;
        }
        let damage = structural_unwrap_render_wrappers(&execute.effect)
            .downcast_ref::<crate::effects::DealDamageEffect>()?;
        damages.push(damage);
    }

    let first = *damages.first()?;
    if damages.iter().skip(1).any(|damage| {
        damage.source_is_combat != first.source_is_combat
            || damage.unpreventable != first.unpreventable
    }) {
        return None;
    }

    let mut parts = Vec::with_capacity(damages.len());
    for (index, damage) in damages.into_iter().enumerate() {
        let (amount, where_x) = describe_damage_amount_clause(&damage.amount);
        let subject = if index == 0 { "it deals " } else { "" };
        let mut part = format!(
            "{subject}{amount} to {}",
            describe_choose_spec(&damage.target)
        );
        if let Some(where_x) = where_x {
            part.push_str(&format!(", where X is {where_x}"));
        }
        parts.push(part);
    }
    join_coordinated_parts(&parts)
}

#[cfg(test)]
#[test]
fn triggering_object_coordinated_damage_preserves_targets_and_amounts() {
    let triggering = TagKey::from("triggering");
    let source = ChooseSpec::Tagged(triggering.clone());
    let effects = vec![
        Effect::tag_triggering_object(triggering),
        Effect::new(crate::effects::ExecuteWithSourceEffect::new(
            source.clone(),
            Effect::deal_damage(
                Value::Fixed(4),
                ChooseSpec::PlayerOrPlaneswalker(PlayerFilter::Opponent),
            ),
        )),
        Effect::new(crate::effects::ExecuteWithSourceEffect::new(
            source,
            Effect::deal_damage(
                Value::Fixed(1),
                ChooseSpec::target(ChooseSpec::Object(ObjectFilter::creature()))
                    .with_count(ChoiceCount::up_to(1)),
            ),
        )),
    ];

    assert_eq!(
        describe_triggering_object_coordinated_damage(&effects).as_deref(),
        Some(
            "it deals 4 damage to target opponent or planeswalker and 1 damage to up to one target creature"
        )
    );
    assert_eq!(
        describe_effect_list(&effects),
        "it deals 4 damage to target opponent or planeswalker and 1 damage to up to one target creature"
    );
}

#[cfg(test)]
#[test]
fn triggering_object_coordinated_damage_recovers_nested_target_declarations() {
    let triggering = TagKey::from("triggering");
    let source = ChooseSpec::Tagged(triggering.clone());
    let coordinated = Effect::new(crate::effects::SequenceEffect::coordinated(vec![
        Effect::new(crate::effects::TargetOnlyEffect::new(ChooseSpec::AnyTarget)),
        Effect::new(crate::effects::ExecuteWithSourceEffect::new(
            source.clone(),
            Effect::deal_damage(Value::Fixed(4), ChooseSpec::AnyTarget),
        )),
        Effect::new(crate::effects::ExecuteWithSourceEffect::new(
            source,
            Effect::deal_damage(Value::Fixed(3), ChooseSpec::SourceController),
        )),
    ]));
    let effects = vec![Effect::tag_triggering_object(triggering), coordinated];

    assert_eq!(
        describe_effect_list(&effects),
        "it deals 4 damage to any target and 3 damage to you"
    );
}

pub(super) fn join_coordinated_parts(parts: &[String]) -> Option<String> {
    // "Put X +1/+1 counters on each of them and you gain X life, where X is
    // ..." (Snarl Song): clauses reading the same X state its basis once,
    // after the last clause.
    const WHERE_X: &str = ", where X is ";
    let shared_basis = parts
        .last()
        .and_then(|last| last.rsplit_once(WHERE_X))
        .map(|(_, basis)| basis);
    let hoisted;
    let parts = match shared_basis {
        Some(basis)
            if parts.len() > 1
                && parts
                    .iter()
                    .all(|part| part.rsplit_once(WHERE_X).is_none_or(|(_, b)| b == basis))
                && parts[..parts.len() - 1]
                    .iter()
                    .any(|part| part.contains(WHERE_X)) =>
        {
            let (last, leading) = parts.split_last()?;
            hoisted = leading
                .iter()
                .map(|part| {
                    part.rsplit_once(WHERE_X)
                        .map_or_else(|| part.clone(), |(head, _)| head.to_string())
                })
                .chain(std::iter::once(last.clone()))
                .collect::<Vec<_>>();
            hoisted.as_slice()
        }
        _ => parts,
    };
    match parts {
        [] => None,
        [only] => Some(only.clone()),
        [first, second] => Some(format!("{first} and {second}")),
        _ => {
            let (last, leading) = parts.split_last()?;
            Some(format!("{}, and {last}", leading.join(", ")))
        }
    }
}

fn coordinated_damage_view(
    effect: &Effect,
) -> Option<(Option<&ChooseSpec>, &crate::effects::DealDamageEffect)> {
    let effect = unwrap_basic_tag_wrappers(effect);
    if let Some(with_source) = effect.downcast_ref::<crate::effects::ExecuteWithSourceEffect>()
        && let Some(damage) = with_source
            .effect
            .downcast_ref::<crate::effects::DealDamageEffect>()
    {
        return Some((Some(&with_source.source), damage));
    }
    effect
        .downcast_ref::<crate::effects::DealDamageEffect>()
        .map(|damage| (None, damage))
}

/// "deals X damage to target creature and 1 damage to each other creature
/// with the same controller" (Fear, Fire, Foes!).
fn describe_target_damage_and_each_other_same_controller(effects: &[Effect]) -> Option<String> {
    let [first, second] = effects else {
        return None;
    };
    let tagged = first.downcast_ref::<crate::effects::TaggedEffect>()?;
    let (None, first_damage) = coordinated_damage_view(first)? else {
        return None;
    };
    if !first_damage.target.is_target() || first_damage.source_is_combat {
        return None;
    }
    let each = unwrap_basic_tag_wrappers(second)
        .downcast_ref::<crate::effects::DealDamageEachEffect>()?;
    let mut rest = each.filter.clone();
    let mut same_controller = false;
    let mut other = false;
    rest.tagged_constraints.retain(|constraint| {
        if constraint.tag != tagged.tag {
            return true;
        }
        match constraint.relation {
            crate::filter::TaggedOpbjectRelation::SameControllerAsTagged => {
                same_controller = true;
                false
            }
            crate::filter::TaggedOpbjectRelation::IsNotTaggedObject => {
                other = true;
                false
            }
            _ => true,
        }
    });
    if !same_controller || !other {
        return None;
    }
    let first_clause = describe_effect(first).trim().trim_end_matches('.').to_string();
    let (amount, None) = describe_damage_amount_clause(&each.amount) else {
        return None;
    };
    let noun = strip_leading_article(&rest.description()).to_string();
    Some(format!(
        "{first_clause} and {amount} to each other {noun} with the same controller"
    ))
}

/// "you gain half X life and draw half X cards. Round down each time."
/// (Hydroid Krasis): every clause halves the same value, rounding down, so
/// Oracle states the rounding once.
fn describe_coordinated_halves_rounded_down(effects: &[Effect]) -> Option<String> {
    if effects.len() < 2 {
        return None;
    }
    let halved = |effect: &Effect| -> Option<Value> {
        let effect = unwrap_basic_tag_wrappers(effect);
        let amount = if let Some(gain) = effect.downcast_ref::<crate::effects::GainLifeEffect>() {
            &gain.amount
        } else if let Some(draw) = effect.downcast_ref::<crate::effects::DrawCardsEffect>() {
            &draw.count
        } else {
            return None;
        };
        match amount.unhinted() {
            Value::HalfRoundedDown(inner) => Some(inner.unhinted().clone()),
            _ => None,
        }
    };
    let first = halved(&effects[0])?;
    if effects.iter().skip(1).any(|effect| halved(effect).as_ref() != Some(&first)) {
        return None;
    }
    let mut parts = Vec::new();
    for (index, effect) in effects.iter().enumerate() {
        let rendered = describe_effect(effect);
        let rendered = rendered.trim().trim_end_matches('.');
        if !rendered.contains(", rounded down") || rendered.contains(". ") {
            return None;
        }
        let part = crate::compiled_text::with_shared_half_rounding(|| describe_effect(effect));
        let part = part.trim().trim_end_matches('.').to_string();
        parts.push(if index == 0 {
            part
        } else {
            lowercase_first(&normalize_imperative_you_clause(&part))
        });
    }
    Some(format!("{}. Round down each time", join_coordinated_parts(&parts)?))
}

/// One recipient group of a coordinated damage fan-out: the damage source
/// (`None` for the ability source), the amount, and "each <recipient>".
fn damage_fanout_view(effect: &Effect) -> Option<(Option<&ChooseSpec>, &Value, String)> {
    let effect = unwrap_basic_tag_wrappers(effect);
    if let Some(with_source) = effect.downcast_ref::<crate::effects::ExecuteWithSourceEffect>() {
        let (None, amount, recipient) = damage_fanout_view(&with_source.effect)? else {
            return None;
        };
        return Some((Some(&with_source.source), amount, recipient));
    }
    if let Some(for_players) = effect.downcast_ref::<crate::effects::ForPlayersEffect>() {
        let [inner] = for_players.effects.as_slice() else {
            return None;
        };
        let noun = match for_players.filter {
            PlayerFilter::Any => "player",
            PlayerFilter::Opponent => "opponent",
            _ => return None,
        };
        let inner = unwrap_basic_tag_wrappers(inner);
        let (source, damage) = coordinated_damage_view(inner)?;
        if damage.source_is_combat
            || !matches!(damage.target.base(), ChooseSpec::Player(PlayerFilter::IteratedPlayer))
        {
            return None;
        }
        return Some((source, &damage.amount, format!("each {noun}")));
    }
    let (amount, filter) = if let Some(each) =
        effect.downcast_ref::<crate::effects::DealDamageEachEffect>()
    {
        (&each.amount, &each.filter)
    } else {
        let damage = effect.downcast_ref::<crate::effects::DealDamageEffect>()?;
        let ChooseSpec::All(filter) = damage.target.base() else {
            return None;
        };
        if damage.source_is_combat {
            return None;
        }
        (&damage.amount, filter)
    };
    let mut filter = filter.clone();
    // "each other creature": the exclusion of the damage source is the
    // authored "other".
    if filter.other {
        filter.tagged_constraints.retain(|constraint| {
            !(constraint.relation == crate::filter::TaggedOpbjectRelation::IsNotTaggedObject
                && constraint.tag.as_str() == "triggering")
        });
    }
    if !filter.tagged_constraints.is_empty() {
        return None;
    }
    if filter.zone == Some(Zone::Battlefield) {
        filter.zone = None;
    }
    Some((None, amount, format!("each {}", describe_for_each_filter(&filter))))
}

/// "it deals X damage to each player and each other creature" (Exocrine):
/// one source dealing the same amount to several recipient groups.
fn describe_coordinated_damage_fanouts(effects: &[Effect]) -> Option<String> {
    if effects.len() < 2 {
        return None;
    }
    let views = effects
        .iter()
        .map(damage_fanout_view)
        .collect::<Option<Vec<_>>>()?;
    let source_key = |source: Option<&ChooseSpec>| match source.map(ChooseSpec::unhinted) {
        None => ChooseSpec::Source,
        Some(spec) => spec.clone(),
    };
    let (first_source, first_amount, _) = &views[0];
    if views.iter().any(|(source, amount, _)| {
        source_key(*source) != source_key(*first_source) || amount.unhinted() != first_amount.unhinted()
    }) {
        return None;
    }
    let (amount, None) = describe_damage_amount_clause(first_amount) else {
        return None;
    };
    // Take the subject from a clause whose source is explicit, so a tagged
    // trigger source keeps its pronoun ("it deals").
    let subject_index = views.iter().position(|(source, _, _)| source.is_some()).unwrap_or(0);
    let rendered = describe_effect(&effects[subject_index]);
    let (subject, _) = rendered.trim().split_once(" deals ")?;
    if subject.contains(',') || subject.contains(". ") {
        return None;
    }
    let recipients = views
        .iter()
        .map(|(_, _, recipient)| recipient.clone())
        .collect::<Vec<_>>();
    let recipients = join_coordinated_parts(&recipients)?;
    Some(format!("{subject} deals {amount} to {recipients}"))
}

fn describe_coordinated_damage(effects: &[Effect]) -> Option<String> {
    let mut views = effects
        .iter()
        .map(coordinated_damage_view)
        .collect::<Option<Vec<_>>>()?;
    if views.len() < 2 {
        return None;
    }
    let (first_source, first_damage) = views.remove(0);
    if views.iter().any(|(source, damage)| {
        source.map(ChooseSpec::unhinted) != first_source.map(ChooseSpec::unhinted)
            || damage.source_is_combat != first_damage.source_is_combat
            || damage.unpreventable != first_damage.unpreventable
    }) {
        return None;
    }

    if let [(_, second_damage)] = views.as_slice()
        && let Value::HalfRoundedDown(rounded_inner) = second_damage.amount.unhinted()
        && let Value::Add(left, right) = rounded_inner.unhinted()
    {
        let rounded_basis = match (left.unhinted(), right.unhinted()) {
            (basis, Value::Fixed(1)) | (Value::Fixed(1), basis) => Some(basis.unhinted()),
            _ => None,
        };
        if rounded_basis == Some(first_damage.amount.unhinted()) {
            let first_clause = describe_effect(&effects[0])
                .trim()
                .trim_end_matches('.')
                .to_string();
            if let Some((first_head, where_x)) = first_clause.rsplit_once(", where X is ") {
                return Some(format!(
                    "{first_head} and half X damage, rounded up, to {}, where X is {where_x}",
                    describe_damage_target(&second_damage.target)
                ));
            }
            if let Some(where_x) = describe_where_x_basis(&first_damage.amount) {
                return Some(format!(
                    "{first_clause} and half X damage, rounded up, to {}, where X is {where_x}",
                    describe_damage_target(&second_damage.target)
                ));
            }
        }
    }

    let mut parts = vec![
        describe_effect(&effects[0])
            .trim()
            .trim_end_matches('.')
            .to_string(),
    ];
    for (_, damage) in views {
        let (amount, where_x) = describe_damage_amount_clause(&damage.amount);
        let mut part = format!("{amount} to {}", describe_choose_spec(&damage.target));
        if let Some(where_x) = where_x {
            part.push_str(&format!(", where X is {where_x}"));
        }
        parts.push(part);
    }
    join_coordinated_parts(&parts)
}

/// "Rupture deals damage equal to that creature's power to each creature
/// without flying and each player": one damage amount fanned out to an
/// object set and to every player.
fn describe_coordinated_each_object_and_each_player_damage(effects: &[Effect]) -> Option<String> {
    let [objects, players] = effects else {
        return None;
    };
    let each = unwrap_basic_tag_wrappers(objects)
        .downcast_ref::<crate::effects::DealDamageEachEffect>()?;
    let for_players =
        unwrap_basic_tag_wrappers(players).downcast_ref::<crate::effects::ForPlayersEffect>()?;
    let [player_damage] = for_players.effects.as_slice() else {
        return None;
    };
    let player_damage = unwrap_basic_tag_wrappers(player_damage)
        .downcast_ref::<crate::effects::DealDamageEffect>()?;
    if for_players.filter != PlayerFilter::Any
        || player_damage.amount.unhinted() != each.amount.unhinted()
        || !matches!(player_damage.target.base(), ChooseSpec::Player(PlayerFilter::IteratedPlayer))
        || player_damage.unpreventable
    {
        return None;
    }
    let rendered = describe_effect(objects);
    let (head, _) = rendered.trim().trim_end_matches('.').rsplit_once(" to ")?;
    let filter = strip_battlefield_zone_suffix(describe_for_each_filter(&each.filter));
    Some(format!("{head} to each {filter} and each player"))
}

fn coordinated_target_spec<'a>(effect: &'a Effect, family: &str) -> Option<&'a ChooseSpec> {
    let effect = unwrap_basic_tag_wrappers(effect);
    match family {
        "Destroy" => effect
            .downcast_ref::<crate::effects::DestroyEffect>()
            .map(|destroy| &destroy.spec)
            .or_else(|| {
                effect
                    .downcast_ref::<crate::effects::DestroyNoRegenerationEffect>()
                    .map(|destroy| &destroy.spec)
            }),
        "Exile" => effect
            .downcast_ref::<crate::effects::ExileEffect>()
            .filter(|exile| !exile.face_down)
            .map(|exile| &exile.spec)
            .or_else(|| {
                effect
                    .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
                    .filter(|moved| moved.zone == Zone::Exile)
                    .map(|moved| &moved.target)
            }),
        "ReturnFromGraveyardToHand" => effect
            .downcast_ref::<crate::effects::ReturnFromGraveyardToHandEffect>()
            .filter(|returned| !returned.random)
            .map(|returned| &returned.target),
        "ReturnFromGraveyardToBattlefield" => effect
            .downcast_ref::<crate::effects::MoveToZoneEffect>().and_then(crate::effect_text_shared::GraveyardReturn::from_move)
            .filter(|returned| returned.as_aura.is_none())
            .map(|returned| returned.target),
        "ReturnToHand" => effect
            .downcast_ref::<crate::effects::ReturnToHandEffect>()
            .map(|returned| &returned.spec),
        "Tap" => effect
            .downcast_ref::<crate::effects::TapEffect>()
            .map(|tap| &tap.target),
        "Untap" => effect
            .downcast_ref::<crate::effects::UntapEffect>()
            .map(|untap| &untap.target),
        _ => None,
    }
}

fn split_rendered_coordinated_target(
    effect: &Effect,
    verb: &str,
    spec: &ChooseSpec,
) -> Option<(String, String)> {
    let rendered = describe_effect(effect);
    let body = rendered.trim().trim_end_matches('.').strip_prefix(verb)?;
    let body = body.strip_prefix(' ')?;
    let candidates = [
        describe_choose_spec_without_graveyard_zone(spec),
        describe_choose_spec(spec),
    ];
    candidates.into_iter().find_map(|target| {
        body.strip_prefix(&target)
            .map(|suffix| (target, suffix.to_string()))
    })
}

fn describe_coordinated_same_action(
    effects: &[Effect],
    family: &str,
    verb: &str,
) -> Option<String> {
    // "untap it and all Samurai you control" (Godo): a bookkeeping tag of
    // the next member's matched objects is not an authored action.
    let effects = effects
        .iter()
        .filter(|effect| {
            unwrap_basic_tag_wrappers(effect)
                .downcast_ref::<crate::effects::TagMatchingObjectsEffect>()
                .is_none()
        })
        .collect::<Vec<_>>();
    if effects.len() < 2 {
        return None;
    }
    let mut targets = Vec::with_capacity(effects.len());
    let mut shared_suffix = None;
    for effect in effects {
        let spec = coordinated_target_spec(effect, family)?;
        // Each member's rider names the whole coordinated set ("They can't
        // be regenerated", Plague Spores).
        let (target, suffix) = with_coordinated_plural_action_subject(
            || split_rendered_coordinated_target(effect, verb, spec),
        )?;
        if let Some(expected) = &shared_suffix {
            if expected != &suffix {
                return None;
            }
        } else {
            shared_suffix = Some(suffix);
        }
        targets.push(target);
    }
    let suffix = shared_suffix.unwrap_or_default();
    Some(format!(
        "{verb} {}{}",
        join_coordinated_parts(&targets)?,
        suffix
    ))
}

/// Coordinate bulk returns that share the same owner-hand destination while
/// retaining the distinct source zones carried by each filter.
fn describe_coordinated_return_to_hand_shared_destination(effects: &[Effect]) -> Option<String> {
    if effects.len() < 2 {
        return None;
    }

    let mut subjects = Vec::with_capacity(effects.len());
    let mut shared_destination: Option<String> = None;
    for effect in effects {
        let returned = unwrap_basic_tag_wrappers(effect)
            .downcast_ref::<crate::effects::ReturnToHandEffect>()?;
        let ChooseSpec::All(filter) = &returned.spec else {
            return None;
        };
        let destination = owner_hand_phrase_for_spec(&returned.spec).to_string();
        if shared_destination
            .as_ref()
            .is_some_and(|expected| expected != &destination)
        {
            return None;
        }
        shared_destination.get_or_insert(destination.clone());

        let spans_every_graveyard = filter.zone == Some(Zone::Graveyard)
            && filter.owner.is_none()
            && !filter.single_graveyard;
        let rendered = if spans_every_graveyard {
            with_return_spanning_every_graveyard(|| describe_effect(effect))
        } else {
            describe_effect(effect)
        };
        let suffix = format!(" to {destination}");
        let mut subject = rendered
            .trim()
            .trim_end_matches('.')
            .strip_prefix("Return ")?
            .strip_suffix(&suffix)?
            .to_string();
        match filter.zone {
            Some(Zone::Battlefield) if !subject.contains("battlefield") => {
                subject.push_str(" on the battlefield");
            }
            _ => {}
        }
        subjects.push(subject);
    }

    Some(format!(
        "Return {} to {}",
        join_coordinated_parts(&subjects)?,
        shared_destination?
    ))
}

/// Preserve the single authored move represented by the compiler as one
/// executable bulk move per source zone.
fn describe_coordinated_owned_commanders_to_hand(effects: &[Effect]) -> Option<String> {
    let [command_effect, graveyard_effect] = effects else {
        return None;
    };
    let expected = ObjectFilter::default()
        .owned_by(PlayerFilter::You)
        .commander();
    for (effect, expected_zone) in [
        (command_effect, Zone::Command),
        (graveyard_effect, Zone::Graveyard),
    ] {
        let returned = unwrap_basic_tag_wrappers(effect)
            .downcast_ref::<crate::effects::ReturnToHandEffect>()?;
        if returned.actor_surface.is_some()
            || returned.destination_player_surface.is_some()
            || returned.exiled_with_source_surface.is_some()
            || returned.set_quantifier_surface.is_some()
            || returned.set_reference_surface.is_some()
        {
            return None;
        }
        let ChooseSpec::All(filter) = &returned.spec else {
            return None;
        };
        let mut semantic_filter = filter.clone();
        if semantic_filter.zone != Some(expected_zone) {
            return None;
        }
        semantic_filter.zone = None;
        if semantic_filter != expected {
            return None;
        }
    }

    Some(
        "Put all commanders you own from the command zone and from your graveyard into your hand"
            .to_string(),
    )
}

pub(super) fn describe_joint_player_sacrifice_loop(
    action: &crate::effects::ForPlayersEffect,
) -> Option<String> {
    if action.sequential || action.starting_with_controller || action.stop_after_first_happened {
        return None;
    }
    let PlayerFilter::Excluding { base, excluded } = &action.filter else {
        return None;
    };
    let PlayerFilter::Excluding {
        base: others,
        excluded: other,
    } = excluded.as_ref()
    else {
        return None;
    };
    if **base != PlayerFilter::Any || **others != PlayerFilter::NotYou {
        return None;
    }
    let description = match action.effects.as_slice() {
        [effect] => {
            let sacrifice = sacrifice_view(effect)?;
            if *sacrifice.player != PlayerFilter::IteratedPlayer {
                return None;
            }
            describe_sacrifice_effect(sacrifice)
        }
        [choose, effect] => {
            let choose = choose.downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
            let sacrifice = sacrifice_view(effect)?;
            if choose.chooser != PlayerFilter::IteratedPlayer
                || *sacrifice.player != PlayerFilter::IteratedPlayer
            {
                return None;
            }
            describe_choose_then_sacrifice(choose, sacrifice)?
        }
        _ => return None,
    };
    let object = description.strip_prefix("that player sacrifices ")?;
    let object = object.strip_suffix(" of their choice").unwrap_or(object);
    Some(format!(
        "You and {} each sacrifice {object}",
        describe_player_filter(other)
    ))
}

fn describe_coordinated_joint_player_sacrifices(effects: &[Effect]) -> Option<String> {
    let [choose_you, sacrifice_you, choose_other, sacrifice_other] = effects else {
        return None;
    };
    let choose_you = choose_you.downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    let choose_other = choose_other.downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    let you = describe_choose_then_sacrifice(choose_you, sacrifice_view(sacrifice_you)?)?;
    let other = describe_choose_then_sacrifice(choose_other, sacrifice_view(sacrifice_other)?)?;
    let object = you.strip_prefix("you sacrifice ")?;
    let other_object = other
        .strip_prefix("that player sacrifices ")
        .or_else(|| other.strip_prefix("target opponent sacrifices "))?;
    let other_object = other_object
        .strip_suffix(" of their choice")
        .unwrap_or(other_object);
    if object != other_object {
        return None;
    }
    let other_player = if other.starts_with("target opponent ") {
        "target opponent"
    } else {
        "that player"
    };
    Some(format!("You and {other_player} each sacrifice {object}"))
}

pub(super) fn coordinated_graveyard_to_hand_view(
    effect: &Effect,
) -> Option<(String, String, String)> {
    let returned = structural_unwrap_render_wrappers(effect)
        .downcast_ref::<crate::effects::ReturnFromGraveyardToHandEffect>()?;
    if returned.random || !returned.target.is_target() {
        return None;
    }
    let owner = graveyard_owner_from_spec(&returned.target)?;
    let target = describe_choose_spec_without_graveyard_zone(&returned.target);
    let from = returned
        .graveyard_player_surface
        .as_ref()
        .map(|player| format!("{} graveyard", describe_possessive_player_filter(player)))
        .unwrap_or_else(|| match &owner {
            Some(owner) => format!(
                "{} graveyard",
                describe_possessive_graveyard_owner_filter(owner)
            ),
            None => "a graveyard".to_string(),
        });
    let to = returned
        .destination_player_surface
        .as_ref()
        .map(|player| format!("{} hand", describe_possessive_player_filter(player)))
        .unwrap_or_else(|| match &owner {
            Some(owner) => format!("{} hand", describe_possessive_player_filter(owner)),
            None => owner_hand_phrase_for_spec(&returned.target).to_string(),
        });
    Some((target, from, to))
}

/// Several independently targeted cards returned from the same graveyard to
/// the same hand are one coordinated action, not an ordered sentence list.
fn describe_coordinated_graveyard_to_hand(effects: &[Effect]) -> Option<String> {
    if effects.len() < 2 {
        return None;
    }
    let mut targets = Vec::with_capacity(effects.len());
    let mut shared_route: Option<(String, String)> = None;
    for effect in effects {
        let (target, from, to) = coordinated_graveyard_to_hand_view(effect)?;
        if let Some((expected_from, expected_to)) = &shared_route {
            if expected_from != &from || expected_to != &to {
                return None;
            }
        } else {
            shared_route = Some((from, to));
        }
        targets.push(target);
    }
    let (from, to) = shared_route?;
    Some(format!(
        "Return {} from {from} to {to}",
        join_coordinated_parts(&targets)?
    ))
}

fn coordinated_pt_component(value: &Value) -> (String, Option<String>, bool) {
    match value.unhinted() {
        Value::Fixed(value) => (
            describe_signed_value(&Value::Fixed(*value)),
            None,
            *value < 0,
        ),
        Value::X => ("+X".to_string(), None, false),
        Value::XTimes(factor) if *factor < 0 => ("-X".to_string(), None, true),
        Value::XTimes(_) => ("+X".to_string(), None, false),
        Value::Scaled(inner, factor) if *factor < 0 => (
            "-X".to_string(),
            Some(describe_where_x_basis(inner).unwrap_or_else(|| describe_value(inner))),
            true,
        ),
        dynamic => (
            "+X".to_string(),
            Some(describe_where_x_basis(dynamic).unwrap_or_else(|| describe_value(dynamic))),
            false,
        ),
    }
}

fn describe_coordinated_pt_modifiers(effects: &[Effect], leading_duration: bool) -> Option<String> {
    let modifiers = effects
        .iter()
        .map(|effect| {
            unwrap_basic_tag_wrappers(effect)
                .downcast_ref::<crate::effects::ModifyPowerToughnessEffect>()
        })
        .collect::<Option<Vec<_>>>()?;
    let first = modifiers.first()?;
    if modifiers.len() < 2
        || modifiers
            .iter()
            .any(|modifier| modifier.duration != first.duration)
    {
        return None;
    }
    let duration = describe_until(&first.duration);
    if duration.is_empty() {
        return None;
    }

    let mut where_x = None;
    let mut parts = Vec::with_capacity(modifiers.len());
    for modifier in modifiers {
        let (mut power, power_basis, power_negative) = coordinated_pt_component(&modifier.power);
        let (mut toughness, toughness_basis, toughness_negative) =
            coordinated_pt_component(&modifier.toughness);
        if matches!(modifier.power.unhinted(), Value::Fixed(0)) && toughness_negative {
            power = "-0".to_string();
        }
        if matches!(modifier.toughness.unhinted(), Value::Fixed(0)) && power_negative {
            toughness = "-0".to_string();
        }
        for basis in [power_basis, toughness_basis].into_iter().flatten() {
            if let Some(expected) = &where_x {
                if expected != &basis {
                    return None;
                }
            } else {
                where_x = Some(basis);
            }
        }
        let target = describe_choose_spec(&modifier.target);
        let verb = if choose_spec_is_plural(&modifier.target) {
            "get"
        } else {
            "gets"
        };
        let suffix = if leading_duration {
            String::new()
        } else {
            format!(" {duration}")
        };
        parts.push(format!("{target} {verb} {power}/{toughness}{suffix}"));
    }
    let mut rendered = join_coordinated_parts(&parts)?;
    if leading_duration {
        rendered = format!("{}, {}", capitalize_first(&duration), rendered);
    }
    if let Some(where_x) = where_x {
        rendered.push_str(&format!(", where X is {where_x}"));
    }
    Some(rendered)
}

fn apply_continuous_actions_match(
    first: &crate::effects::ApplyContinuousEffect,
    other: &crate::effects::ApplyContinuousEffect,
) -> bool {
    first.modification == other.modification
        && first.additional_modifications == other.additional_modifications
        && first.runtime_modifications == other.runtime_modifications
        && first.until == other.until
        && first.condition == other.condition
        && first.source_type == other.source_type
        && first.type_retention_surface == other.type_retention_surface
        && first.animation_pt_surface == other.animation_pt_surface
        && first.animation_duration_surface == other.animation_duration_surface
        && first.lock_filter_at_resolution == other.lock_filter_at_resolution
        && first.resolve_set_pt_values_at_resolution == other.resolve_set_pt_values_at_resolution
        && first.require_creature_target == other.require_creature_target
}

/// Render one typed coordinated predicate shared by independently selected
/// subjects. This is intentionally gated on identical continuous actions;
/// serial modifiers such as Blue Dragon retain one predicate per target.
fn describe_coordinated_shared_continuous_action(effects: &[Effect]) -> Option<String> {
    let applies = effects
        .iter()
        .map(coordinated_apply_continuous)
        .collect::<Option<Vec<_>>>()?;
    let first = *applies.first()?;
    if applies.len() < 2
        || applies
            .iter()
            .skip(1)
            .any(|other| !apply_continuous_actions_match(first, other))
    {
        return None;
    }

    let subjects = applies
        .iter()
        .map(|apply| describe_apply_continuous_target(apply).0)
        .collect::<Vec<_>>();
    if subjects.iter().any(String::is_empty) || subjects.windows(2).any(|pair| pair[0] == pair[1]) {
        return None;
    }
    let clauses = describe_apply_continuous_clauses(first, true);
    if clauses.is_empty() {
        return None;
    }
    let marker = if clauses.iter().all(|clause| clause.starts_with("gain ")) {
        "both"
    } else {
        "each"
    };
    let mut action = join_with_and(&clauses);
    if let Some(tail) = describe_apply_continuous_tail(first) {
        action.push(' ');
        action.push_str(&tail);
    }
    Some(format!(
        "{} {marker} {action}",
        capitalize_first(&join_coordinated_parts(&subjects)?)
    ))
}

fn describe_coordinated_shared_cant_be_blocked(effects: &[Effect]) -> Option<String> {
    if effects.len() < 2 {
        return None;
    }
    let mut subjects = Vec::with_capacity(effects.len());
    let mut index = 0;
    while index < effects.len() {
        let effect = &effects[index];
        let (rendered, consumed) = if let Some(cant) =
            unwrap_basic_tag_wrappers(effect).downcast_ref::<crate::effects::CantEffect>()
        {
            if cant.duration != Until::EndOfTurn
                || !matches!(&cant.restriction, crate::effect::Restriction::BeBlocked(_))
            {
                return None;
            }
            (describe_effect(effect), 1)
        } else {
            let pair = effects.get(index..index + 2)?;
            let cant =
                unwrap_basic_tag_wrappers(&pair[1]).downcast_ref::<crate::effects::CantEffect>()?;
            if cant.duration != Until::EndOfTurn
                || !matches!(&cant.restriction, crate::effect::Restriction::BeBlocked(_))
                || unwrap_basic_tag_wrappers(&pair[0])
                    .downcast_ref::<crate::effects::TargetOnlyEffect>()
                    .is_none()
            {
                return None;
            }
            (describe_effect_list(pair), 2)
        };
        let subject = rendered
            .trim()
            .trim_end_matches('.')
            .strip_suffix(" can't be blocked this turn")?;
        subjects.push(subject.to_string());
        index += consumed;
    }
    Some(format!(
        "{} can't be blocked this turn",
        join_coordinated_parts(&subjects)?
    ))
}

fn coordinated_apply_continuous(effect: &Effect) -> Option<&crate::effects::ApplyContinuousEffect> {
    unwrap_basic_tag_wrappers(effect).downcast_ref::<crate::effects::ApplyContinuousEffect>()
}

fn coordinated_effect_tag(effect: &Effect) -> Option<&TagKey> {
    if let Some(with_id) = effect.downcast_ref::<crate::effects::WithIdEffect>() {
        return coordinated_effect_tag(&with_id.effect);
    }
    if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
        return Some(&tagged.tag);
    }
    if let Some(tagged) = effect.downcast_ref::<crate::effects::TagAllEffect>() {
        return Some(&tagged.tag);
    }
    None
}

/// Render one authored target shared by a temporary ability grant and a
/// power/toughness modification.
///
/// The compiler must declare the target once so the two continuous effects do
/// not become independently assignable.  That declaration is lowering
/// bookkeeping, not an instruction to print "choose ... then".  Rebuild the
/// older direct-target/tagged-followup view only for rendering after proving
/// that both consumers use the declaration's exact tag and duration.
pub(super) fn describe_shared_declared_target_grant_then_pt_pump(
    target_effect: &Effect,
    grant_effect: &Effect,
    pump_effect: &Effect,
) -> Option<String> {
    let target_only = unwrap_basic_tag_wrappers(target_effect)
        .downcast_ref::<crate::effects::TargetOnlyEffect>()?;
    let target_tag = coordinated_effect_tag(target_effect)?;
    let grant_tag = coordinated_effect_tag(grant_effect)?;
    let pump_tag = coordinated_effect_tag(pump_effect);
    let grant = coordinated_apply_continuous(grant_effect)?;
    let pump = coordinated_apply_continuous(pump_effect)?;
    let ChooseSpec::Tagged(grant_target_tag) = grant.target_spec.as_ref()?.base() else {
        return None;
    };
    let ChooseSpec::Tagged(pump_target_tag) = pump.target_spec.as_ref()?.base() else {
        return None;
    };
    if target_only.explicit_declaration
        || target_only.chooser.is_some()
        || exact_single_target_object_filter(&target_only.target).is_none()
        || grant_target_tag != target_tag
        || (pump_target_tag != target_tag && pump_target_tag != grant_tag)
        || grant.until != pump.until
        || grant.until == Until::Forever
        || grant.target != pump.target
        || !matches!(
            grant.target,
            crate::continuous::EffectTarget::Source
                | crate::continuous::EffectTarget::AllPermanents
        )
        || grant.condition.is_some()
        || pump.condition.is_some()
        || grant.source_type.is_some()
        || pump.source_type.is_some()
        || grant.source_reference_surface.is_some()
        || pump.source_reference_surface.is_some()
        || grant.set_quantifier_surface.is_some()
        || pump.set_quantifier_surface.is_some()
        || grant.type_retention_surface.is_some()
        || pump.type_retention_surface.is_some()
        || grant.animation_pt_surface.is_some()
        || pump.animation_pt_surface.is_some()
        || grant.animation_duration_surface.is_some()
        || pump.animation_duration_surface.is_some()
        || grant.lock_filter_at_resolution
        || pump.lock_filter_at_resolution
        || grant.resolve_set_pt_values_at_resolution
        || pump.resolve_set_pt_values_at_resolution
        || grant.require_creature_target
        || grant.grant_only_if_absent
        || !pump.require_creature_target
        || !grant.runtime_modifications.is_empty()
        || pump.modification.is_some()
        || !pump.additional_modifications.is_empty()
        || !matches!(
            pump.runtime_modifications.as_slice(),
            [crate::effects::continuous::RuntimeModification::ModifyPowerToughness { .. }]
        )
    {
        return None;
    }
    if !grant
        .modification
        .iter()
        .chain(grant.additional_modifications.iter())
        .all(|modification| matches!(modification, crate::continuous::Modification::AddAbility(_)))
        || grant.modification.is_none()
    {
        return None;
    }

    let mut direct_grant = grant.clone();
    direct_grant.target_spec = Some(target_only.target.clone());
    let mut linked_pump = pump.clone();
    linked_pump.target_spec = Some(ChooseSpec::Tagged(grant_tag.clone()));
    let linked_pump = Effect::new(linked_pump);
    let linked_pump = if let Some(pump_tag) = pump_tag {
        linked_pump.tag(pump_tag.clone())
    } else {
        linked_pump
    };
    let render_only = Effect::new(crate::effects::SequenceEffect::coordinated(vec![
        Effect::new(direct_grant).tag(grant_tag.clone()),
        linked_pump,
    ]));
    let rendered = describe_effect(&render_only);
    if rendered.is_empty()
        || rendered.to_ascii_lowercase().starts_with("choose ")
        || rendered.to_ascii_lowercase().contains(", then ")
    {
        return None;
    }

    // The generic continuous-effect coordinator preserves a leading shared
    // duration and an Oxford comma. This exact matcher has already proved
    // that the grant and pump share one declared target and one trailing
    // duration, so restore the authored single-subject surface here.
    let rendered = rendered
        .strip_prefix("Until end of turn, ")
        .unwrap_or(&rendered);
    Some(capitalize_first(&rendered))
}

/// Render a temporary keyword grant and mana-value pump that share one
/// explicitly declared creature target.
///
/// Lowering tags the declared target, then tags the grant's affected object so
/// both the pump target and its `ManaValueOf` basis resolve through that exact
/// chain at execution time. Requiring every typed link lets us factor the
/// common target and duration without turning independently introduced
/// targets into one.
pub(super) fn describe_shared_target_trample_mana_value_pump(
    target_effect: &Effect,
    first_effect: &Effect,
    second_effect: &Effect,
) -> Option<String> {
    let target_only = unwrap_basic_tag_wrappers(target_effect)
        .downcast_ref::<crate::effects::TargetOnlyEffect>()?;
    let target_tag = coordinated_effect_tag(target_effect)?;
    let first = coordinated_apply_continuous(first_effect)?;
    let second = coordinated_apply_continuous(second_effect)?;
    let first_target = first.target_spec.as_ref()?;
    let second_target = second.target_spec.as_ref()?;
    let target_filter = exact_single_target_object_filter(&target_only.target)?;
    let first_tag = coordinated_effect_tag(first_effect)?;
    let ChooseSpec::Tagged(first_target_tag) = first_target.base() else {
        return None;
    };
    let ChooseSpec::Tagged(second_target_tag) = second_target.base() else {
        return None;
    };

    if target_only.explicit_declaration
        || target_only.chooser.is_some()
        || first.until != Until::EndOfTurn
        || second.until != Until::EndOfTurn
        || first_target.is_target()
        || second_target.is_target()
        || first_target_tag != target_tag
        || (second_target_tag != target_tag && second_target_tag != first_tag)
        || target_filter.card_types.as_slice() != [CardType::Creature]
        || first.condition.is_some()
        || second.condition.is_some()
        || first.source_type.is_some()
        || second.source_type.is_some()
        || first.source_reference_surface.is_some()
        || second.source_reference_surface.is_some()
        || first.set_quantifier_surface.is_some()
        || second.set_quantifier_surface.is_some()
        || first.type_retention_surface.is_some()
        || second.type_retention_surface.is_some()
        || first.animation_pt_surface.is_some()
        || second.animation_pt_surface.is_some()
        || first.animation_duration_surface.is_some()
        || second.animation_duration_surface.is_some()
        || first.lock_filter_at_resolution
        || second.lock_filter_at_resolution
        || first.resolve_set_pt_values_at_resolution
        || second.resolve_set_pt_values_at_resolution
        || !first.additional_modifications.is_empty()
        || !second.additional_modifications.is_empty()
        || !first.runtime_modifications.is_empty()
        || second.modification.is_some()
    {
        return None;
    }
    let Some(crate::continuous::Modification::AddAbility(ability)) = &first.modification else {
        return None;
    };
    if ability.id() != crate::static_abilities::StaticAbilityId::Trample {
        return None;
    }
    let [
        crate::effects::continuous::RuntimeModification::ModifyPowerToughness { power, toughness },
    ] = second.runtime_modifications.as_slice()
    else {
        return None;
    };
    let Value::ManaValueOf(basis) = power.unhinted() else {
        return None;
    };
    if !matches!(toughness.unhinted(), Value::Fixed(0))
        || !matches!(basis.base(), ChooseSpec::Tagged(tag) if tag == second_target_tag)
    {
        return None;
    }

    Some(format!(
        "{} gains trample and gets +X/+0 until end of turn, where X is that creature's mana value",
        capitalize_first(&describe_choose_spec(&target_only.target))
    ))
}

fn coordinated_apply_targets_previous(
    previous_effect: &Effect,
    current_effect: &Effect,
    previous: &crate::effects::ApplyContinuousEffect,
    current: &crate::effects::ApplyContinuousEffect,
) -> bool {
    // A later tagged wrapper can still be a continuation of the previous
    // modification: lowering tags each step so subsequent clauses can refer
    // to its result. Honor that explicit back-reference before distinguishing
    // independently introduced target slots by their wrapper tags.
    if let Some(previous_tag) = coordinated_effect_tag(previous_effect)
        && current
            .target_spec
            .as_ref()
            .is_some_and(|spec| choose_spec_references_exact_tag(spec, previous_tag))
    {
        return true;
    }

    let previous_introduces_target = previous
        .target_spec
        .as_ref()
        .is_some_and(ChooseSpec::is_target);
    let current_introduces_target = current
        .target_spec
        .as_ref()
        .is_some_and(ChooseSpec::is_target);
    if previous_introduces_target && current_introduces_target {
        // Repeating an explicit target phrase introduces another target slot,
        // even when the two filters are textually identical. A shared subject
        // is lowered as Source/Tagged (or as the explicit back-reference
        // handled above), so it must not take this branch. Equal wrapper tags
        // are the one structural proof that both explicit specs name the same
        // already-introduced slot.
        return matches!(
            (
                coordinated_effect_tag(previous_effect),
                coordinated_effect_tag(current_effect),
            ),
            (Some(previous_tag), Some(current_tag)) if previous_tag == current_tag
        );
    }
    if let (Some(previous_spec), Some(current_spec)) =
        (previous.target_spec.as_ref(), current.target_spec.as_ref())
        && previous_spec.unhinted() == current_spec.unhinted()
    {
        return true;
    }
    if let (Some(previous_filter), Some(current_filter)) = (
        apply_continuous_filter(previous),
        apply_continuous_filter(current),
    ) && previous_filter == current_filter
    {
        return true;
    }
    previous.target_spec.is_none()
        && current.target_spec.is_none()
        && previous.target == current.target
}

fn split_coordinated_duration(rendered: &str, duration: &Until) -> Option<(String, String)> {
    let duration = describe_until(duration);
    if duration.is_empty() {
        return None;
    }
    let rendered = rendered.trim().trim_end_matches('.');
    let leading_prefix = format!("{}, ", capitalize_first(&duration));
    if let Some(body) = rendered.strip_prefix(&leading_prefix) {
        let (body, trailing) = body
            .rsplit_once(", where X is ")
            .map(|(body, basis)| (body, format!(", where X is {basis}")))
            .unwrap_or((body, String::new()));
        return Some((capitalize_first(body), trailing));
    }
    let needle = format!(" {duration}");
    let duration_idx = rendered.rfind(&needle)?;
    let trailing = &rendered[duration_idx + needle.len()..];
    if !trailing.is_empty() && !trailing.starts_with(", where X is ") {
        return None;
    }
    Some((rendered[..duration_idx].to_string(), trailing.to_string()))
}

fn coordinated_apply_prefers_where_x(apply: &crate::effects::ApplyContinuousEffect) -> bool {
    let modification_prefers_where_x =
        |modification: &crate::continuous::Modification| match modification {
            crate::continuous::Modification::SetPowerToughness {
                power, toughness, ..
            } => value_prefers_where_x(power) || value_prefers_where_x(toughness),
            crate::continuous::Modification::SetPower { value, .. }
            | crate::continuous::Modification::SetToughness { value, .. } => {
                value_prefers_where_x(value)
            }
            _ => false,
        };
    let runtime_prefers_where_x =
        |modification: &crate::effects::continuous::RuntimeModification| match modification {
            crate::effects::continuous::RuntimeModification::ModifyPowerToughness {
                power,
                toughness,
            } => value_prefers_where_x(power) || value_prefers_where_x(toughness),
            crate::effects::continuous::RuntimeModification::ModifyPower { value }
            | crate::effects::continuous::RuntimeModification::ModifyToughness { value } => {
                value_prefers_where_x(value)
            }
            _ => false,
        };

    apply.target_spec.as_ref().is_some_and(|spec|
        choose_spec_dynamic_count_value_where_clause(spec).is_some())
        || apply
        .modification
        .as_ref()
        .is_some_and(modification_prefers_where_x)
        || apply
            .additional_modifications
            .iter()
            .any(modification_prefers_where_x)
        || apply
            .runtime_modifications
            .iter()
            .any(runtime_prefers_where_x)
}

fn trailing_where_x_clause(rendered: &str) -> Option<String> {
    let (_, basis) = rendered
        .trim()
        .trim_end_matches('.')
        .rsplit_once(", where X is ")?;
    (!basis.trim().is_empty()).then(|| format!(", where X is {basis}"))
}

/// Preserve independently introduced target slots when a coordinated clause
/// applies a different power/toughness modifier to each one. Each child keeps
/// its own target and count surface; only the common duration is factored out.
fn describe_coordinated_independent_apply_pt_modifiers(
    effects: &[Effect],
    leading_duration: bool,
) -> Option<String> {
    if effects.len() < 2 {
        return None;
    }
    let applies = effects
        .iter()
        .map(coordinated_apply_continuous)
        .collect::<Option<Vec<_>>>()?;
    let first = *applies.first()?;
    let duration = &first.until;
    let duration_text = describe_until(duration);
    if duration_text.is_empty()
        || applies.iter().any(|apply| {
            apply.until != *duration
                || apply.condition.is_some()
                || apply.modification.is_some()
                || !apply.additional_modifications.is_empty()
                || !matches!(
                    apply.runtime_modifications.as_slice(),
                    [crate::effects::continuous::RuntimeModification::ModifyPowerToughness { .. }]
                )
                || !apply.target_spec.as_ref().is_some_and(|spec| {
                    spec.is_target() && matches!(spec.base(), ChooseSpec::Object(_))
                })
                || describe_apply_continuous_tail(apply).as_deref() != Some(duration_text.as_str())
        })
    {
        return None;
    }

    // Distinct wrapper tags are lowering's durable identity for the separate
    // target groups. Reject a continuation that refers back to an earlier
    // group, since that belongs in the same-object compactor below.
    let tags = effects
        .iter()
        .map(coordinated_effect_tag)
        .collect::<Option<Vec<_>>>()?;
    for (index, tag) in tags.iter().enumerate() {
        if tags[..index].iter().any(|previous| previous == tag) {
            return None;
        }
    }
    if effects
        .windows(2)
        .zip(applies.windows(2))
        .any(|(effect_pair, apply_pair)| {
            coordinated_apply_targets_previous(
                &effect_pair[0],
                &effect_pair[1],
                apply_pair[0],
                apply_pair[1],
            )
        })
    {
        return None;
    }

    let mut parts = Vec::with_capacity(effects.len());
    let mut shared_trailing: Option<String> = None;
    for effect in effects {
        let rendered = describe_effect(effect);
        let (head, trailing) = split_coordinated_duration(&rendered, duration)?;
        if head.contains(". ") {
            return None;
        }
        if shared_trailing
            .as_ref()
            .is_some_and(|expected| expected != &trailing)
        {
            return None;
        }
        shared_trailing.get_or_insert(trailing);
        parts.push(head);
    }
    let body = join_coordinated_parts(&parts)?;
    let trailing = shared_trailing.unwrap_or_default();
    let rendered = if leading_duration {
        format!(
            "{}, {}{trailing}",
            capitalize_first(&duration_text),
            lowercase_first(&body)
        )
    } else {
        format!("{body} {duration_text}{trailing}")
    };
    Some(capitalize_first(&rendered))
}

fn describe_coordinated_same_object_modifiers(
    effects: &[Effect],
    leading_duration: bool,
) -> Option<String> {
    if effects.len() < 2 {
        return None;
    }
    let applies = effects
        .iter()
        .map(coordinated_apply_continuous)
        .collect::<Option<Vec<_>>>()?;
    let first = *applies.first()?;
    let duration = &first.until;
    let duration_text = describe_until(duration);
    if duration_text.is_empty()
        || applies.iter().any(|apply| {
            apply.until != *duration
                || apply.condition.is_some()
                || describe_apply_continuous_tail(apply).as_deref() != Some(duration_text.as_str())
        })
    {
        return None;
    }

    // The leading-animation parser retains the grammatical coordination, but
    // lowering currently repeats its resolved target specification on the
    // implicit "loses"/"gains" continuations. That is still one authored
    // subject when the typed leading animation is followed only by ability
    // changes to the identical target. Keep independently authored target
    // clauses on the stricter tag/reference path below.
    let lowered_leading_animation_subject = leading_duration
        && first.animation_duration_surface
            == Some(ironsmith_core::AnimationDurationSurface::Leading)
        && first.target_spec.is_some()
        && applies.iter().skip(1).all(|apply| {
            apply.target_spec.as_ref().map(ChooseSpec::unhinted)
                == first.target_spec.as_ref().map(ChooseSpec::unhinted)
                && apply.additional_modifications.is_empty()
                && apply.modification.as_ref().is_none_or(|modification| {
                    matches!(
                        modification,
                        crate::continuous::Modification::AddAbility(_)
                            | crate::continuous::Modification::AddAbilityGeneric(_)
                            | crate::continuous::Modification::RemoveAbility(_)
                            | crate::continuous::Modification::RemoveAbilityGeneric { .. }
                            | crate::continuous::Modification::SetAbilities(_)
                    )
                })
                && apply.runtime_modifications.iter().all(|modification| {
                    matches!(
                        modification,
                        crate::effects::continuous::RuntimeModification::RemoveAllAbilities
                            | crate::effects::continuous::RuntimeModification::RemoveThisAbility
                    )
                })
                && (apply.modification.is_some() || !apply.runtime_modifications.is_empty())
        });
    if !lowered_leading_animation_subject
        && effects
            .windows(2)
            .zip(applies.windows(2))
            .any(|(effect_pair, apply_pair)| {
                !coordinated_apply_targets_previous(
                    &effect_pair[0],
                    &effect_pair[1],
                    apply_pair[0],
                    apply_pair[1],
                )
            })
    {
        return None;
    }

    // A leading land-animation effect already carries the authoritative
    // power/toughness, subtype, ability, type-retention, and duration
    // surfaces. Lowering may put a final same-object keyword grant in a
    // sibling effect so the runtime can resolve the reference explicitly.
    // Merge only those proven keyword continuations into a render-only clone;
    // decomposing the animation into layer clauses loses both the compact
    // "4/4 Elemental creature" surface and "It's still a land."
    if first.animation_pt_surface == Some(ironsmith_core::AnimationPtSurface::LeadingPowerToughness)
        && first.type_retention_surface.is_some()
        && applies.iter().skip(1).all(|apply| {
            apply.condition.is_none()
                && apply.additional_modifications.is_empty()
                && apply.runtime_modifications.is_empty()
                && apply.type_retention_surface.is_none()
                && apply.animation_pt_surface.is_none()
                && apply.animation_duration_surface.is_none()
                && matches!(
                    apply.modification.as_ref(),
                    Some(
                        crate::continuous::Modification::AddAbility(_)
                            | crate::continuous::Modification::AddAbilityGeneric(_)
                    )
                )
        })
    {
        let mut merged = first.clone();
        merged.additional_modifications.extend(
            applies
                .iter()
                .skip(1)
                .filter_map(|apply| apply.modification.clone()),
        );
        return describe_apply_continuous_effect(&merged);
    }

    // Only the first rendered child supplies the common subject/action head.
    // Later children are rebuilt from their typed continuous clauses below.
    // Requiring their fully rendered text to place the shared duration at the
    // end breaks quoted abilities whose text contains the same duration.
    // A shared set subject may retain its quantifier on the keyword child
    // after lowering. Carry it onto the common head only for identical filters.
    let mut shared_subject = first.clone();
    let inherit_each = first.set_quantifier_surface.is_none()
        && first.target_spec.is_none()
        && matches!(first.target, crate::continuous::EffectTarget::Filter(_))
        && applies.iter().skip(1).all(|apply| {
            apply.target == first.target
                && apply.target_spec.is_none()
                && apply
                    .set_quantifier_surface
                    .is_none_or(|surface| surface == ironsmith_core::SetQuantifierSurface::Each)
        })
        && applies.iter().skip(1).any(|apply| {
            apply.set_quantifier_surface == Some(ironsmith_core::SetQuantifierSurface::Each)
        });
    let first_rendered = if inherit_each {
        shared_subject.set_quantifier_surface = Some(ironsmith_core::SetQuantifierSurface::Each);
        describe_apply_continuous_effect(&shared_subject)?
    } else {
        describe_effect(&effects[0])
    };
    let (head, first_where_clause) = split_coordinated_duration(&first_rendered, duration)?;
    let mut where_clause: Option<String> = None;
    for (index, (effect, apply)) in effects.iter().zip(applies.iter()).enumerate() {
        if !coordinated_apply_prefers_where_x(apply) {
            continue;
        }
        let candidate = if index == 0 {
            (!first_where_clause.is_empty()).then(|| first_where_clause.clone())
        } else {
            trailing_where_x_clause(&describe_effect(effect))
        }?;
        if where_clause
            .as_ref()
            .is_some_and(|expected| expected != &candidate)
        {
            return None;
        }
        where_clause = Some(candidate);
    }
    let where_clause = where_clause.unwrap_or_default();
    if head.contains(". ") {
        return None;
    }
    let (_, plural_subject) = describe_apply_continuous_target(&shared_subject);
    let mut parts = vec![head];
    for apply in applies.iter().skip(1) {
        let clauses = describe_apply_continuous_clauses(apply, plural_subject);
        if clauses.is_empty() {
            return None;
        }
        parts.extend(clauses);
    }
    let body = join_coordinated_parts(&parts)?;
    let rendered = if leading_duration {
        format!(
            "{}, {}{where_clause}",
            capitalize_first(&duration_text),
            lowercase_first(&body)
        )
    } else {
        format!("{body} {duration_text}{where_clause}")
    };
    Some(capitalize_first(&rendered))
}

/// Render a permanent coordinated continuous-effect chain from one typed
/// subject. Unlike temporary modifiers, `Until::Forever` has no printable
/// duration suffix to factor out, so rebuild every predicate directly from
/// the typed modifications while retaining the first effect's subject.
fn describe_coordinated_permanent_same_object_modifiers(effects: &[Effect]) -> Option<String> {
    let (effects, declared_player_target) =
        if let Some(target_only) = effects.first().and_then(|effect| {
            unwrap_basic_tag_wrappers(effect).downcast_ref::<crate::effects::TargetOnlyEffect>()
        }) && let ChooseSpec::Target(inner) = target_only.target.unhinted()
            && let ChooseSpec::Player(player) = inner.unhinted()
        {
            (&effects[1..], Some(player))
        } else {
            (effects, None)
        };
    if effects.len() < 2 {
        return None;
    }
    let applies = effects
        .iter()
        .map(coordinated_apply_continuous)
        .collect::<Option<Vec<_>>>()?;
    if let Some(declared_player_target) = declared_player_target
        && applies.iter().any(|apply| {
            !matches!(
                apply_continuous_filter(apply).and_then(|filter| filter.controller.as_ref()),
                Some(PlayerFilter::Target(inner))
                    if inner.as_ref() == declared_player_target
            )
        })
    {
        return None;
    }
    if applies.iter().any(|apply| {
        apply.until != Until::Forever
            || apply.condition.is_some()
            || describe_apply_continuous_tail(apply).is_some()
    }) {
        return None;
    }
    if effects
        .windows(2)
        .zip(applies.windows(2))
        .any(|(effect_pair, apply_pair)| {
            !coordinated_apply_targets_previous(
                &effect_pair[0],
                &effect_pair[1],
                apply_pair[0],
                apply_pair[1],
            )
        })
    {
        return None;
    }

    let (subject, plural_subject) = describe_apply_continuous_target(applies[0]);
    if subject.is_empty() {
        return None;
    }
    // A leading-P/T animation is already one typed predicate: for example,
    // “becomes a 9/9 Construct artifact creature.” Decomposing that first
    // effect into layer-by-layer clauses exposes implementation details such
    // as subtype removal and type retention. Keep its specialized rendering
    // intact, then coordinate only the later same-object modifiers.
    if applies[0].animation_pt_surface
        == Some(ironsmith_core::AnimationPtSurface::LeadingPowerToughness)
    {
        let head = describe_effect(&effects[0])
            .trim()
            .trim_end_matches('.')
            .to_string();
        if head.is_empty() || head.contains(". ") {
            return None;
        }
        let mut parts = vec![head];
        for apply in applies.iter().skip(1) {
            let apply_clauses = describe_apply_continuous_clauses(apply, plural_subject);
            if apply_clauses.is_empty() {
                return None;
            }
            parts.extend(apply_clauses);
        }
        return Some(capitalize_first(&join_coordinated_parts(&parts)?));
    }
    // "it becomes a legendary creature named Mileva, the Stalwart, it has
    // base power and toughness 5/5, and it gains ..." (Tenth District Hero):
    // a named animation is one typed predicate; each later modifier of the
    // same object restates the pronoun subject, as printed.
    let names_animation = matches!(
        applies[0].modification,
        Some(
            crate::continuous::Modification::SetCardTypes(_)
                | crate::continuous::Modification::AddCardTypes(_)
        )
    ) && applies[0]
        .additional_modifications
        .iter()
        .any(|modification| matches!(modification, crate::continuous::Modification::SetName(_)));
    if names_animation {
        let head = describe_effect(&effects[0])
            .trim()
            .trim_end_matches('.')
            .to_string();
        if !head.is_empty() && !head.contains(". ") && head.contains(" named ") {
            let pronoun = if plural_subject { "they" } else { "it" };
            let mut parts = vec![head];
            let mut complete = true;
            for apply in applies.iter().skip(1) {
                let apply_clauses = describe_apply_continuous_clauses(apply, plural_subject);
                if apply_clauses.is_empty() {
                    complete = false;
                    break;
                }
                parts.extend(apply_clauses.into_iter().map(|clause| format!("{pronoun} {clause}")));
            }
            if complete && parts.len() > 1 {
                let last = parts.pop()?;
                return Some(capitalize_first(&format!("{}, and {last}", parts.join(", "))));
            }
        }
    }
    let mut clauses = Vec::new();
    for apply in applies {
        let apply_clauses = describe_apply_continuous_clauses(apply, plural_subject);
        if apply_clauses.is_empty() {
            return None;
        }
        clauses.extend(apply_clauses);
    }
    Some(capitalize_first(&format!(
        "{subject} {}",
        join_coordinated_parts(&clauses)?
    )))
}

fn describe_coordinated_named_possessive_base_pt_and_grant(
    effects: &[Effect],
    _leading_duration: bool,
) -> Option<String> {
    let [first_effect, second_effect] = effects else {
        return None;
    };
    let first = coordinated_apply_continuous(first_effect)?;
    let second = coordinated_apply_continuous(second_effect)?;
    if first.until != second.until
        || first.condition.is_some()
        || second.condition.is_some()
        || !first.additional_modifications.is_empty()
        || !second.additional_modifications.is_empty()
        || !first.runtime_modifications.is_empty()
        || !second.runtime_modifications.is_empty()
        || !coordinated_apply_targets_previous(first_effect, second_effect, first, second)
    {
        return None;
    }
    let source_surface = first.source_reference_surface.as_ref().or_else(|| {
        first
            .target_spec
            .as_ref()
            .and_then(ChooseSpec::source_reference_surface)
    })?;
    let crate::target::SourceReferenceSurface::FullName(name) = source_surface else {
        return None;
    };
    // Compound named sources use a possessive characteristic sentence and a
    // plural pronoun. Keep this deliberately narrower than subtype/filter
    // subjects, whose `and` is a set connective rather than part of a name.
    if !name.to_ascii_lowercase().contains(" and ") {
        return None;
    }
    let Some(crate::continuous::Modification::SetPowerToughness {
        power,
        toughness,
        sublayer: crate::continuous::PtSublayer::Setting,
    }) = first.modification.as_ref()
    else {
        return None;
    };
    let Some(crate::continuous::Modification::AddAbility(ability)) = second.modification.as_ref()
    else {
        return None;
    };
    let duration = describe_until(&first.until);
    if duration.is_empty() {
        return None;
    }
    let possessive = if name.ends_with('s') {
        format!("{name}'")
    } else {
        format!("{name}'s")
    };
    Some(format!(
        "{}, {possessive} base power and toughness become {}/{} and they gain {}",
        capitalize_first(&duration),
        describe_value(power),
        describe_value(toughness),
        lowercase_first(ability.display().trim_end_matches('.')),
    ))
}

pub(super) fn describe_retained_land_noncreature_condition(
    conditional: &crate::effects::ConditionalEffect,
) -> Option<&'static str> {
    if !conditional.if_false.is_empty() {
        return None;
    }
    let crate::effect::Condition::Not(inner) = &conditional.condition else {
        return None;
    };
    if !matches!(inner.as_ref(), crate::effect::Condition::SourceMatches(filter) if *filter == ObjectFilter::creature())
    {
        return None;
    }
    let [effect] = conditional.if_true.as_slice() else {
        return None;
    };
    let apply = unwrap_basic_tag_wrappers(effect)
        .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    matches!(
        apply.type_retention_surface,
        Some(ironsmith_core::TypeRetentionSurface::StillALand)
    )
    .then_some("this land isn't a creature")
}

fn describe_leading_then_coordinated_same_object_modifiers(effects: &[Effect]) -> Option<String> {
    let [leading, _, _] = effects else {
        return None;
    };
    if coordinated_apply_continuous(leading).is_some() {
        return None;
    }
    let suffix = describe_coordinated_same_object_modifiers(&effects[1..], false)?;
    if !suffix.contains(", where X is ") {
        return None;
    }
    let leading = capitalize_first(describe_effect(leading).trim().trim_end_matches('.'));
    Some(format!("{leading}, then {}", lowercase_first(&suffix)))
}

fn describe_coordinated_source_damage_then_grant(effects: &[Effect]) -> Option<String> {
    let [damage_effect, grant_effect] = effects else {
        return None;
    };
    let (source, _) = coordinated_damage_view(damage_effect)?;
    let source = source?;
    let grant = coordinated_apply_continuous(grant_effect)?;
    if grant.condition.is_some()
        || grant.until == Until::Forever
        || !grant.runtime_modifications.is_empty()
    {
        return None;
    }
    let grant_target = grant.target_spec.as_ref()?;
    if grant_target.unhinted() != source.unhinted() {
        return None;
    }
    let duration = describe_until(&grant.until);
    if duration.is_empty()
        || describe_apply_continuous_tail(grant).as_deref() != Some(duration.as_str())
    {
        return None;
    }
    let clauses = describe_apply_continuous_clauses(grant, false);
    if clauses.is_empty() || clauses.iter().any(|clause| !clause.starts_with("gains ")) {
        return None;
    }
    let damage = describe_effect(damage_effect)
        .trim()
        .trim_end_matches('.')
        .to_string();
    let parts = std::iter::once(damage).chain(clauses).collect::<Vec<_>>();
    Some(format!("{} {duration}", join_coordinated_parts(&parts)?))
}

fn describe_coordinated_tap_then_next_untap(effects: &[Effect]) -> Option<String> {
    let [tap_effect, cant_effect] = effects else {
        return None;
    };
    let tap = unwrap_basic_tag_wrappers(tap_effect).downcast_ref::<crate::effects::TapEffect>()?;
    let cant =
        unwrap_basic_tag_wrappers(cant_effect).downcast_ref::<crate::effects::CantEffect>()?;
    let crate::effect::Restriction::Untap(filter) = &cant.restriction else {
        return None;
    };
    if cant.duration != Until::ControllersNextUntapStep {
        return None;
    }

    let same_target = match tap.target.base() {
        ChooseSpec::Object(tap_filter) => tap_filter == filter,
        ChooseSpec::Tagged(tag) => object_filter_has_tag(filter, tag),
        ChooseSpec::Target(inner) => {
            matches!(inner.base(), ChooseSpec::Object(tap_filter) if tap_filter == filter)
        }
        _ => false,
    } || wrapped_effect_tag(tap_effect)
        .is_some_and(|tag| object_filter_has_tag(filter, tag));
    let singular_target = !tap.target.is_all()
        && !tap.target.count().is_dynamic_x()
        && tap.target.count().max.is_some_and(|max| max <= 1);
    if !same_target || !singular_target {
        return None;
    }

    let target = match tap.target.base() {
        ChooseSpec::Tagged(tag) if tag.as_str() == "damaged" => "that creature".to_string(),
        _ => describe_choose_spec(&tap.target),
    };
    Some(format!(
        "Tap {target} and it doesn't untap during its controller's next untap step"
    ))
}

pub(crate) fn describe_coordinated_continuous_then_must_be_blocked(effects: &[Effect]) -> Option<String> {
    let [continuous_effect, restriction_effect] = effects else {
        return None;
    };
    let continuous_view = unwrap_basic_tag_wrappers(continuous_effect)
        .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    let restriction = unwrap_basic_tag_wrappers(restriction_effect)
        .downcast_ref::<crate::effects::CantEffect>()?;
    let crate::effect::Restriction::MustBeBlocked(restriction_filter) = &restriction.restriction
    else {
        return None;
    };
    if continuous_view.until != Until::EndOfTurn || restriction.duration != Until::EndOfTurn {
        return None;
    }
    let same_subject = wrapped_effect_tag(continuous_effect)
        .is_some_and(|tag| filter_is_exactly_tagged(restriction_filter, tag))
        || matches!(
            continuous_view.target_spec.as_ref().map(ChooseSpec::base),
            Some(ChooseSpec::Tagged(tag)) if filter_is_exactly_tagged(restriction_filter, tag)
        )
        || apply_continuous_filter(continuous_view)
            .is_some_and(|filter| filter == restriction_filter);
    if !same_subject {
        return None;
    }

    let continuous_rendered = describe_effect(continuous_effect);
    let continuous = continuous_rendered.trim().trim_end_matches('.');
    // An animation that closes on its own sentence ("It's still a land")
    // keeps the restriction as the next sentence (Elemental Uprising).
    if continuous.contains(". ") {
        return None;
    }
    let restriction_rendered = describe_effect(restriction_effect);
    let restriction = restriction_rendered.trim().trim_end_matches('.');
    let combined = if let Some(action) = restriction.strip_prefix("It ") {
        format!("{continuous} and {action}")
    } else {
        let (subject, action) = restriction.split_once(" must be blocked")?;
        if !continuous.starts_with(subject) {
            return None;
        }
        format!("{continuous} and must be blocked{action}")
    };
    Some(capitalize_first(&combined))
}

fn describe_coordinated_copy_all_stack_sets(effects: &[Effect]) -> Option<String> {
    let [first_effect, second_effect] = effects else {
        return None;
    };
    let first = copy_spell_from_effect(first_effect)?;
    let second = copy_spell_from_effect(second_effect)?;
    if first.count != Value::Fixed(1)
        || second.count != Value::Fixed(1)
        || first.copier != PlayerFilter::You
        || second.copier != PlayerFilter::You
        || !first.removed_supertypes.is_empty()
        || !second.removed_supertypes.is_empty()
        || first.has_characteristic_modifiers()
        || second.has_characteristic_modifiers()
        || !matches!(first.target, ChooseSpec::All(_))
        || !matches!(second.target, ChooseSpec::All(_))
    {
        return None;
    }
    let first = describe_stack_object_copy_target(&first.target);
    let second = describe_stack_object_copy_target(&second.target);
    Some(format!("Copy {first}, then copy {second}"))
}

/// Preserve the coordinated family whose lowering needs a redundant
/// target-only prelude for target collection. The typed fallback below still
/// starts from the established effect-list renderer, so its structural bundle
/// compactors remain visible before sentence boundaries are rejoined.
fn describe_coordinated_gain_life_and_suspect(effects: &[Effect]) -> Option<String> {
    let [target_effect, gain_effect, suspect_effect] = effects else {
        return None;
    };
    let target_only = target_effect.downcast_ref::<crate::effects::TargetOnlyEffect>()?;
    let gain = gain_effect.downcast_ref::<crate::effects::GainLifeEffect>()?;
    let suspect = structural_unwrap_render_wrappers(suspect_effect)
        .downcast_ref::<crate::effects::SuspectEffect>()?;
    if gain.player != ChooseSpec::Player(PlayerFilter::You)
        || !target_specs_select_same_objects(&target_only.target, &suspect.target)
    {
        return None;
    }

    let gain = describe_effect(gain_effect);
    let suspect = describe_effect(suspect_effect);
    Some(format!(
        "{} and {}",
        capitalize_first(gain.trim().trim_end_matches('.')),
        lowercase_first(suspect.trim().trim_end_matches('.'))
    ))
}

/// An additional-draw clause describes a distinct draw-step entitlement, so
/// retain the explicit player subject on both authored actions. Accept either
/// direct siblings or the grammar-preserved coordinated sequence wrapper.
fn describe_you_lose_life_and_draw_additional(effects: &[Effect]) -> Option<String> {
    let effects = if let [effect] = effects
        && let Some(sequence) = effect.downcast_ref::<crate::effects::SequenceEffect>()
        && !matches!(
            sequence.surface,
            ironsmith_core::SequenceSurface::Sequential
        ) {
        sequence.effects.as_slice()
    } else {
        effects
    };
    let [lose_effect, draw_effect] = effects else {
        return None;
    };
    let lose = lose_effect.downcast_ref::<crate::effects::LoseLifeEffect>()?;
    let draw = draw_effect.downcast_ref::<crate::effects::DrawCardsEffect>()?;
    if !matches!(
        lose.player.unhinted(),
        ChooseSpec::Player(PlayerFilter::You)
    ) || draw.player != PlayerFilter::You
        || !draw
            .count
            .has_surface_hint(ironsmith_core::ValueSurfaceHint::AdditionalCards)
    {
        return None;
    }

    Some(format!(
        "you lose {} life and you draw {}",
        describe_value(&lose.amount),
        describe_card_count(&draw.count)
    ))
}

/// Preserve established draw-followup wording inside an explicitly
/// coordinated source clause. The ordinary effect-list renderer already has
/// typed handling for both same-player gain/draw pairs and imperative actions
/// followed by a draw; route those shapes before the generic coordinated
/// fallback renders each child independently and repeats "you".
fn describe_coordinated_draw_followup(effects: &[Effect]) -> Option<String> {
    if let [first, second] = effects
        && let Some(compact) = describe_same_actor_gain_then_draw(first, second)
    {
        return Some(capitalize_first(&compact));
    }

    let effect_refs = effects.iter().collect::<Vec<_>>();
    describe_conjoined_counter_or_draw_sequence(&effect_refs)
}

/// Fold a lowering-only player target into two authored restrictions that
/// share the sentence's leading duration. The typed player reference on both
/// restrictions proves that the second clause's subject is "that player";
/// the restriction kind preserves the expanded Oracle wording for the
/// non-mana-ability exception.
pub(super) fn describe_coordinated_target_player_cast_and_activation_restrictions(
    effects: &[Effect],
    leading_duration: bool,
) -> Option<String> {
    if !leading_duration {
        return None;
    }
    let [target_effect, cast_effect, activation_effect] = effects else {
        return None;
    };
    let target = target_effect.downcast_ref::<crate::effects::TargetOnlyEffect>()?;
    if target.explicit_declaration || target.chooser.is_some() {
        return None;
    }
    let ChooseSpec::Target(target_inner) = &target.target else {
        return None;
    };
    let ChooseSpec::Player(target_player) = target_inner.as_ref() else {
        return None;
    };
    let references_target_player = |candidate: &PlayerFilter| {
        matches!(
            candidate,
            PlayerFilter::Target(inner) | PlayerFilter::AliasedTarget(inner)
                if inner.as_ref() == target_player
        )
    };

    let cast = cast_effect.downcast_ref::<crate::effects::CantEffect>()?;
    let activation = activation_effect.downcast_ref::<crate::effects::CantEffect>()?;
    if cast.duration != Until::EndOfTurn
        || activation.duration != Until::EndOfTurn
        || !matches!(&cast.start, crate::effect::RestrictionStart::Immediate)
        || !matches!(
            &activation.start,
            crate::effect::RestrictionStart::Immediate
        )
        || cast.duration_surface != crate::effect::RestrictionDurationSurface::LeadingUntilEndOfTurn
        || activation.duration_surface
            != crate::effect::RestrictionDurationSurface::LeadingUntilEndOfTurn
    {
        return None;
    }
    let crate::effect::Restriction::CastSpellsMatching(cast_player, _) = &cast.restriction else {
        return None;
    };
    let crate::effect::Restriction::ActivateNonManaAbilities(activation_player) =
        &activation.restriction
    else {
        return None;
    };
    if !references_target_player(cast_player) || !references_target_player(activation_player) {
        return None;
    }

    let subject = describe_choose_spec(&target.target);
    let cast_clause = describe_restriction(&cast.restriction);
    let cast_action = cast_clause.strip_prefix(&format!("{subject} "))?;
    Some(format!(
        "Until end of turn, {subject} {cast_action}, and that player can't activate abilities that aren't mana abilities"
    ))
}

/// Restore an explicit source conjunction after the ordinary effect-list
/// renderer has preserved the child clauses' established surfaces.
/// "Target player gains 2 life and draws a card" (Cease): one declared
/// player target performs every coordinated action, so the actions share
/// the declared subject instead of restating it.
fn describe_declared_player_shared_subject_actions(effects: &[Effect]) -> Option<String> {
    let [declaration, actions @ ..] = effects else {
        return None;
    };
    if actions.len() < 2 {
        return None;
    }
    let declaration = structural_unwrap_render_wrappers(declaration)
        .downcast_ref::<crate::effects::TargetOnlyEffect>()?;
    let ChooseSpec::Target(declared) = declaration.target.unhinted() else {
        return None;
    };
    let ChooseSpec::Player(declared_player) = declared.unhinted() else {
        return None;
    };
    let subject = match declared_player {
        PlayerFilter::Opponent => "Target opponent",
        PlayerFilter::Any => "Target player",
        _ => return None,
    };
    let names_declared = |player: &PlayerFilter| {
        matches!(
            player,
            PlayerFilter::Target(inner) | PlayerFilter::AliasedTarget(inner)
                if inner.as_ref() == declared_player
        )
    };
    let predicates = actions
        .iter()
        .map(|action| {
            let action = structural_unwrap_render_wrappers(action);
            if let Some(gain) = action.downcast_ref::<crate::effects::GainLifeEffect>()
                && let ChooseSpec::Player(player) = gain.player.unhinted()
                && names_declared(player)
            {
                return Some(format!("gains {} life", describe_value(&gain.amount)));
            }
            if let Some(draw) = action.downcast_ref::<crate::effects::DrawCardsEffect>()
                && names_declared(&draw.player)
                && matches!(draw.count.unhinted(), Value::Fixed(count) if *count > 0)
            {
                return Some(format!("draws {}", describe_card_count(&draw.count)));
            }
            None
        })
        .collect::<Option<Vec<_>>>()?;
    let mut parts = predicates;
    parts[0] = format!("{subject} {}", parts[0]);
    join_coordinated_parts(&parts)
}

/// Whether `effect` targets `declared` itself, so an earlier bare
/// declaration of that target adds nothing ("each opponent sacrifices a
/// creature and you return up to one target creature card ...", Witch of the
/// Moors).
fn restates_declared_target(declared: &ChooseSpec, effect: &Effect) -> bool {
    structural_unwrap_render_wrappers(effect)
        .0
        .get_target_spec()
        .is_some_and(|spec| spec.unhinted() == declared.unhinted())
}

/// Each effect as its own coordinated clause, joined with "and".
fn join_coordinated_subject_clauses(effects: &[Effect]) -> Option<String> {
    let mut parts = effects
        .iter()
        .enumerate()
        .map(|(index, effect)| {
            describe_clause_after(index.checked_sub(1).map(|previous| &effects[previous]), effect)
        })
        .map(|part| part.trim().trim_end_matches('.').to_string())
        .collect::<Vec<_>>();
    if parts.len() < 2
        || parts
            .iter()
            .any(|part| part.is_empty() || part.contains(". "))
    {
        return None;
    }
    if parts.first().is_some_and(|part| part == "Tap this source")
        && parts.iter().skip(1).any(|part| part.contains(" from it"))
    {
        parts[0] = "Tap it".to_string();
    }
    // Once a clause names another subject ("it deals 2 damage to each
    // opponent"), a later clause performed by you keeps its subject
    // ("and you gain 2 life", Eye of Jace).
    let names_other_subject = |part: &str| {
        ["this ", "that ", "it ", "they ", "each ", "all ", "target "]
            .iter()
            .any(|subject| part.to_ascii_lowercase().starts_with(subject))
    };
    let mut other_subject_seen = names_other_subject(&parts[0]);
    parts[0] = capitalize_first(&normalize_imperative_you_clause(&parts[0]));
    for part in parts.iter_mut().skip(1) {
        let other_subject = names_other_subject(part);
        *part = if other_subject_seen {
            lowercase_first(part)
        } else {
            lowercase_first(&normalize_imperative_you_clause(part))
        };
        other_subject_seen |= other_subject;
    }
    join_coordinated_parts(&parts)
}

/// Whether a declared object target is restated by the instructions after
/// it in one of the two shapes whose clauses then need no declaration:
/// - another actor's clause, then the instruction naming the target last
///   ("each opponent sacrifices a creature and you return up to one target
///   creature card", Witch of the Moors);
/// - a damage exchange whose first blow names the target ("it deals damage
///   equal to its power to target creature ... and that creature deals
///   damage ...", Stalking Yeti).
/// Further declarations (several targets, Retrieve) or a declared player
/// (Thran Spider's "you and target opponent each create") keep their own
/// renderings.
fn declared_object_target_is_restated(declared: &ChooseSpec, rest: &[Effect]) -> bool {
    if !declared.is_target() || !matches!(declared.base(), ChooseSpec::Object(_)) {
        return false;
    }
    let visible = rest
        .iter()
        .map(structural_unwrap_render_wrappers)
        .filter(|effect| {
            effect
                .downcast_ref::<crate::effects::TagMatchingObjectsEffect>()
                .is_none()
        })
        .collect::<Vec<_>>();
    if visible.iter().any(|effect| {
        effect
            .downcast_ref::<crate::effects::TargetOnlyEffect>()
            .is_some()
    }) {
        return false;
    }
    let restates = |effect: &Effect| restates_declared_target(declared, effect);
    let other_actor_then_restated = matches!(
        visible.as_slice(),
        [first, .., last]
            if first.downcast_ref::<crate::effects::ForPlayersEffect>().is_some()
                && restates(last)
    );
    let damage_exchange = visible.len() == 2
        && visible.iter().all(|effect| {
            effect
                .downcast_ref::<crate::effects::ExecuteWithSourceEffect>()
                .is_some_and(|execute| {
                    structural_unwrap_render_wrappers(&execute.effect)
                        .downcast_ref::<crate::effects::DealDamageEffect>()
                        .is_some()
                })
        })
        && visible.first().is_some_and(|first| {
            first
                .downcast_ref::<crate::effects::ExecuteWithSourceEffect>()
                .and_then(|execute| {
                    structural_unwrap_render_wrappers(&execute.effect)
                        .downcast_ref::<crate::effects::DealDamageEffect>()
                })
                .is_some_and(|damage| damage.target.unhinted() == declared.unhinted())
        });
    other_actor_then_restated || damage_exchange
}

/// The amount of a single subjectless damage event dealt by the rendering
/// ability's own source: one `DealDamage` with no rider, one
/// `DealDamageEach`, or one per-player `DealDamage` to the iterated player.
pub(super) fn plain_source_damage_amount(effect: &Effect) -> Option<&Value> {
    let effect = unwrap_basic_tag_wrappers(effect);
    if let Some(each) = effect.downcast_ref::<crate::effects::DealDamageEachEffect>() {
        return Some(&each.amount);
    }
    let effect = match effect.downcast_ref::<crate::effects::ForPlayersEffect>() {
        Some(for_players) => {
            let [inner] = for_players.effects.as_slice() else {
                return None;
            };
            let (_, damage) = damage_with_source_view(inner)?;
            if !matches!(
                damage.target.base(),
                ChooseSpec::Player(PlayerFilter::IteratedPlayer)
            ) {
                return None;
            }
            inner
        }
        None => effect,
    };
    let (source, damage) = damage_with_source_view(effect)?;
    (source.is_none()
        && !damage.source_is_combat
        && !damage.unpreventable
        && damage.excess_to_controller.is_none())
    .then_some(&damage.amount)
}

/// Whether `effect` or an instruction inside it is damage dealt by the
/// rendering ability's own source ("Arlinn deals 3 damage", "Ral deals 2
/// damage divided as you choose").
pub(in crate::compiled_text) fn effect_deals_source_damage(effect: &Effect) -> bool {
    if plain_source_damage_amount(effect).is_some()
        || unwrap_basic_tag_wrappers(effect)
            .downcast_ref::<crate::effects::DealDistributedDamageEffect>()
            .is_some_and(|damage| matches!(damage.source.unhinted(), ChooseSpec::Source))
    {
        return true;
    }
    let mut found = false;
    effect.visit_child_effects(&mut |child| {
        found = found || effect_deals_source_damage(child);
    });
    found
}

/// Render `effect` as a clause of a sentence whose previous clause is
/// `previous`: when both are the source's own plain damage, the subject and
/// verb are shared ("... and 1 damage to each player").
fn describe_clause_after(previous: Option<&Effect>, effect: &Effect) -> String {
    if previous.is_some_and(|previous| plain_source_damage_amount(previous).is_some())
        && plain_source_damage_amount(effect).is_some()
    {
        crate::compiled_text::render_effects::with_omitted_deal_lead(|| describe_effect(effect))
            .trim()
            .to_string()
    } else {
        describe_effect(effect)
    }
}

/// "Tropical Storm deals X damage to each creature with flying and 1 damage
/// to each blue creature": coordinated damage clauses whose source is the
/// rendering ability's own source share one subject and verb. Each clause is
/// a single subjectless damage event without its own where-X definition.
fn describe_same_source_damage_clauses(effects: &[Effect]) -> Option<String> {
    // A target declaration that the damage recipients restate ("... to each
    // nonartifact creature target opponent controls", Seismic Wave) is not a
    // clause of its own.
    let effects = match effects {
        [declaration, rest @ ..]
            if structural_unwrap_render_wrappers(declaration)
                .downcast_ref::<crate::effects::TargetOnlyEffect>()
                .is_some_and(|target_only| !target_only.explicit_declaration) =>
        {
            rest
        }
        _ => effects,
    };
    if effects.len() < 2 {
        return None;
    }
    for effect in effects {
        let amount = plain_source_damage_amount(effect)?;
        if describe_damage_amount_clause(amount).1.is_some() {
            return None;
        }
    }
    let parts = effects
        .iter()
        .map(|effect| {
            crate::compiled_text::render_effects::with_omitted_deal_lead(|| describe_effect(effect))
                .trim()
                .trim_end_matches('.')
                .to_string()
        })
        .collect::<Vec<_>>();
    let joined = match parts.as_slice() {
        [first, second] => format!("{first} and {second}"),
        [leading @ .., last] => format!("{}, and {last}", leading.join(", ")),
        [] => return None,
    };
    Some(format!(
        "{} {joined}",
        crate::compiled_text::render_effects::deal_lead()
    ))
}

fn describe_typed_coordinated_clause_fallback(effects: &[Effect]) -> Option<String> {
    if let Some(text) = describe_same_source_damage_clauses(effects) {
        return Some(text);
    }
    if let Some(text) = describe_declared_player_shared_subject_actions(effects) {
        return Some(text);
    }
    // A target declaration a later instruction restates is not a clause of
    // its own.
    if let [declaration, rest @ ..] = effects
        && rest.len() >= 2
        && let Some(target_only) = structural_unwrap_render_wrappers(declaration)
            .downcast_ref::<crate::effects::TargetOnlyEffect>()
        && declared_object_target_is_restated(&target_only.target, rest)
    {
        // Object-set bookkeeping has no printed clause (Stalking Yeti's
        // damage-recipient tag).
        let visible = rest
            .iter()
            .filter(|effect| {
                effect
                    .downcast_ref::<crate::effects::TagMatchingObjectsEffect>()
                    .is_none()
            })
            .cloned()
            .collect::<Vec<_>>();
        return join_coordinated_subject_clauses(&visible);
    }
    // "This turn, when target creature you control attacks ..." (Delif's
    // Cube): a choice the delayed trigger itself names as its target.
    if let [choose, schedule] = effects
        && let Some(choose) = structural_unwrap_render_wrappers(choose)
            .downcast_ref::<crate::effects::ChooseObjectsEffect>()
        && let Some(delayed) = structural_unwrap_render_wrappers(schedule)
            .downcast_ref::<crate::effects::ScheduleDelayedTriggerEffect>()
        && delayed.target_tag.as_ref() == Some(&choose.tag)
    {
        let rendered = describe_effect(schedule);
        let rendered = rendered.trim().trim_end_matches('.');
        if !rendered.is_empty() {
            return Some(capitalize_first(rendered));
        }
    }
    // "Choose target creature you control, all lands ... become a copy of it
    // ... and each land ... gains haste" (March from Velis Vel): a tagged
    // declaration the later instructions refer back to leads the sentence;
    // the instructions it introduces are the coordinated pair.
    // Both instructions are single continuous-effect clauses, and the
    // declaration is a bare target choice, so each renders as one clause.
    let is_continuous_clause = |effect: &Effect| {
        structural_unwrap_render_wrappers(effect)
            .downcast_ref::<crate::effects::ApplyContinuousEffect>()
            .is_some()
    };
    if let [declaration, first, second] = effects
        && declaration
            .downcast_ref::<crate::effects::TaggedEffect>()
            .is_some_and(|tagged| {
                tagged
                    .effect
                    .downcast_ref::<crate::effects::TargetOnlyEffect>()
                    .is_some()
            })
        && is_continuous_clause(first)
        && is_continuous_clause(second)
    {
        let lead = describe_effect(declaration);
        let parts = [first, second]
            .into_iter()
            .map(describe_effect)
            .map(|part| lowercase_first(part.trim().trim_end_matches('.')))
            .collect::<Vec<_>>();
        return Some(format!(
            "{}, {}",
            capitalize_first(lead.trim().trim_end_matches('.')),
            join_coordinated_parts(&parts)?
        ));
    }
    // Object-set bookkeeping has no printed clause; join only the visible
    // coordinated instructions ("draw nine cards and untap all lands").
    let is_bookkeeping = |effect: &Effect| {
        effect
            .downcast_ref::<crate::effects::TagMatchingObjectsEffect>()
            .is_some()
    };
    if effects.iter().any(is_bookkeeping) {
        let kept = effects
            .iter()
            .filter(|effect| !is_bookkeeping(effect))
            .cloned()
            .collect::<Vec<_>>();
        return (kept.len() >= 2)
            .then(|| describe_typed_coordinated_clause_fallback(&kept))
            .flatten();
    }
    // A choice consumed by the next instruction is one clause with it
    // ("sacrifice a land and discard your hand").
    if let [choose, consumer, rest @ ..] = effects
        && !rest.is_empty()
        && choose
            .downcast_ref::<crate::effects::ChooseObjectsEffect>()
            .is_some()
    {
        let pair = describe_effect_list(&[choose.clone(), consumer.clone()]);
        let pair = pair.trim().trim_end_matches('.');
        let tail = rest
            .iter()
            .map(describe_effect)
            .map(|part| part.trim().trim_end_matches('.').to_string())
            .collect::<Vec<_>>();
        if !pair.is_empty()
            && !pair.contains(". ")
            && !pair.contains(", ")
            && tail.iter().all(|part| !part.is_empty() && !part.contains(". "))
        {
            let mut parts = vec![capitalize_first(&normalize_imperative_you_clause(pair))];
            parts.extend(
                tail.iter()
                    .map(|part| lowercase_first(&normalize_imperative_you_clause(part))),
            );
            return join_coordinated_parts(&parts);
        }
    }
    // "that attacking player draws a card and you put two +1/+1 counters on
    // a creature you control" (Breena, the Demagogue): the untargeted choice
    // and the counter placement on it are one instruction, and after another
    // player's clause your own keeps its subject.
    if let [first, choose, put] = effects
        && let Some(placement) = describe_single_choice_counter_placement(choose, put)
        // One clause of another player's own action (a draw, discard, mill,
        // or hand reveal), never a per-player loop.
        && another_player_acts_in(first)
        && structural_unwrap_render_wrappers(first)
            .downcast_ref::<crate::effects::ForPlayersEffect>()
            .is_none()
    {
        let lead = describe_effect(first);
        let lead = lead.trim().trim_end_matches('.');
        if !lead.is_empty() {
            return Some(format!(
                "{} and you {}",
                capitalize_first(lead),
                lowercase_first(&placement)
            ));
        }
    }
    if effects.len() == 3 {
        return join_coordinated_subject_clauses(effects);
    }

    let rendered = describe_effect_list(effects);
    let mut parts = rendered
        .split(". ")
        .map(|part| part.trim().trim_end_matches('.').to_string())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>();
    if parts.len() < 2 {
        // Some established structural compactors infer a top-level `then`
        // from runtime dependency (notably producer/attachment pairs) and
        // therefore collapse two authored clauses into one rendered string.
        // When the typed sequence still has exactly two runtime children,
        // render those clauses independently so the explicit source `and`
        // remains authoritative. Reject multi-sentence children: any genuine
        // nested sequencing they contain must stay within its own surface.
        let [first, second] = effects else {
            return None;
        };
        parts = [first, second]
            .into_iter()
            .map(describe_effect)
            .map(|part| part.trim().trim_end_matches('.').to_string())
            .collect();
        if parts
            .iter()
            .any(|part| part.is_empty() || part.contains(". "))
        {
            return None;
        }
    }
    if parts.first().is_some_and(|part| part == "Tap this source")
        && parts.iter().skip(1).any(|part| part.contains(" from it"))
    {
        parts[0] = "Tap it".to_string();
    }
    if let Some(first) = parts.first_mut() {
        *first = capitalize_first(&normalize_imperative_you_clause(first));
    }
    for part in parts.iter_mut().skip(1) {
        *part = lowercase_first(part);
    }
    join_coordinated_parts(&parts)
}

/// Preserve three explicitly coordinated player clauses when an each-opponent
/// action is followed by the controller drawing and gaining life. The generic
/// effect-list renderer correctly combines the two same-player actions, but
/// doing so erases the source sequence's three-clause boundary and produces
/// "each opponent ... and you ... and ...".
fn describe_each_opponent_then_you_draw_and_gain(effects: &[Effect]) -> Option<String> {
    let [opponent_effect, second, third] = effects else {
        return None;
    };
    let for_opponents = opponent_effect.downcast_ref::<crate::effects::ForPlayersEffect>()?;
    if for_opponents.filter != PlayerFilter::Opponent || for_opponents.effects.len() != 1 {
        return None;
    }

    fn explicit_you_draw_or_gain(effect: &Effect) -> Option<String> {
        let is_fixed_you_draw = effect
            .downcast_ref::<crate::effects::DrawCardsEffect>()
            .is_some_and(|draw| {
                draw.player == PlayerFilter::You && matches!(draw.count, Value::Fixed(_))
            });
        let is_fixed_you_gain = effect
            .downcast_ref::<crate::effects::GainLifeEffect>()
            .is_some_and(|gain| {
                gain.player == ChooseSpec::Player(PlayerFilter::You)
                    && matches!(gain.amount, Value::Fixed(_))
            });
        if !is_fixed_you_draw && !is_fixed_you_gain {
            return None;
        }

        let rendered = describe_effect(effect);
        let action = rendered
            .trim()
            .trim_end_matches('.')
            .strip_prefix("You ")
            .or_else(|| rendered.trim().trim_end_matches('.').strip_prefix("you "))
            .unwrap_or_else(|| rendered.trim().trim_end_matches('.'));
        if action.is_empty() || action.contains(". ") {
            return None;
        }
        Some(format!("you {}", lowercase_first(action)))
    }

    let second_is_draw = second
        .downcast_ref::<crate::effects::DrawCardsEffect>()
        .is_some();
    let third_is_draw = third
        .downcast_ref::<crate::effects::DrawCardsEffect>()
        .is_some();
    let second_is_gain = second
        .downcast_ref::<crate::effects::GainLifeEffect>()
        .is_some();
    let third_is_gain = third
        .downcast_ref::<crate::effects::GainLifeEffect>()
        .is_some();
    if !(second_is_draw && third_is_gain || second_is_gain && third_is_draw) {
        return None;
    }

    let opponent_clause = describe_effect(opponent_effect);
    let opponent_clause = opponent_clause.trim().trim_end_matches('.');
    if opponent_clause.is_empty()
        || opponent_clause.contains(". ")
        || opponent_clause.contains(", ")
        || !opponent_clause.starts_with("Each opponent")
    {
        return None;
    }
    let second_clause = explicit_you_draw_or_gain(second)?;
    let third_clause = explicit_you_draw_or_gain(third)?;
    Some(format!(
        "{opponent_clause}, {second_clause}, and {third_clause}"
    ))
}

fn describe_source_sacrifice_then_coordinated_suffix(effects: &[Effect]) -> Option<String> {
    let [sacrifice_effect, trailing @ ..] = effects else {
        return None;
    };
    if trailing.len() < 2 {
        return None;
    }
    let sacrifice = unwrap_basic_tag_wrappers(sacrifice_effect)
        .downcast_ref::<crate::effects::SacrificeTargetEffect>()?;
    if !matches!(sacrifice.target.base(), ChooseSpec::Source) {
        return None;
    }

    // The parser may flatten an ordinary nested coordination after the
    // leading source sacrifice. Re-render only that proven trailing group so
    // its shared action and recipient fanout compact normally, then restore
    // the authored source pronoun after "sacrifice this ...".
    let trailing_sequence = Effect::new(crate::effects::SequenceEffect::coordinated(
        trailing.to_vec(),
    ));
    let mut trailing_text = describe_effect(&trailing_sequence)
        .trim()
        .trim_end_matches('.')
        .to_string();
    if trailing_text.is_empty() || trailing_text.contains(". ") {
        return None;
    }

    let source = describe_choose_spec(&sacrifice.target);
    let source_prefix = capitalize_first(&source);
    if let Some(rest) = trailing_text.strip_prefix(&format!("{source_prefix} ")) {
        trailing_text = format!("it {rest}");
    } else if let Some(rest) = trailing_text
        .strip_prefix("This ")
        .or_else(|| trailing_text.strip_prefix("this "))
    {
        // A bare runtime source can render with a less-specific noun than
        // the sacrifice's surface hint. The typed source identity is still
        // authoritative for the anaphoric "it".
        let action = match rest.split_once(' ') {
            Some((
                "creature" | "artifact" | "enchantment" | "land" | "permanent" | "source" | "card"
                | "spell",
                action,
            )) => action,
            _ => rest,
        };
        trailing_text = format!("it {action}");
    } else {
        return None;
    }
    trailing_text = trailing_text
        .replace(&format!(" on {source}"), " on it");

    let sacrifice_text = describe_effect(sacrifice_effect)
        .trim()
        .trim_end_matches('.')
        .to_string();
    Some(format!(
        "{sacrifice_text} and {}",
        lowercase_first(&trailing_text)
    ))
}

fn describe_independent_explicit_may_coordination(effects: &[Effect]) -> Option<String> {
    if effects.len() < 2
        || !effects.iter().all(|effect| {
            unwrap_basic_tag_wrappers(effect)
                .downcast_ref::<crate::effects::MayEffect>()
                .is_some()
        })
    {
        return None;
    }
    let mut clauses = effects
        .iter()
        .map(describe_effect)
        .map(|clause| clause.trim().trim_end_matches('.').to_string())
        .collect::<Vec<_>>();
    if clauses
        .iter()
        .any(|clause| clause.is_empty() || clause.contains(". "))
    {
        return None;
    }
    clauses[0] = capitalize_first(&clauses[0]);
    for clause in clauses.iter_mut().skip(1) {
        *clause = lowercase_first(clause);
    }
    let (last, leading) = clauses.split_last()?;
    Some(format!("{}, and {last}", leading.join(", ")))
}

fn describe_damage_and_you_scry(effects: &[Effect]) -> Option<String> {
    let (damage_effect, scry_effect) = match effects {
        [damage_effect, scry_effect] => (damage_effect, scry_effect),
        [target_effect, damage_effect, scry_effect] => {
            let target = structural_unwrap_render_wrappers(target_effect)
                .downcast_ref::<crate::effects::TargetOnlyEffect>()?;
            let damage = damage_effect_view(damage_effect)?;
            if target.explicit_declaration
                || !target_specs_select_same_objects(&target.target, &damage.target)
            {
                return None;
            }
            (damage_effect, scry_effect)
        }
        _ => return None,
    };
    damage_effect_view(damage_effect)?;
    let scry = structural_unwrap_render_wrappers(scry_effect)
        .downcast_ref::<crate::effects::ScryEffect>()?;
    if scry.player != PlayerFilter::You {
        return None;
    }
    let damage = describe_effect(damage_effect);
    let scry = describe_effect(scry_effect);
    Some(format!(
        "{} and you {}",
        damage.trim().trim_end_matches('.'),
        lowercase_first(scry.trim().trim_end_matches('.'))
    ))
}

/// Render only the typed coordination introduced inside a result branch.
///
/// Existing top-level `SequenceEffect::Coordinated` values cover several
/// older lowering shapes whose established sentence surfaces are more exact
/// than the generic clause joiner. The parser's result-prefix preservation,
/// by contrast, produces one direct coordinated sequence as the complete
/// `IfEffect`/`ReflexiveTriggerEffect` body. Keeping the fallback behind this
/// exact structural boundary prevents unrelated coordinated sequences from
/// changing surface text.
pub(super) fn describe_typed_coordinated_result_branch(effects: &[Effect]) -> Option<String> {
    let [effect] = effects else {
        return None;
    };
    let sequence = effect.downcast_ref::<crate::effects::SequenceEffect>()?;
    if !matches!(
        sequence.surface,
        ironsmith_core::SequenceSurface::ResultConjunction { .. }
    ) {
        return None;
    }
    if matches!(
        sequence.surface,
        ironsmith_core::SequenceSurface::ResultConjunction {
            leading_duration: false
        }
    ) && describe_untap_attacking_then_additional_combat(&sequence.effects).is_some()
    {
        return Some(
            "Untap all attacking creatures and after this phase, there is an additional combat phase"
                .to_string(),
        );
    }
    if let Some(compact) = describe_coordinated_create_token_then_grant_same_tag(&sequence.effects)
    {
        return Some(compact);
    }
    if let [first, second] = sequence.effects.as_slice()
        && let Some(compact) = describe_action_and_get_energy_pair(first, second)
    {
        return Some(compact);
    }
    if let Some(compact) = describe_damage_and_you_scry(&sequence.effects) {
        return Some(compact);
    }
    if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
        && let Some(compact) = describe_you_action_and_create_token(&sequence.effects)
    {
        return Some(compact);
    }
    if let Some(compact) = describe_source_sacrifice_then_coordinated_suffix(&sequence.effects) {
        return Some(compact);
    }
    if let Some(compact) = describe_coordinated_copy_all_stack_sets(&sequence.effects) {
        return Some(compact);
    }
    let refs = sequence.effects.iter().collect::<Vec<_>>();
    if let Some(compact) = describe_conjoined_counter_or_draw_sequence(&refs) {
        return Some(compact);
    }
    if let [first, second] = sequence.effects.as_slice()
        && let Some(compact) = describe_joint_subject_pair(first, second)
    {
        return Some(compact);
    }
    // A result branch can hold the whole consult program ("If you do, reveal
    // cards from the top of your library until you reveal X, put it onto the
    // battlefield, then put the rest on the bottom ..." — Kethek); the
    // compact one-sentence surface must win over the generic clause split.
    {
        let refs: Vec<&Effect> = sequence.effects.iter().collect();
        if let Some(compact) = describe_consult_reveal_move_matches_then_bottom(&refs) {
            return Some(compact);
        }
    }
    describe_typed_coordinated_clause_fallback(&sequence.effects)
}

/// Keep an explicitly authored result conjunction together when later
/// effects belong to a new sentence in the same result branch.
///
/// The first sequence is the parser's structural proof that those actions
/// shared one clause (for example, revealing a hand and choosing a card from
/// it). Rendering the whole outer list at once can otherwise reassociate a
/// following action with the final member of that clause. Requiring both the
/// typed result surface and a nonempty tail keeps ordinary coordinated effect
/// lists on their existing paths.
fn describe_leading_result_conjunction_then_followups(effects: &[Effect]) -> Option<String> {
    let (leading, followups) = effects.split_first()?;
    if followups.is_empty() {
        return None;
    }

    let leading = describe_typed_coordinated_result_branch(std::slice::from_ref(leading))?;
    let followups = describe_effect_list(followups);
    let mut leading = leading.trim().trim_end_matches('.').to_string();
    for verb in [
        "pay ",
        "lose ",
        "gain ",
        "draw ",
        "put ",
        "discard ",
        "sacrifice ",
        "choose ",
        "mill ",
        "reveal ",
        "scry ",
        "search ",
        "shuffle ",
        "surveil ",
        "attach ",
    ] {
        leading = leading.replace(&format!(" and you {verb}"), &format!(" and {verb}"));
    }
    let followups = followups.trim().trim_end_matches('.');
    if leading.is_empty() || leading.contains(". ") || followups.is_empty() {
        return None;
    }

    Some(format!("{leading}. {}", capitalize_first(followups)))
}

pub(super) fn describe_result_branch_effect_list(effects: &[Effect]) -> String {
    super::effect_lists::describe_source_and_declared_companion_cant_be_blocked(effects)
        .or_else(|| describe_coordinated_hand_reveal_choice_exile(effects))
        .or_else(|| effect_lists::describe_sequence_wrapped_hand_pipeline(effects))
        .or_else(|| describe_typed_coordinated_result_branch(effects))
        .or_else(|| describe_leading_result_conjunction_then_followups(effects))
        .or_else(|| {
            // A flat consult program in the result branch keeps oracle's
            // one-sentence surface ("If you do, reveal ... until you reveal
            // X, put it onto the battlefield, then put the rest ..." —
            // Kethek).
            let refs: Vec<&Effect> = effects.iter().collect();
            describe_consult_reveal_move_matches_then_bottom(&refs)
        })
        .unwrap_or_else(|| describe_effect_list(effects))
}

/// Compact a coordinated control-and-lock bundle that applies one authored
/// duration to the same previously chosen permanent.
///
/// Lowering tags the control effect's result, then points both the ability
/// removal and attack/block restriction back at that exact tag. Requiring
/// those links keeps this renderer generic while preserving the leading
/// duration and shared pronoun surface from the source text.
fn describe_coordinated_control_and_lock(
    effects: &[Effect],
    leading_duration: bool,
) -> Option<String> {
    if !leading_duration {
        return None;
    }
    let [control_effect, ability_loss_effect, restriction_effect] = effects else {
        return None;
    };
    let control = coordinated_apply_continuous(control_effect)?;
    let ability_loss = coordinated_apply_continuous(ability_loss_effect)?;
    let restriction = unwrap_basic_tag_wrappers(restriction_effect)
        .downcast_ref::<crate::effects::CantEffect>()?;

    if control.until != ability_loss.until
        || control.until != restriction.duration
        || control.condition.is_some()
        || ability_loss.condition.is_some()
        || control.modification.is_some()
        || ability_loss.modification.is_some()
        || !control.additional_modifications.is_empty()
        || !ability_loss.additional_modifications.is_empty()
        || !matches!(
            control.runtime_modifications.as_slice(),
            [crate::effects::continuous::RuntimeModification::ChangeControllerToEffectController]
        )
        || !matches!(
            ability_loss.runtime_modifications.as_slice(),
            [crate::effects::continuous::RuntimeModification::RemoveAllAbilities]
        )
        || !coordinated_apply_targets_previous(
            control_effect,
            ability_loss_effect,
            control,
            ability_loss,
        )
    {
        return None;
    }

    let crate::effect::Restriction::AttackOrBlock(restriction_filter) = &restriction.restriction
    else {
        return None;
    };
    let controlled_tag = coordinated_effect_tag(control_effect)?;
    if !filter_is_exactly_tagged(restriction_filter, controlled_tag) {
        return None;
    }

    let duration = describe_until(&control.until);
    if duration.is_empty() {
        return None;
    }
    let (target, plural_target) = describe_apply_continuous_target(control);
    if target.is_empty() || plural_target {
        return None;
    }

    Some(format!(
        "{}, gain control of {}, it loses all abilities, and it can't attack or block",
        capitalize_first(&duration),
        lowercase_first(&target),
    ))
}

/// Preserve an inline mill/selection procedure as one authored `, then`
/// clause. The coordinated boundary is supplied only by the same-sentence
/// bundle parser, while the collection tag and selected-group loop prove the
/// follow-up is bound to that exact mill result.
fn describe_coordinated_mill_then_collection_selection(effects: &[Effect]) -> Option<String> {
    // The follow-up may arrive as its own nested sequence after the tagged
    // mill ("Mill six cards, then put all instant and sorcery cards from
    // among them ..."): the same producer/selection/movement program.
    if let [milled_effect, nested] = effects
        && mill_with_collection_tag(milled_effect).is_some()
        && let Some(nested) = nested.downcast_ref::<crate::effects::SequenceEffect>()
    {
        let mut flat = Vec::with_capacity(nested.effects.len() + 1);
        flat.push(milled_effect.clone());
        flat.extend(nested.effects.iter().cloned());
        return describe_coordinated_mill_then_collection_selection(&flat);
    }
    let compact = match effects {
        [milled_effect, matching_effect, move_effect]
            if matching_effect
                .downcast_ref::<crate::effects::TagMatchingObjectsEffect>()
                .is_some() =>
        {
            let (source_tag, mill) = mill_with_collection_tag(milled_effect)?;
            let matching =
                matching_effect.downcast_ref::<crate::effects::TagMatchingObjectsEffect>()?;
            let (_, move_matching) = for_each_tagged_for_compaction(move_effect)?;
            describe_tagged_mill_then_put_all_matching_milled_cards(
                source_tag.as_str(),
                mill,
                matching,
                move_matching,
            )?
        }
        [milled_effect, choose_effect, move_effect] => {
            let (source_tag, mill) = mill_with_collection_tag(milled_effect)?;
            let choose = choose_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
            let (_, move_chosen) = for_each_tagged_for_compaction(move_effect)?;
            describe_mill_then_put_milled_cards(source_tag.as_str(), mill, &[choose], move_chosen)?
        }
        [
            milled_effect,
            first_choice_effect,
            second_choice_effect,
            move_effect,
        ] => {
            let (source_tag, mill) = mill_with_collection_tag(milled_effect)?;
            let first_choice =
                first_choice_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
            let second_choice =
                second_choice_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
            let (_, move_chosen) = for_each_tagged_for_compaction(move_effect)?;
            describe_mill_then_put_milled_cards(
                source_tag.as_str(),
                mill,
                &[first_choice, second_choice],
                move_chosen,
            )?
        }
        _ => return None,
    };
    let (mill_clause, put_clause) = compact.split_once(". ")?;
    Some(format!(
        "{mill_clause}, then {}",
        lowercase_first(put_clause)
    ))
}

/// Keep an implicit attachment choice inside the sacrifice instruction that
/// precedes it. The explicit choice effect is runtime provenance, while the
/// coordinated surface and exact shared tag prove that the attach action
/// consumes that choice.
fn describe_sacrifice_then_controller_chosen_attachment(effects: &[Effect]) -> Option<String> {
    let [sacrifice_effect, choose_effect, attach_effect] = effects else {
        return None;
    };
    sacrifice_effect.downcast_ref::<crate::effects::SacrificeTargetEffect>()?;
    let choose = choose_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    let attach = attach_effect.downcast_ref::<crate::effects::AttachObjectsEffect>()?;
    if choose.chooser != PlayerFilter::You
        || !choose.count.is_single()
        || choose.count_value.is_some()
        || choose.aggregate_constraint.is_some()
        || choose.is_search
        || choose.reveal
        || choose.count.is_random()
        || choose_primary_zone(choose) != Some(Zone::Battlefield)
        || !(matches!(attach.objects.base(), ChooseSpec::Source)
            || matches!(attach.objects.base(), ChooseSpec::Tagged(tag) if tag.as_str() == crate::tag::GRANTING_SOURCE_TAG))
        || !matches!(&attach.target, ChooseSpec::Tagged(tag) if tag == &choose.tag)
    {
        return None;
    }

    let sacrifice = describe_effect(sacrifice_effect)
        .trim_end_matches('.')
        .to_string();
    let object = describe_attach_objects_spec(&attach.objects);
    let selection = describe_choose_selection(choose);
    Some(format!("{sacrifice} and attach {object} to {selection}"))
}

/// Render the connective carried by `SequenceSurface::CommaThen`.
///
/// Target-only effects are lowering scaffolding rather than authored actions.
/// The common draw/discard pair is rendered from its typed player and count
/// relationships so the shared subject and "that many" back-reference stay
/// intact. Other shapes retain the boundary by treating the final visible
/// action as the `then` arm, matching the generic chain splitter's two-arm
/// representation.
fn describe_source_and_plural_cost_set_exile(effects: &[Effect]) -> Option<String> {
    let [source_effect, set_effect] = effects else {
        return None;
    };
    let source = structural_unwrap_render_wrappers(source_effect)
        .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)?;
    let set = structural_unwrap_render_wrappers(set_effect)
        .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)?;
    if !move_to_zone_is_plain_exile(source)
        || !move_to_zone_is_plain_exile(set)
        || !matches!(source.target.base(), ChooseSpec::Source)
    {
        return None;
    }
    let filter = match set.target.base() {
        ChooseSpec::Object(filter) | ChooseSpec::All(filter) => filter,
        _ => return None,
    };
    let [constraint] = filter.tagged_constraints.as_slice() else {
        return None;
    };
    if constraint.relation != crate::filter::TaggedOpbjectRelation::IsTaggedObject
        || !constraint.tag.as_str().starts_with("sacrifice_cost_")
        || !filter.has_plural_object_noun_surface()
        || !filter.has_explicit_card_noun()
    {
        return None;
    }

    let mut noun_filter = filter.clone();
    noun_filter.tagged_constraints.clear();
    noun_filter.zone = None;
    noun_filter.set_plural_object_noun_surface(false);
    let noun = pluralize_noun_phrase(strip_indefinite_article(&noun_filter.description()));
    Some(format!(
        "Exile {} and those {noun}",
        describe_choose_spec(&source.target)
    ))
}

fn synthetic_target_player_filter(effect: &Effect) -> Option<PlayerFilter> {
    let target = structural_unwrap_render_wrappers(effect)
        .downcast_ref::<crate::effects::TargetOnlyEffect>()?;
    if target.explicit_declaration || target.chooser.is_some() {
        return None;
    }
    let PlayerFilter::Target(inner) = choose_spec_player_filter(&target.target)? else {
        return None;
    };
    Some(*inner)
}

fn draw_count_uses_target_player(
    draw: &crate::effects::DrawCardsEffect,
    target: &PlayerFilter,
) -> bool {
    if draw.player != PlayerFilter::You {
        return false;
    }
    let Value::Count(filter) = draw.count.unhinted() else {
        return false;
    };
    matches!(
        filter.controller.as_ref(),
        Some(PlayerFilter::Target(inner) | PlayerFilter::AliasedTarget(inner))
            if inner.as_ref() == target
    )
}

/// Fold the lowering-only target declarations in an authored pair of
/// target-relative count draws back into the two draw instructions. Each
/// typed count must reference its immediately preceding player target, so
/// unrelated declarations cannot disappear into this surface.
fn describe_target_player_count_draw_pair(effects: &[Effect]) -> Option<String> {
    let [first_target, first_draw, second_target, second_draw] = effects else {
        return None;
    };
    let first_target = synthetic_target_player_filter(first_target)?;
    let second_target = synthetic_target_player_filter(second_target)?;
    let first_draw = structural_unwrap_render_wrappers(first_draw)
        .downcast_ref::<crate::effects::DrawCardsEffect>()?;
    let second_draw = structural_unwrap_render_wrappers(second_draw)
        .downcast_ref::<crate::effects::DrawCardsEffect>()?;
    if !draw_count_uses_target_player(first_draw, &first_target)
        || !draw_count_uses_target_player(second_draw, &second_target)
    {
        return None;
    }

    let first = describe_effect(&effects[1]);
    let second = describe_effect(&effects[3]);
    Some(format!(
        "{}, then {}",
        capitalize_first(first.trim().trim_end_matches('.')),
        lowercase_first(second.trim().trim_end_matches('.'))
    ))
}

/// Fold a shared target-player action chain whose final sacrifice is backed by
/// an explicit choice/tag pair. The choice remains executable, while the
/// renderer restores the authored "of their choice" surface instead of
/// exposing the internal choose instruction as a separate sentence.
fn describe_target_player_lose_discard_choose_sacrifice(effects: &[Effect]) -> Option<String> {
    let [
        target_effect,
        lose_effect,
        discard_effect,
        choose_effect,
        sacrifice_effect,
    ] = effects
    else {
        return None;
    };
    let target = structural_unwrap_render_wrappers(target_effect)
        .downcast_ref::<crate::effects::TargetOnlyEffect>()?;
    if target != &crate::effects::TargetOnlyEffect::new(ChooseSpec::target_player()) {
        return None;
    }
    let lose = structural_unwrap_render_wrappers(lose_effect)
        .downcast_ref::<crate::effects::LoseLifeEffect>()?;
    let target_player = PlayerFilter::Target(Box::new(PlayerFilter::Any));
    if lose.amount.unhinted() != &Value::Fixed(1)
        || (lose.player != ChooseSpec::target_player()
            && lose.player != ChooseSpec::Player(target_player))
    {
        return None;
    }

    let aliased_target = PlayerFilter::AliasedTarget(Box::new(PlayerFilter::Any));
    let discard = structural_unwrap_render_wrappers(discard_effect)
        .downcast_ref::<crate::effects::DiscardEffect>()?;
    if discard.count.unhinted() != &Value::Fixed(1)
        || discard.player != aliased_target
        || discard.random
        || discard.any_number
        || discard.card_filter.is_some()
    {
        return None;
    }

    let choose = structural_unwrap_render_wrappers(choose_effect)
        .downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    let expected_choose = |filter: ObjectFilter| {
        crate::effects::ChooseObjectsEffect::new(
            filter.controlled_by(aliased_target.clone()),
            ChoiceCount::exactly(1),
            aliased_target.clone(),
            choose.tag.clone(),
        )
    };
    // Runtime lowering uses both equivalent permanent encodings: the compact
    // battlefield-only selector and the explicit six permanent card types on
    // the battlefield. Keep the correlation guard exact while accepting the
    // public parser's latter representation.
    if choose != &expected_choose(ObjectFilter::permanent())
        && choose != &expected_choose(ObjectFilter::permanent_card().in_zone(Zone::Battlefield))
    {
        return None;
    }
    let sacrifice = sacrifice_view(sacrifice_effect)?;
    if sacrifice.filter != &ObjectFilter::tagged(choose.tag.clone())
        || sacrifice.count.unhinted() != &Value::Fixed(1)
        || sacrifice.player != &aliased_target
    {
        return None;
    }
    let sacrifice = describe_choose_then_sacrifice(choose, sacrifice)?;
    let sacrifice = sacrifice.strip_prefix("that player ")?;
    Some(format!(
        "Target player loses 1 life, discards a card, then {sacrifice}"
    ))
}

#[cfg(test)]
mod target_player_choice_chain_tests {
    use super::*;

    fn effects(sacrifice_tag: &str) -> Vec<Effect> {
        let target = PlayerFilter::AliasedTarget(Box::new(PlayerFilter::Any));
        let chosen_tag = TagKey::from("chosen_permanent");
        vec![
            Effect::new(crate::effects::TargetOnlyEffect::new(
                ChooseSpec::target_player(),
            )),
            Effect::new(crate::effects::LoseLifeEffect::target_player(1)),
            Effect::new(crate::effects::DiscardEffect::new(1, target.clone(), false)),
            Effect::new(crate::effects::ChooseObjectsEffect::new(
                ObjectFilter::permanent()
                    .controlled_by(target.clone())
                    .in_zone(Zone::Battlefield),
                ChoiceCount::exactly(1),
                target.clone(),
                chosen_tag,
            )),
            Effect::new(crate::effects::zones::SacrificePlayerEffect::new(
                ObjectFilter::tagged(sacrifice_tag),
                1,
                target,
            )),
        ]
    }

    #[test]
    fn target_player_chain_restores_choice_surface_only_for_the_exact_tagged_object() {
        assert_eq!(
            describe_target_player_lose_discard_choose_sacrifice(&effects("chosen_permanent"))
                .as_deref(),
            Some(
                "Target player loses 1 life, discards a card, then sacrifices a permanent of their choice"
            )
        );
        assert_eq!(
            describe_target_player_lose_discard_choose_sacrifice(&effects("other_permanent")),
            None
        );

        let mut lowered_target_player = effects("chosen_permanent");
        lowered_target_player[1] = Effect::new(crate::effects::LoseLifeEffect::with_filter(
            1,
            PlayerFilter::Target(Box::new(PlayerFilter::Any)),
        ));
        assert_eq!(
            describe_target_player_lose_discard_choose_sacrifice(&lowered_target_player).as_deref(),
            Some(
                "Target player loses 1 life, discards a card, then sacrifices a permanent of their choice"
            )
        );

        let mut explicit_permanent_types = effects("chosen_permanent");
        let choose = explicit_permanent_types[3]
            .downcast_ref::<crate::effects::ChooseObjectsEffect>()
            .expect("choice effect")
            .clone();
        explicit_permanent_types[3] = Effect::new(crate::effects::ChooseObjectsEffect::new(
            ObjectFilter::permanent_card()
                .in_zone(Zone::Battlefield)
                .controlled_by(choose.chooser.clone()),
            choose.count,
            choose.chooser.clone(),
            choose.tag.clone(),
        ));
        assert_eq!(
            describe_target_player_lose_discard_choose_sacrifice(&explicit_permanent_types)
                .as_deref(),
            Some(
                "Target player loses 1 life, discards a card, then sacrifices a permanent of their choice"
            )
        );
    }
}

fn describe_repeated_scry_comma_then(effects: &[Effect]) -> Option<String> {
    let [first, rest @ ..] = effects else {
        return None;
    };
    if rest.is_empty() {
        return None;
    }
    let first_scry = first.downcast_ref::<crate::effects::ScryEffect>()?;
    let mut clauses = Vec::with_capacity(effects.len());
    for effect in effects {
        let scry = effect.downcast_ref::<crate::effects::ScryEffect>()?;
        if scry.player != first_scry.player {
            return None;
        }
        let clause = describe_effect(effect);
        let clause = clause.trim().trim_end_matches('.');
        if clause.is_empty() || clause.contains(". ") {
            return None;
        }
        clauses.push(clause.to_string());
    }

    let mut rendered = capitalize_first(&clauses[0]);
    for clause in &clauses[1..] {
        rendered.push_str(", then ");
        rendered.push_str(&lowercase_first(clause));
    }
    Some(rendered)
}

#[cfg(test)]
mod repeated_scry_comma_then_tests {
    use super::*;

    #[test]
    fn homogeneous_scry_chain_renders_every_ordered_arm() {
        let effects = vec![
            Effect::new(crate::effects::ScryEffect::you(1)),
            Effect::new(crate::effects::ScryEffect::you(2)),
            Effect::new(crate::effects::ScryEffect::you(3)),
        ];
        assert_eq!(
            describe_repeated_scry_comma_then(&effects).as_deref(),
            Some("Scry 1, then scry 2, then scry 3")
        );
    }

    #[test]
    fn repeated_comma_then_provenance_survives_the_public_trigger_route() {
        const LINE: &str = "When this creature enters, scry 1, then scry 2, then scry 3.";
        let definition =
            crate::CardDefinitionBuilder::new(crate::ids::CardId::new(), "Cryptic Annelid")
                .card_types(vec![CardType::Creature])
                .parse_text(LINE)
                .expect("repeated scry trigger should parse");
        assert_eq!(
            crate::compiled_text::compiled_text_lines(&definition),
            [LINE]
        );
    }

    #[test]
    fn mixed_player_chain_does_not_inherit_the_homogeneous_scry_surface() {
        let effects = vec![
            Effect::new(crate::effects::ScryEffect::you(1)),
            Effect::new(crate::effects::ScryEffect::new(2, PlayerFilter::Opponent)),
            Effect::new(crate::effects::ScryEffect::you(3)),
        ];
        assert_eq!(describe_repeated_scry_comma_then(&effects), None);
    }
}

/// Rejoin a fixed energy gain with a tagged sacrifice-or-energy-payment tail.
///
/// The shared tag proves that the sacrificed permanent and the mana-value
/// basis of the payment are the same object. That correlation is what makes
/// the authored `that creature` / `its mana value` wording safe; unrelated
/// sacrifice and payment tags stay on the generic renderer.
fn describe_energy_then_tagged_sacrifice_unless_payment(effects: &[Effect]) -> Option<String> {
    let [energy_effect, unless_effect] = effects else {
        return None;
    };
    let energy = structural_unwrap_render_wrappers(energy_effect)
        .downcast_ref::<crate::effects::EnergyCountersEffect>()?;
    if energy.player != PlayerFilter::You
        || !matches!(energy.count.unhinted(), Value::Fixed(amount) if *amount > 0)
    {
        return None;
    }

    let unless_pays = structural_unwrap_render_wrappers(unless_effect)
        .downcast_ref::<crate::effects::UnlessPaysEffect>()?;
    if unless_pays.player != PlayerFilter::You
        || unless_pays.leading_surface
        || unless_pays.before_delayed_step
    {
        return None;
    }
    let [sacrifice_effect] = unless_pays.effects.as_slice() else {
        return None;
    };
    let sacrifice = structural_unwrap_render_wrappers(sacrifice_effect)
        .downcast_ref::<crate::effects::SacrificeTargetEffect>()?;
    let ChooseSpec::Tagged(sacrifice_tag) = sacrifice.target.base() else {
        return None;
    };

    let [cost] = unless_pays.cost.costs() else {
        return None;
    };
    let payment = cost
        .effect_ref()?
        .downcast_ref::<crate::effects::PayEnergyEffect>()?;
    if payment.player != ChooseSpec::Player(PlayerFilter::You) {
        return None;
    }
    let Value::ManaValueOf(payment_object) = payment.amount.unhinted() else {
        return None;
    };
    if !matches!(payment_object.base(), ChooseSpec::Tagged(payment_tag) if payment_tag == sacrifice_tag)
    {
        return None;
    }

    Some(format!(
        "{}, then sacrifice that creature unless you pay an amount of {{E}} equal to its mana value",
        describe_effect(energy_effect).trim().trim_end_matches('.')
    ))
}

#[cfg(test)]
mod energy_sacrifice_unless_surface_tests {
    use super::*;

    fn effects(sacrifice_tag: &str, payment_tag: &str) -> Vec<Effect> {
        let sacrifice = Effect::new(crate::effects::SacrificeTargetEffect::new(
            ChooseSpec::Tagged(TagKey::from(sacrifice_tag)),
        ));
        let payment = Effect::new(crate::effects::PayEnergyEffect::new(
            Value::ManaValueOf(Box::new(ChooseSpec::Tagged(TagKey::from(payment_tag)))),
            ChooseSpec::Player(PlayerFilter::You),
        ));
        let cost = crate::costs::Cost::try_effect(payment)
            .expect("dynamic energy payment should be executable as a cost");
        vec![
            Effect::new(crate::effects::EnergyCountersEffect::you(4)),
            Effect::new(crate::effects::UnlessPaysEffect::new_total_cost(
                vec![sacrifice],
                PlayerFilter::You,
                crate::cost::TotalCost::from_cost(cost),
            )),
        ]
    }

    #[test]
    fn shared_tag_restores_that_creature_and_its_mana_value() {
        assert_eq!(
            describe_energy_then_tagged_sacrifice_unless_payment(&effects(
                "exchanged",
                "exchanged"
            ))
            .as_deref(),
            Some(
                "you get {E}{E}{E}{E}, then sacrifice that creature unless you pay an amount of {E} equal to its mana value"
            )
        );
    }

    #[test]
    fn different_payment_object_does_not_inherit_the_correlated_surface() {
        assert_eq!(
            describe_energy_then_tagged_sacrifice_unless_payment(&effects(
                "exchanged",
                "different"
            )),
            None
        );
    }
}

fn dream_cache_library_move(
    mode: &ironsmith_core::EffectMode<Effect>,
) -> Option<&crate::effects::MoveToZoneEffect> {
    let [effect] = mode.effects.as_slice() else {
        return None;
    };
    let move_effect = structural_unwrap_render_wrappers(effect)
        .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)?;
    if move_effect.zone != Zone::Library
        || move_effect.library_order.is_some()
        || move_effect.remainder_surface.is_some()
        || move_effect.exiled_with_source_surface.is_some()
        || move_effect.battlefield_controller != ironsmith_core::BattlefieldController::Preserve
        || move_effect.controller_surface_explicit
        || !move_effect.enters_with_counters.is_empty()
        || move_effect.enters_tapped
        || move_effect.enters_attacking
        || move_effect.enters_face_down
        || move_effect.enters_transformed
        || move_effect.transfer_exiled_with_source_links
    {
        return None;
    }
    let ChooseSpec::WithCount(inner, count) = move_effect.target.unhinted() else {
        return None;
    };
    if count != &ChoiceCount::exactly(2)
        || inner.unhinted()
            != &ChooseSpec::Object(
                ObjectFilter::default()
                    .in_zone(Zone::Hand)
                    .owned_by(PlayerFilter::You),
            )
    {
        return None;
    }
    Some(move_effect)
}

/// Restore the compact same-object destination choice without exposing the
/// internal modal transport. Both modes must move the same exact two cards
/// from the controller's hand to opposite ends of that player's library.
fn describe_draw_then_same_cards_top_or_bottom(
    sequence: &crate::effects::SequenceEffect,
) -> Option<String> {
    let [draw_effect, choose_effect] = sequence.effects.as_slice() else {
        return None;
    };
    let draw = structural_unwrap_render_wrappers(draw_effect)
        .downcast_ref::<crate::effects::DrawCardsEffect>()?;
    if draw.player != PlayerFilter::You || draw.count.unhinted() != &Value::Fixed(3) {
        return None;
    }
    let choose = structural_unwrap_render_wrappers(choose_effect)
        .downcast_ref::<crate::effects::ChooseModeEffect>()?;
    if choose.modes.len() != 2
        || !choose.common_prefix_effects.is_empty()
        || choose.chooser.as_ref() != Some(&PlayerFilter::You)
        || choose.min.unhinted() != &Value::Fixed(1)
        || choose.max.unhinted() != &Value::Fixed(1)
        || choose.allow_repeat
        || choose.random
        || choose.allow_repeated_modes
        || choose.spree
        || choose.tiered
        || !choose.mode_additional_mana_costs.is_empty()
        || choose.common_suffix_effect_count != 0
        || choose.disallow_previously_chosen_modes
        || choose.disallow_previously_chosen_modes_this_turn
        || choose.distinct_player_targets_per_mode || choose.optional_choice
        || choose.conditional_mode_range.is_some()
    {
        return None;
    }
    let first = dream_cache_library_move(&choose.modes[0])?;
    let second = dream_cache_library_move(&choose.modes[1])?;
    if first.target != second.target || !first.to_top || second.to_top {
        return None;
    }
    Some(
        "Draw three cards, then put two cards from your hand both on top of your library or both on the bottom of your library"
            .to_string(),
    )
}

#[cfg(test)]
mod draw_then_same_cards_destination_choice_tests {
    use super::*;

    fn sequence(count: ChoiceCount) -> crate::effects::SequenceEffect {
        let target = ChooseSpec::Object(
            ObjectFilter::default()
                .in_zone(Zone::Hand)
                .owned_by(PlayerFilter::You),
        )
        .with_count(count);
        let choose = crate::effects::ChooseModeEffect::choose_one(vec![
            ironsmith_core::EffectMode::new(
                "Put two cards from your hand both on top of your library",
                vec![Effect::new(
                    crate::effects::MoveToZoneEffect::to_top_of_library(target.clone()),
                )],
            ),
            ironsmith_core::EffectMode::new(
                "Put them both on the bottom of your library",
                vec![Effect::new(
                    crate::effects::MoveToZoneEffect::to_bottom_of_library(target),
                )],
            ),
        ])
        .with_chooser(PlayerFilter::You);
        crate::effects::SequenceEffect::comma_then(vec![
            Effect::draw(Value::Fixed(3)),
            Effect::new(choose),
        ])
    }

    #[test]
    fn same_exact_two_cards_top_or_bottom_compacts() {
        assert_eq!(
            describe_draw_then_same_cards_top_or_bottom(&sequence(ChoiceCount::exactly(2)))
                .as_deref(),
            Some(
                "Draw three cards, then put two cards from your hand both on top of your library or both on the bottom of your library"
            )
        );
    }

    #[test]
    fn different_count_does_not_inherit_the_compact_surface() {
        assert_eq!(
            describe_draw_then_same_cards_top_or_bottom(&sequence(ChoiceCount::exactly(1))),
            None
        );
    }
}

fn describe_target_player_life_loss_then_random_hand_reveal(effects: &[Effect]) -> Option<String> {
    let [target_effect, lose_effect, choose_effect, reveal_effect] = effects else {
        return None;
    };
    let target = structural_unwrap_render_wrappers(target_effect)
        .downcast_ref::<crate::effects::TargetOnlyEffect>()?;
    if target.explicit_declaration || target.chooser.is_some() {
        return None;
    }
    let ChooseSpec::Target(declared) = target.target.unhinted() else {
        return None;
    };
    let ChooseSpec::Player(declared_player) = declared.unhinted() else {
        return None;
    };
    let subject = match declared_player {
        PlayerFilter::Opponent => "Target opponent",
        PlayerFilter::Any => "Target player",
        _ => return None,
    };

    let lose = structural_unwrap_render_wrappers(lose_effect)
        .downcast_ref::<crate::effects::LoseLifeEffect>()?;
    let ChooseSpec::Player(losing_player) = lose.player.unhinted() else {
        return None;
    };
    if !matches!(
        losing_player,
        PlayerFilter::Target(inner) | PlayerFilter::AliasedTarget(inner)
            if inner.as_ref() == declared_player
    ) {
        return None;
    }

    let choose = structural_unwrap_render_wrappers(choose_effect)
        .downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    let expected_choose = crate::effects::ChooseObjectsEffect::new(
        ObjectFilter::default()
            .in_zone(Zone::Hand)
            .owned_by(PlayerFilter::Target(Box::new(declared_player.clone()))),
        ChoiceCount::exactly(1).at_random(),
        PlayerFilter::AliasedTarget(Box::new(declared_player.clone())),
        choose.tag.clone(),
    )
    .in_zone(Zone::Hand);
    if choose != &expected_choose {
        return None;
    }
    let reveal = structural_unwrap_render_wrappers(reveal_effect)
        .downcast_ref::<crate::effects::RevealTaggedEffect>()?;
    if reveal.tag != choose.tag {
        return None;
    }

    Some(format!(
        "{subject} loses {} life, then reveals a card at random from their hand",
        describe_value(&lose.amount)
    ))
}

/// "Exile any number of those cards, then put the rest back in any order."
/// (Dimir Machinations, Ancestral Knowledge): an any-number exile drawn from
/// a looked-at group, followed by reordering what remains of that group.
fn describe_exile_any_number_looked_then_reorder_rest(
    sequence: &crate::effects::SequenceEffect,
) -> Option<String> {
    let [exile_effect, reorder_effect] = sequence.effects.as_slice() else {
        return None;
    };
    let exile = exile_effect.downcast_ref::<crate::effects::ExileEffect>()?;
    let reorder = reorder_effect.downcast_ref::<crate::effects::ReorderLibraryTopEffect>()?;
    if exile.face_down
        || !exile.spec.count().is_any_number()
        || !matches!(exile.spec.base(), ChooseSpec::Tagged(tag) if *tag == reorder.tag)
        || reorder.chooser != PlayerFilter::You
    {
        return None;
    }
    match sequence.surface {
        ironsmith_core::SequenceSurface::CommaThen => Some(
            "Exile any number of those cards, then put the rest back in any order".to_string(),
        ),
        ironsmith_core::SequenceSurface::Coordinated => {
            Some("Exile any number of them and put the rest back in any order".to_string())
        }
        _ => None,
    }
}

/// "Search your library for up to two Forest cards and reveal them": a
/// multi-card search revealed as one group.
fn describe_plural_search_then_reveal(
    sequence: &crate::effects::SequenceEffect,
) -> Option<String> {
    if sequence.surface != ironsmith_core::SequenceSurface::Coordinated {
        return None;
    }
    let [choose_effect, reveal_effect] = sequence.effects.as_slice() else {
        return None;
    };
    let choose = choose_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    let reveal = reveal_effect.downcast_ref::<crate::effects::RevealTaggedEffect>()?;
    if !choose.is_search
        || reveal.tag != choose.tag
        || choose.count.max.is_some_and(|max| max <= 1)
    {
        return None;
    }
    let search = describe_effect(choose_effect);
    let search = normalize_imperative_you_clause(search.trim().trim_end_matches('.'));
    if search.is_empty() || search.contains(" reveal") {
        return None;
    }
    Some(format!("{} and reveal them", capitalize_first(&search)))
}

/// "Put one of them onto the battlefield tapped and the other into your
/// hand, then shuffle." (Flourishing Bloom-Kin, Viewpoint Synchronization):
/// the searched pool, an exact pick from it, the pick's complement, then one
/// move of each and the shuffle.
pub(super) fn describe_searched_partition_battlefield_and_hand(
    sequence: &crate::effects::SequenceEffect,
) -> Option<String> {
    if sequence.surface != ironsmith_core::SequenceSurface::CommaThen {
        return None;
    }
    let [pool_effect, choose_effect, rest_effect, battlefield_effect, hand_effect, shuffle_effect] =
        sequence.effects.as_slice()
    else {
        return None;
    };
    let pool = pool_effect.downcast_ref::<crate::effects::TagMatchingObjectsEffect>()?;
    let choose = choose_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    let rest = rest_effect.downcast_ref::<crate::effects::TagMatchingObjectsEffect>()?;
    let battlefield = structural_unwrap_render_wrappers(battlefield_effect)
        .downcast_ref::<crate::effects::ReturnAllToBattlefieldEffect>()?;
    let hand = structural_unwrap_render_wrappers(hand_effect)
        .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)?;
    let shuffle = shuffle_effect.downcast_ref::<crate::effects::ShuffleLibraryEffect>()?;
    let has = |filter: &ObjectFilter,
               tag: &crate::TagKey,
               relation: crate::filter::TaggedOpbjectRelation| {
        filter
            .tagged_constraints
            .iter()
            .any(|constraint| constraint.tag == *tag && constraint.relation == relation)
    };
    let picked = choose.count.max.filter(|max| *max == choose.count.min && *max > 0)?;
    if choose.is_search
        || choose.chooser != PlayerFilter::You
        || !has(
            &choose.filter,
            &pool.tag,
            crate::filter::TaggedOpbjectRelation::IsTaggedObject,
        )
        || !has(
            &rest.filter,
            &pool.tag,
            crate::filter::TaggedOpbjectRelation::IsTaggedObject,
        )
        || !has(
            &rest.filter,
            &choose.tag,
            crate::filter::TaggedOpbjectRelation::IsNotTaggedObject,
        )
        || !has(
            &battlefield.filter,
            &choose.tag,
            crate::filter::TaggedOpbjectRelation::IsTaggedObject,
        )
        || battlefield.face_down
        || hand.zone != Zone::Hand
        || !matches!(hand.target.base(), ChooseSpec::Tagged(tag) if *tag == rest.tag)
        || shuffle.player != PlayerFilter::You
        || shuffle.target_spec.is_some()
    {
        return None;
    }
    let picked = number_word(picked as i32).unwrap_or_else(|| picked.to_string());
    let tapped = if battlefield.tapped { " tapped" } else { "" };
    Some(format!(
        "Put {picked} of them onto the battlefield{tapped} and the other into your hand, then shuffle"
    ))
}

/// "its controller reveals cards from the top of their library until they
/// reveal a creature card, puts that card onto the battlefield, then puts the
/// rest on the bottom of their library in a random order" (Chaos Mutation):
/// one comma-then consult program whose verbs agree with the revealing player.
fn describe_consult_battlefield_then_bottom_rest(
    sequence: &crate::effects::SequenceEffect,
) -> Option<String> {
    if sequence.surface != ironsmith_core::SequenceSurface::CommaThen {
        return None;
    }
    let [consult_effect, move_effect, remainder_effect] = sequence.effects.as_slice() else {
        return None;
    };
    let consult = structural_unwrap_render_wrappers(consult_effect)
        .downcast_ref::<crate::effects::ConsultTopOfLibraryEffect>()?;
    let moved = structural_unwrap_render_wrappers(move_effect)
        .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)?;
    let remainder =
        remainder_effect.downcast_ref::<crate::effects::PutTaggedRemainderOnLibraryBottomEffect>()?;
    if consult.mode != crate::effects::consult_helpers::LibraryConsultMode::Reveal
        || !matches!(
            consult.stop_rule,
            crate::effects::ConsultTopOfLibraryStopRule::FirstMatch
                | crate::effects::ConsultTopOfLibraryStopRule::MatchCount(Value::Fixed(1))
        )
        || consult.max_exposed.is_some()
        || moved.zone != Zone::Battlefield
        || moved.enters_tapped
        || moved.battlefield_controller != crate::effects::BattlefieldController::Preserve
        || !matches!(moved.target.base(), ChooseSpec::Tagged(tag) if *tag == consult.match_tag)
        || remainder.tag != consult.all_tag
        || remainder.keep_tagged.as_ref() != Some(&consult.match_tag)
    {
        return None;
    }
    let player = describe_player_filter(&consult.player);
    if player == "you" {
        return None;
    }
    let order = match remainder.order {
        crate::effects::consult_helpers::LibraryBottomOrder::Random => " in a random order",
        crate::effects::consult_helpers::LibraryBottomOrder::ChooserChooses => " in any order",
    };
    let selection = describe_single_search_filter_in_zone(&consult.filter, Zone::Library);
    Some(format!(
        "{player} {} cards from the top of their library until they reveal {selection}, {} that card onto the battlefield, then {} the rest on the bottom of their library{order}",
        player_verb(&player, "reveal", "reveals"),
        player_verb(&player, "put", "puts"),
        player_verb(&player, "put", "puts"),
    ))
}

fn describe_comma_then_sequence(sequence: &crate::effects::SequenceEffect) -> Option<String> {
    with_named_player_target_scope(|| describe_comma_then_sequence_body(sequence))
}

fn describe_comma_then_sequence_body(
    sequence: &crate::effects::SequenceEffect,
) -> Option<String> {
    if !matches!(
        sequence.surface,
        ironsmith_core::SequenceSurface::CommaThen
            | ironsmith_core::SequenceSurface::RepeatedCommaThen
    ) {
        return None;
    }
    if let Some(compact) = describe_draw_then_same_cards_top_or_bottom(sequence) {
        return Some(compact);
    }
    if let Some(compact) = describe_looked_keep_one_rest_bottom_then_draw(&sequence.effects) {
        return Some(compact);
    }
    // "Choose up to one target creature, then airbend all other creatures."
    if let [target_effect, rest @ ..] = sequence.effects.as_slice()
        && structural_unwrap_render_wrappers(target_effect)
            .downcast_ref::<crate::effects::TargetOnlyEffect>()
            .is_some()
        && let Some((airbend, consumed)) = describe_airbend_prefix(rest)
        && consumed == rest.len()
    {
        let target = describe_effect(target_effect);
        let target = target.trim().trim_end_matches('.');
        if !target.is_empty() && !target.contains(". ") {
            return Some(format!(
                "{}, then {}",
                capitalize_first(target),
                lowercase_first(&airbend)
            ));
        }
    }
    // "Discard any number of cards, then investigate twice for each card
    // discarded this way": the repeat count reads the discard's own receipt.
    if let [discard_effect, investigate_effect] = sequence.effects.as_slice()
        && let Some(with_id) = discard_effect.downcast_ref::<crate::effects::WithIdEffect>()
        && with_id
            .effect
            .downcast_ref::<crate::effects::DiscardEffect>()
            .is_some()
        && let Some(investigate) =
            investigate_effect.downcast_ref::<crate::effects::InvestigateEffect>()
        && investigate.player == PlayerFilter::You
        && investigate.count.has_surface_hint(ValueSurfaceHint::ForEach)
    {
        let multiplier = match investigate.count.unhinted() {
            Value::EffectValue(id) if *id == with_id.id => Some(1),
            Value::Scaled(inner, factor) if matches!(inner.unhinted(), Value::EffectValue(id) if *id == with_id.id) => Some(*factor),
            _ => None,
        };
        if let Some(multiplier) = multiplier {
            let repetitions = match multiplier {
                1 => String::new(),
                2 => " twice".to_string(),
                n => format!(" {n} times"),
            };
            let discard = describe_effect(discard_effect);
            let discard = discard.trim().trim_end_matches('.');
            if !discard.is_empty() && !discard.contains(". ") {
                return Some(format!(
                    "{}, then investigate{repetitions} for each card discarded this way",
                    capitalize_first(discard)
                ));
            }
        }
    }
    if let Some(compact) = describe_target_player_count_draw_pair(&sequence.effects) {
        return Some(compact);
    }
    if let Some(compact) = describe_target_player_lose_discard_choose_sacrifice(&sequence.effects) {
        return Some(compact);
    }
    if let Some(compact) = describe_repeated_scry_comma_then(&sequence.effects) {
        return Some(compact);
    }
    if let Some(compact) = describe_energy_then_tagged_sacrifice_unless_payment(&sequence.effects) {
        return Some(compact);
    }
    if let Some(compact) =
        describe_target_player_life_loss_then_random_hand_reveal(&sequence.effects)
    {
        return Some(compact);
    }
    if let Some(compact) = describe_target_player_resource_coordination(&sequence.effects) {
        return Some(compact);
    }
    if let [look_effect, exile_effect, grant_effect] = sequence.effects.as_slice()
        && let Some(look) = look_effect.downcast_ref::<crate::effects::LookAtTopCardsEffect>()
        && let Some(exile) = exile_effect.downcast_ref::<crate::effects::ExileEffect>()
        && let Some(grant) = grant_effect
            .downcast_ref::<crate::effects::GrantPlayTaggedEffect>()
            .filter(|permission| permission.alternative_cost.is_none())
        && let Some(compact) =
            describe_look_at_top_exile_face_down_then_play_while_exiled(look, exile, grant)
    {
        // A comma-then source can still carry an authored sentence boundary:
        // the look and exile are the procedure, while the persistent play
        // permission begins a new sentence. Prove the exact shared tag and
        // duration before restoring that surface so helper identities never
        // leak into rules text.
        return Some(compact);
    }
    if let Some(compact) = describe_lki_control_choose_attach_sequence(&sequence.effects) {
        return Some(compact);
    }
    let visible = sequence
        .effects
        .iter()
        .map(structural_unwrap_render_wrappers)
        .filter(|effect| {
            effect
                .downcast_ref::<crate::effects::TargetOnlyEffect>()
                .is_none_or(|target| target.explicit_declaration)
        })
        .collect::<Vec<_>>();
    if let Some(compact) = describe_reveal_hand_choose_discard_inline(&visible) {
        return Some(compact);
    }
    let effect_refs = sequence.effects.iter().collect::<Vec<_>>();
    if let Some((compact, consumed)) = describe_looked_card_selected_partition(&effect_refs)
        && consumed == sequence.effects.len()
    {
        return Some(compact);
    }
    if sequence.effects.len() > 2
        && let Some(compact) = describe_source_and_plural_cost_set_exile(
            &sequence.effects[sequence.effects.len() - 2..],
        )
    {
        let leading = describe_effect_list(&sequence.effects[..sequence.effects.len() - 2]);
        let leading = leading.trim().trim_end_matches('.');
        if !leading.is_empty() {
            return Some(format!(
                "{}, then {}",
                capitalize_first(leading),
                lowercase_first(&compact)
            ));
        }
    }
    // Dynamic token characteristics lower as a tagged creation followed by a
    // typed base-P/T setter. Keep that pair in the authored `then` arm so a
    // delayed cleanup carried by the creation cannot be rendered before the
    // token's P/T definition.
    if let [leading_effect, create_effect, set_pt_effect] = sequence.effects.as_slice()
        && structural_unwrap_render_wrappers(leading_effect)
            .downcast_ref::<crate::effects::TargetOnlyEffect>()
            .is_none()
        && let Some(token_text) =
            describe_create_token_then_set_base_pt_bundle(&[create_effect, set_pt_effect])
    {
        let leading = describe_effect(leading_effect);
        let leading = leading.trim().trim_end_matches('.');
        let token_text = token_text.trim().trim_end_matches('.');
        if !leading.is_empty() && !token_text.is_empty() {
            return Some(format!(
                "{}, then {}",
                capitalize_first(leading),
                lowercase_first(token_text)
            ));
        }
    }
    // A comma-then boundary is at least as strong a license for the
    // ", then" join as a plain coordinated one, so the mill/selection
    // compactor applies here too ("Mill four cards, then you may return a
    // permanent card from among them to your hand").
    if let Some(compact) = describe_coordinated_mill_then_collection_selection(&sequence.effects) {
        return Some(compact);
    }
    if let [look_effect, choose_effect, move_effect, shuffle_effect] = sequence.effects.as_slice()
        && let Some(look_at_top) =
            look_effect.downcast_ref::<crate::effects::LookAtTopCardsEffect>()
        && let Some(choose) = choose_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()
        && let Some(shuffle) = shuffle_effect.downcast_ref::<crate::effects::ShuffleLibraryEffect>()
        && let Some(compact) = describe_looked_battlefield_then_shuffle(
            look_at_top,
            choose,
            move_effect,
            shuffle,
            false,
            true,
        )
    {
        return Some(compact);
    }
    // A choice consumed by the final instruction belongs to its clause
    // ("Draw a card, then exile a card from your hand face down").
    if let [leading @ .., choose_effect, consumer] = sequence.effects.as_slice()
        && !leading.is_empty()
        && choose_effect
            .downcast_ref::<crate::effects::ChooseObjectsEffect>()
            .is_some()
    {
        let pair = describe_effect_list(&[choose_effect.clone(), consumer.clone()]);
        let pair = normalize_imperative_you_clause(pair.trim().trim_end_matches('.'));
        let lead = describe_effect_list(leading);
        let lead = lead.trim().trim_end_matches('.');
        if !pair.is_empty()
            && !pair.contains(". ")
            && !pair.contains(", ")
            && !lead.is_empty()
            && !lead.contains(". ")
        {
            return Some(format!(
                "{}, then {}",
                capitalize_first(lead),
                lowercase_first(&pair)
            ));
        }
    }
    // Give the flat, tag-aware clause compactor a chance to consume the
    // complete authored sequence before splitting off its final action.
    // This preserves producers such as an exact graveyard choice with their
    // linked consumer ("mill ..., then return ...") instead of exposing the
    // internal choose/tag scaffolding as a separate sentence.
    if let Some(compact) = describe_effect_clause_list(&sequence.effects) {
        let compact = compact.trim().trim_end_matches('.');
        if compact.contains(", then ") && !compact.contains(". ") {
            return Some(capitalize_first(compact));
        }
    }

    // "..., then destroy target creature of an opponent's choice" (Diaochan,
    // Artful Beauty): a target another player declares, consumed by the
    // final destroy, reads as that player's choice on the destroy itself.
    if let [leading @ .., declaration, destroy] = sequence.effects.as_slice()
        && !leading.is_empty()
        && let Some(tagged) = declaration.downcast_ref::<crate::effects::TaggedEffect>()
        && let Some(target_only) = tagged
            .effect
            .downcast_ref::<crate::effects::TargetOnlyEffect>()
        && let Some(chooser) = target_only.chooser.as_ref()
        && !matches!(chooser, PlayerFilter::You)
        && let Some(destroy) =
            structural_unwrap_render_wrappers(destroy).downcast_ref::<crate::effects::DestroyEffect>()
        && matches!(&destroy.spec, ChooseSpec::Tagged(tag) if *tag == tagged.tag)
    {
        let leading = describe_effect_list(leading);
        let leading = leading.trim().trim_end_matches('.');
        if !leading.is_empty() && !leading.contains(". ") {
            return Some(format!(
                "{}, then destroy {} of {}'s choice",
                capitalize_first(leading),
                describe_choose_spec(&target_only.target),
                describe_player_filter(chooser)
            ));
        }
    }

    let visible_indices = sequence
        .effects
        .iter()
        .enumerate()
        .filter_map(|(index, effect)| {
            structural_unwrap_render_wrappers(effect)
                .downcast_ref::<crate::effects::TargetOnlyEffect>()
                .is_none()
                .then_some(index)
        })
        .collect::<Vec<_>>();
    if let [first_index, second_index] = visible_indices.as_slice() {
        let first = &sequence.effects[*first_index];
        let second = structural_unwrap_render_wrappers(&sequence.effects[*second_index]);
        if let Some(draw) = draw_cards_view(first)
            && let Some(discard) = second.downcast_ref::<crate::effects::DiscardEffect>()
            && let Some(rendered) = describe_draw_then_discard(draw, discard)
        {
            return Some(rendered);
        }
    }

    let boundary = *visible_indices.last()?;
    if boundary == 0 {
        return None;
    }
    let leading = describe_effect_list(&sequence.effects[..boundary]);
    // The trailing instructions refer back to players the leading ones
    // already targeted ("... for each Zombie that player controls").
    for effect in &sequence.effects[..boundary] {
        note_named_player_target(structural_unwrap_render_wrappers(effect));
    }
    let trailing = describe_effect_list(&sequence.effects[boundary..]);
    let leading = leading.trim().trim_end_matches('.');
    let trailing = trailing.trim().trim_end_matches('.');
    if leading.is_empty() || trailing.is_empty() {
        return None;
    }
    Some(format!(
        "{}, then {}",
        capitalize_first(leading),
        lowercase_first(trailing)
    ))
}

/// A coordinated source modification followed by source damage to its
/// controller is one shared-subject predicate: "this creature gets ... and
/// deals ... to you".  Both effects must structurally point at the source,
/// while the damage effect must structurally target that source's controller.
/// The standalone damage renderer uses an imperative ("Deal ..."), so the
/// coordinator conjugates that typed predicate under the source subject.
fn describe_coordinated_source_continuous_then_damage_controller(
    effects: &[Effect],
) -> Option<String> {
    let [continuous_effect, damage_effect] = effects else {
        return None;
    };
    let continuous = structural_unwrap_render_wrappers(continuous_effect)
        .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    if !matches!(
        continuous.target_spec.as_ref().map(ChooseSpec::base),
        Some(ChooseSpec::Source)
    ) {
        return None;
    }
    let damage = structural_unwrap_render_wrappers(damage_effect)
        .downcast_ref::<crate::effects::DealDamageEffect>()?;
    if damage.target != ChooseSpec::SourceController {
        return None;
    }

    let continuous_text = describe_effect(continuous_effect)
        .trim()
        .trim_end_matches('.')
        .to_string();
    let damage_text = describe_effect(damage_effect)
        .trim()
        .trim_end_matches('.')
        .to_string();
    for subject in [
        "This creature ",
        "This artifact ",
        "This enchantment ",
        "This land ",
        "This permanent ",
        "This source ",
        "It ",
        "this creature ",
        "this artifact ",
        "this enchantment ",
        "this land ",
        "this permanent ",
        "this source ",
        "it ",
    ] {
        if continuous_text.starts_with(subject) {
            let damage_predicate = [
                subject,
                "This creature ",
                "This permanent ",
                "This source ",
                "It ",
                "this creature ",
                "this permanent ",
                "this source ",
                "it ",
            ]
            .into_iter()
            .find_map(|prefix| damage_text.strip_prefix(prefix))
            .unwrap_or(&damage_text);
            let damage_predicate = if damage_predicate.starts_with("deals ") {
                damage_predicate.to_string()
            } else {
                damage_predicate
                    .strip_prefix("deal ")
                    .or_else(|| damage_predicate.strip_prefix("Deal "))
                    .map(|tail| format!("deals {tail}"))?
            };
            return Some(format!(
                "{} and {damage_predicate}",
                capitalize_first(&continuous_text)
            ));
        }
    }
    None
}

/// Fold a lowering-only target declaration into a mixed restriction and
/// subtype-modification chain. Both runtime actions must reference the exact
/// declaration tag, so this cannot conflate independently chosen targets.
fn describe_target_cant_block_then_add_subtypes(effects: &[Effect]) -> Option<String> {
    let [target_effect, cant_effect, subtype_effect] = effects else {
        return None;
    };
    let target = structural_unwrap_render_wrappers(target_effect)
        .downcast_ref::<crate::effects::TargetOnlyEffect>()?;
    if target.explicit_declaration || target.chooser.is_some() {
        return None;
    }
    let ChooseSpec::Target(inner) = target.target.unhinted() else {
        return None;
    };
    let ChooseSpec::Object(_) = inner.unhinted() else {
        return None;
    };
    let subject = describe_choose_spec(&target.target);
    if subject != "target creature" {
        return None;
    }
    let target_tag = wrapped_effect_tag(target_effect)?;

    let cant = structural_unwrap_render_wrappers(cant_effect)
        .downcast_ref::<crate::effects::CantEffect>()?;
    let crate::effect::Restriction::Block(restricted) = &cant.restriction else {
        return None;
    };
    if cant.duration != Until::EndOfTurn
        || cant.start != crate::effect::RestrictionStart::Immediate
        || !object_filter_has_tagged_constraint(restricted, target_tag)
    {
        return None;
    }

    let subtype = structural_unwrap_render_wrappers(subtype_effect)
        .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    if subtype.until != Until::EndOfTurn
        || subtype.condition.is_some()
        || !subtype.additional_modifications.is_empty()
        || !subtype.runtime_modifications.is_empty()
        || !matches!(
            subtype.modification.as_ref(),
            Some(crate::continuous::Modification::AddSubtypes(subtypes)) if !subtypes.is_empty()
        )
        || !subtype
            .target_spec
            .as_ref()
            .is_some_and(|spec| choose_spec_has_tagged_constraint(spec, target_tag))
    {
        return None;
    }
    let subtype_clauses = describe_apply_continuous_clauses(subtype, false);
    let [subtype_clause] = subtype_clauses.as_slice() else {
        return None;
    };
    let duration = describe_apply_continuous_tail(subtype)?;
    Some(format!(
        "{} can't block this turn and {subtype_clause} {duration}",
        capitalize_first(&subject)
    ))
}

/// Rejoin a source animation and its same-source unblockable restriction.
/// The complete animation stays with the established typed renderer so its
/// power/toughness, colors, subtypes, retained types, and duration remain
/// authoritative; this helper only restores the shared source subject.
fn describe_source_animation_then_unblockable(effects: &[Effect]) -> Option<String> {
    let [animation_effect, cant_effect] = effects else {
        return None;
    };
    let animation = structural_unwrap_render_wrappers(animation_effect)
        .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    if animation.until != Until::EndOfTurn
        || animation.condition.is_some()
        || animation.animation_pt_surface
            != Some(ironsmith_core::AnimationPtSurface::LeadingPowerToughness)
        || !matches!(
            animation.target_spec.as_ref().map(ChooseSpec::base),
            Some(ChooseSpec::Source)
        )
        || !matches!(
            animation.modification.as_ref(),
            Some(
                crate::continuous::Modification::AddCardTypes(types)
                    | crate::continuous::Modification::SetCardTypes(types)
            ) if types.contains(&CardType::Creature)
        )
        || !animation
            .additional_modifications
            .iter()
            .any(|modification| {
                matches!(
                    modification,
                    crate::continuous::Modification::SetPowerToughness { .. }
                )
            })
    {
        return None;
    }
    let source_reference_surface = animation.source_reference_surface.clone();

    let cant = structural_unwrap_render_wrappers(cant_effect)
        .downcast_ref::<crate::effects::CantEffect>()?;
    let crate::effect::Restriction::BeBlocked(restricted) = &cant.restriction else {
        return None;
    };
    if cant.duration != Until::EndOfTurn
        || cant.start != crate::effect::RestrictionStart::Immediate
        || !restricted.source
    {
        return None;
    }

    let animation = describe_effect(animation_effect);
    let mut animation = animation.trim().trim_end_matches('.').to_string();
    if let Some(crate::target::SourceReferenceSurface::ThisPermanentType(source_type)) =
        source_reference_surface.as_ref()
        && !source_type.to_ascii_lowercase().starts_with("this ")
        && animation
            .to_ascii_lowercase()
            .starts_with(&format!("{} ", source_type.to_ascii_lowercase()))
    {
        animation = format!("This {}", lowercase_first(&animation));
    }
    (!animation.is_empty() && !animation.contains(". "))
        .then(|| format!("{animation} and can't be blocked this turn"))
}

/// Rejoin a source animation with protection from every color of the spell
/// that triggered the ability. The executable representation expands the
/// dynamic color set into five independently gated fixed-color protection
/// grants; this matcher proves that complete WUBRG partition before restoring
/// the authored compact surface.
fn describe_source_animation_with_triggering_spell_color_protection(
    effects: &[Effect],
) -> Option<String> {
    let [animation_effect, conditional_effects @ ..] = effects else {
        return None;
    };
    if conditional_effects.len() != 5 {
        return None;
    }

    let animation = structural_unwrap_render_wrappers(animation_effect)
        .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    if animation.until != Until::Forever
        || animation.condition.is_some()
        || !animation.runtime_modifications.is_empty()
        || animation.source_type.is_some()
        || animation.set_quantifier_surface.is_some()
        || animation.type_retention_surface.is_some()
        || animation.animation_duration_surface.is_some()
        || animation.lock_filter_at_resolution
        || !animation.resolve_set_pt_values_at_resolution
        || animation.require_creature_target
        || animation.animation_pt_surface
            != Some(ironsmith_core::AnimationPtSurface::LeadingPowerToughness)
        || !matches!(
            animation.target_spec.as_ref().map(ChooseSpec::unhinted),
            Some(ChooseSpec::Source)
        )
        || !matches!(
            animation.modification.as_ref(),
            Some(crate::continuous::Modification::SetCardTypes(types))
                if types.as_slice() == [CardType::Creature]
        )
        || animation.additional_modifications.len() != 3
        || !matches!(
            animation.additional_modifications[0],
            crate::continuous::Modification::SetPowerToughness {
                power: Value::Fixed(4),
                toughness: Value::Fixed(4),
                sublayer: crate::continuous::PtSublayer::Setting,
            }
        )
        || !matches!(
            animation.additional_modifications[1],
            crate::continuous::Modification::RemoveAllSubtypesOfFamily(
                crate::types::SubtypeFamily::Creature
            )
        )
        || !matches!(
            &animation.additional_modifications[2],
            crate::continuous::Modification::AddSubtypes(subtypes)
                if subtypes.as_slice() == [crate::types::Subtype::Giant]
        )
    {
        return None;
    }

    let expected_colors = [
        crate::color::ColorSet::WHITE,
        crate::color::ColorSet::BLUE,
        crate::color::ColorSet::BLACK,
        crate::color::ColorSet::RED,
        crate::color::ColorSet::GREEN,
    ];
    let mut seen_colors = Vec::with_capacity(expected_colors.len());
    for effect in conditional_effects {
        let conditional = structural_unwrap_render_wrappers(effect)
            .downcast_ref::<crate::effects::ConditionalEffect>()?;
        let crate::effect::Condition::TaggedObjectMatches(tag, filter) = &conditional.condition
        else {
            return None;
        };
        let mut expected_filter = ObjectFilter::default();
        expected_filter.colors = filter.colors;
        let Some(color) = filter.colors else {
            return None;
        };
        if tag.as_str() != "triggering"
            || filter != &expected_filter
            || conditional.surface != ironsmith_core::ConditionalSurface::LeadingIf
            || !conditional.if_false.is_empty()
        {
            return None;
        }
        let [grant_effect] = conditional.if_true.as_slice() else {
            return None;
        };
        let grant = structural_unwrap_render_wrappers(grant_effect)
            .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
        let Some(crate::continuous::Modification::AddAbility(ability)) = &grant.modification else {
            return None;
        };
        if grant.until != Until::Forever
            || grant.condition.is_some()
            || !grant.additional_modifications.is_empty()
            || !grant.runtime_modifications.is_empty()
            || grant.source_type.is_some()
            || grant.source_reference_surface.is_some()
            || grant.set_quantifier_surface.is_some()
            || grant.type_retention_surface.is_some()
            || grant.animation_pt_surface.is_some()
            || grant.animation_duration_surface.is_some()
            || grant.lock_filter_at_resolution
            || grant.resolve_set_pt_values_at_resolution
            || grant.require_creature_target
            || grant.grant_only_if_absent
            || !matches!(
                grant.target_spec.as_ref().map(ChooseSpec::unhinted),
                Some(ChooseSpec::Source)
            )
            || ability.protection_from() != Some(&crate::ability::ProtectionFrom::Color(color))
        {
            return None;
        }
        seen_colors.push(color);
    }
    if expected_colors
        .iter()
        .any(|expected| seen_colors.iter().filter(|seen| *seen == expected).count() != 1)
    {
        return None;
    }

    Some(
        "it becomes a 4/4 Giant creature with protection from each of that spell's colors"
            .to_string(),
    )
}

/// The recipient selected by one coordinated action whose following life
/// gain belongs to the effect controller instead.
enum CoordinatedActionRecipient<'a> {
    Damage(&'a ChooseSpec),
    Player(&'a PlayerFilter),
}

fn declared_target_matches_player(
    declared_target: &ChooseSpec,
    action_player: &PlayerFilter,
) -> bool {
    let ChooseSpec::Target(declared) = declared_target.unhinted() else {
        return false;
    };
    let ChooseSpec::Player(declared_player) = declared.unhinted() else {
        return false;
    };
    matches!(
        action_player,
        PlayerFilter::Target(action_player) | PlayerFilter::AliasedTarget(action_player)
            if declared_player == action_player.as_ref()
    )
}

/// Render one coordinated action followed by life gain for its controller.
/// The two effects have different grammatical subjects, so the generic
/// coordinated-clause joiner must not elide `you` from the second action. An
/// implicit target declaration is accepted only when it exactly matches the
/// action's typed recipient.
fn describe_coordinated_action_then_you_gain_life(effects: &[Effect]) -> Option<String> {
    let (target_only, action_effect, gain_effect) = match effects {
        [action_effect, gain_effect] => (None, action_effect, gain_effect),
        [target_effect, action_effect, gain_effect] => {
            let target = structural_unwrap_render_wrappers(target_effect)
                .downcast_ref::<crate::effects::TargetOnlyEffect>()?;
            if target.explicit_declaration || target.chooser.is_some() {
                return None;
            }
            (Some(target), action_effect, gain_effect)
        }
        _ => return None,
    };
    let rendered_action = structural_unwrap_render_wrappers(action_effect);
    let action_recipient = if let Some(with_source) =
        rendered_action.downcast_ref::<crate::effects::ExecuteWithSourceEffect>()
    {
        let damage = structural_unwrap_render_wrappers(&with_source.effect)
            .downcast_ref::<crate::effects::DealDamageEffect>()?;
        CoordinatedActionRecipient::Damage(&damage.target)
    } else if let Some(damage) = rendered_action.downcast_ref::<crate::effects::DealDamageEffect>()
    {
        CoordinatedActionRecipient::Damage(&damage.target)
    } else if let Some(mill) = rendered_action.downcast_ref::<crate::effects::MillEffect>() {
        CoordinatedActionRecipient::Player(&mill.player)
    } else if let Some(discard) = rendered_action.downcast_ref::<crate::effects::DiscardEffect>() {
        CoordinatedActionRecipient::Player(&discard.player)
    } else {
        return None;
    };
    let gain = structural_unwrap_render_wrappers(gain_effect)
        .downcast_ref::<crate::effects::GainLifeEffect>()?;
    if gain.player != ChooseSpec::Player(PlayerFilter::You) {
        return None;
    }
    match (target_only, action_recipient) {
        (Some(target), CoordinatedActionRecipient::Damage(action_target))
            if &target.target == action_target => {}
        (Some(target), CoordinatedActionRecipient::Player(action_player))
            if declared_target_matches_player(&target.target, action_player) => {}
        (None, CoordinatedActionRecipient::Damage(_)) => {}
        _ => return None,
    }

    let action_text = describe_effect(action_effect);
    let action_text = action_text.trim().trim_end_matches('.');
    let gain_text = describe_effect(gain_effect);
    let gain_text = gain_text.trim().trim_end_matches('.');
    let gain_tail = gain_text
        .strip_prefix("You ")
        .or_else(|| gain_text.strip_prefix("you "))
        .unwrap_or(gain_text);
    let gain_tail = lowercase_first(gain_tail);
    if !gain_tail.starts_with("gain ") || action_text.contains(". ") || gain_tail.contains(". ") {
        return None;
    }

    let (action_head, action_basis) = action_text
        .split_once(", where X is ")
        .map_or((action_text, None), |(head, basis)| (head, Some(basis)));
    let (gain_head, gain_basis) = gain_tail
        .split_once(", where X is ")
        .map_or((gain_tail.as_str(), None), |(head, basis)| {
            (head, Some(basis))
        });
    let basis = match (action_basis, gain_basis) {
        (Some(left), Some(right)) if left == right => Some(left),
        (Some(basis), None) | (None, Some(basis)) => Some(basis),
        (None, None) => None,
        _ => return None,
    };
    Some(format!(
        "{} and you {gain_head}{}",
        capitalize_first(action_head),
        basis.map_or_else(String::new, |basis| format!(", where X is {basis}"))
    ))
}

fn describe_size_free_animation(sequence: &crate::effects::SequenceEffect) -> Option<String> {
    use crate::continuous::Modification;
    fn flatten<'a>(
        sequence: &'a crate::effects::SequenceEffect,
        leaves: &mut Vec<&'a Effect>,
    ) -> Option<()> {
        if sequence.surface != ironsmith_core::SequenceSurface::Coordinated
            || sequence.result_label.is_some()
        {
            return None;
        }
        for effect in &sequence.effects {
            if let Some(inner) = effect.downcast_ref::<crate::effects::SequenceEffect>() {
                flatten(inner, leaves)?;
            } else {
                leaves.push(effect);
            }
        }
        Some(())
    }
    let mut leaves = Vec::new();
    flatten(sequence, &mut leaves)?;
    let applies = leaves
        .iter()
        .map(|effect| {
            structural_unwrap_render_wrappers(effect)
                .downcast_ref::<crate::effects::ApplyContinuousEffect>()
        })
        .collect::<Option<Vec<_>>>()?;
    let first = *applies.first()?;
    let Some(Modification::AddCardTypes(types)) = &first.modification else {
        return None;
    };
    if !types.contains(&CardType::Creature) {
        return None;
    }
    if applies.iter().any(|apply| {
        apply.target != first.target
            || apply.until != first.until
            || apply.target_spec.as_ref().map(ChooseSpec::base)
                != first.target_spec.as_ref().map(ChooseSpec::base)
            || apply.condition.is_some()
            || !apply.additional_modifications.is_empty()
            || !apply.runtime_modifications.is_empty()
            || apply.animation_pt_surface.is_some()
    }) {
        return None;
    }
    let (_, plural_target) = describe_apply_continuous_target(first);
    let mut merged = first.clone();
    let mut grants = Vec::new();
    let mut has_subtype = false;
    for apply in applies.iter().skip(1) {
        match &apply.modification {
            Some(Modification::AddSubtypes(subtypes))
                if grants.is_empty() && !subtypes.is_empty() =>
            {
                has_subtype = true;
                merged
                    .additional_modifications
                    .push(apply.modification.clone()?);
            }
            Some(Modification::SetColors(_)) if grants.is_empty() => merged
                .additional_modifications
                .push(apply.modification.clone()?),
            Some(Modification::AddAbility(_)) | Some(Modification::AddAbilityGeneric(_)) => {
                grants.extend(describe_apply_continuous_clauses_with_self_subject(
                    apply,
                    plural_target,
                    "this creature",
                ));
            }
            _ => return None,
        }
    }
    if !has_subtype {
        return None;
    }
    // Adding the card type preserves the existing types independently of any
    // characteristic-setting ability granted by the following clause.
    merged.type_retention_surface =
        Some(ironsmith_core::TypeRetentionSurface::InAdditionToOtherTypes);
    let mut text = describe_apply_continuous_effect(&merged)?;
    if !grants.is_empty() {
        text.push_str(" and ");
        text.push_str(&join_with_and(&grants));
    }
    Some(text)
}

fn describe_referenced_unblockable_then_characteristics(effects: &[Effect]) -> Option<String> {
    let [restriction, modification] = effects else {
        return None;
    };
    let cant = structural_unwrap_render_wrappers(restriction)
        .downcast_ref::<crate::effects::CantEffect>()?;
    let crate::effect::Restriction::BeBlocked(filter) = &cant.restriction else {
        return None;
    };
    let Some(crate::target::SourceReferenceSurface::ThisPermanentType(subject)) =
        &filter.source_surface
    else {
        return None;
    };
    let [constraint] = filter.tagged_constraints.as_slice() else {
        return None;
    };
    if !subject.starts_with("that ")
        || constraint.relation != crate::filter::TaggedOpbjectRelation::IsTaggedObject
        || cant.duration != Until::EndOfTurn
        || cant.start != crate::effect::RestrictionStart::Immediate
    {
        return None;
    }
    let continuous = structural_unwrap_render_wrappers(modification)
        .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    if continuous.target_spec.as_ref().map(ChooseSpec::base)
        != Some(&ChooseSpec::Tagged(constraint.tag.clone()))
        || continuous.until != Until::EndOfTurn
        || continuous.condition.is_some()
        || !continuous.additional_modifications.is_empty()
        || !continuous.runtime_modifications.is_empty()
        || !matches!(
            continuous.modification,
            Some(crate::continuous::Modification::SetPowerToughness { .. })
        )
    {
        return None;
    }
    let clauses = describe_apply_continuous_clauses(continuous, false);
    let [clause] = clauses.as_slice() else {
        return None;
    };
    let duration = describe_apply_continuous_tail(continuous)?;
    Some(format!(
        "{} can't be blocked this turn and {clause} {duration}",
        capitalize_first(subject)
    ))
}

/// "Target creature with power 2 or less gains haste until end of turn and
/// can't be blocked this turn" (Break Through the Line): an instruction on
/// some objects, a re-selection of those same objects, and their
/// unblockability share one subject. A leading declaration of the
/// instruction's own target is the target the instruction names (Kang
/// Dynasty).
fn describe_action_then_same_objects_unblockable(effects: &[Effect]) -> Option<String> {
    let (action, reselection, restriction) = match effects {
        [action, reselection, restriction] => (action, reselection, restriction),
        [declaration, action, reselection, restriction] => {
            let declared = declaration.downcast_ref::<crate::effects::TargetOnlyEffect>()?;
            let action_target = structural_unwrap_render_wrappers(action).0.get_target_spec()?;
            if declared.chooser.is_some()
                || declared.explicit_declaration
                || declared.target.unhinted() != action_target.unhinted()
            {
                return None;
            }
            (action, reselection, restriction)
        }
        _ => return None,
    };
    let tagged = action.downcast_ref::<crate::effects::TaggedEffect>()?;
    let reselect = structural_unwrap_render_wrappers(reselection)
        .downcast_ref::<crate::effects::TargetOnlyEffect>()?;
    if !matches!(reselect.target.unhinted(), ChooseSpec::Tagged(tag) if *tag == tagged.tag) {
        return None;
    }
    let cant = structural_unwrap_render_wrappers(restriction)
        .downcast_ref::<crate::effects::CantEffect>()?;
    // "... and can't be blocked this turn" (Break Through the Line), or "...
    // loses all abilities for as long as ... and can't attack or block" when
    // the restriction lasts exactly as long as the instruction's own effect
    // (Immovable Rod).
    let (filter, tail) = match &cant.restriction {
        crate::effect::Restriction::BeBlocked(filter) if cant.duration == Until::EndOfTurn => {
            (filter, "can't be blocked this turn")
        }
        crate::effect::Restriction::AttackOrBlock(filter) => {
            let continuous = structural_unwrap_render_wrappers(&tagged.effect)
                .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
            if continuous.until != cant.duration || cant.duration == Until::Forever {
                return None;
            }
            (filter, "can't attack or block")
        }
        _ => return None,
    };
    let [constraint] = filter.tagged_constraints.as_slice() else {
        return None;
    };
    let mut rest = filter.clone();
    rest.tagged_constraints.clear();
    if constraint.relation != crate::filter::TaggedOpbjectRelation::IsTaggedObject
        || constraint.tag != tagged.tag
        || rest != ObjectFilter::default()
        || cant.start != crate::effect::RestrictionStart::Immediate
    {
        return None;
    }
    let action = describe_effect(action);
    let action = action.trim().trim_end_matches('.');
    if action.is_empty() || action.contains(". ") {
        return None;
    }
    Some(format!("{action} and {tail}"))
}

/// "search your library for five cards, exile them in a face-down pile, and
/// shuffle that pile" (Mangara's Tome, Parallel Thoughts): a multi-card
/// search exiled face down as one shuffled group.
pub(super) fn describe_coordinated_search_exile_face_down_pile_shuffle(
    sequence: &crate::effects::SequenceEffect,
) -> Option<String> {
    if sequence.surface != ironsmith_core::SequenceSurface::Coordinated
        || sequence.result_label.is_some()
    {
        return None;
    }
    // The pile shuffle randomizes the exiled group (CR 701.24a); it has no
    // library-shuffle effect of its own.
    let [choose_effect, exile_effect] = sequence.effects.as_slice() else {
        return None;
    };
    let choose = structural_unwrap_render_wrappers(choose_effect)
        .downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    let exile = structural_unwrap_render_wrappers(exile_effect)
        .downcast_ref::<crate::effects::ExileEffect>()?;
    if !choose.is_search
        || choose.chooser != PlayerFilter::You
        || choose.count.min < 2
        || choose.count.max != Some(choose.count.min)
        || !exile.face_down
        || !matches!(&exile.spec, ChooseSpec::Tagged(tag) if *tag == choose.tag)
        || choose.zone != Some(Zone::Library)
    {
        return None;
    }
    let search = describe_effect(choose_effect);
    let search = normalize_imperative_you_clause(search.trim().trim_end_matches('.'));
    if !search.to_ascii_lowercase().starts_with("search your library for ")
        || search.contains(", ")
        || search.contains(". ")
    {
        return None;
    }
    Some(format!(
        "{}, exile them in a face-down pile, and shuffle that pile",
        capitalize_first(&search)
    ))
}

/// "That spell's controller reveals their hand, then discards each card with
/// the same name as a card spliced onto that spell." (Minamo's Meddling): a
/// hand reveal followed by a discard performed by the player who revealed.
pub(super) fn describe_comma_then_reveal_hand_then_revealer_discards(
    sequence: &crate::effects::SequenceEffect,
) -> Option<String> {
    if sequence.surface != ironsmith_core::SequenceSurface::CommaThen
        || sequence.result_label.is_some()
    {
        return None;
    }
    let [look_effect, discard_effect] = sequence.effects.as_slice() else {
        return None;
    };
    let look = structural_unwrap_render_wrappers(look_effect)
        .downcast_ref::<crate::effects::LookAtHandEffect>()?;
    let discard_effect = match structural_unwrap_render_wrappers(discard_effect)
        .downcast_ref::<crate::effects::SequenceEffect>()
    {
        Some(inner) => match inner.effects.as_slice() {
            [only] if inner.result_label.is_none() => only,
            _ => return None,
        },
        None => discard_effect,
    };
    let discard = structural_unwrap_render_wrappers(discard_effect)
        .downcast_ref::<crate::effects::DiscardEffect>()?;
    let revealer_discards = matches!(
        &discard.player,
        PlayerFilter::ControllerOf(crate::filter::ObjectRef::Tagged(tag))
            if tag.as_str() == "__revealed_this_way__"
    );
    if !look.reveal || !revealer_discards || discard.random {
        return None;
    }
    let countered_controller = matches!(
        look.target.unhinted(),
        ChooseSpec::Player(PlayerFilter::ControllerOf(crate::filter::ObjectRef::Tagged(tag)))
            if tag.as_str().starts_with("countered")
    );
    let reveal = describe_effect(look_effect);
    let reveal = reveal.trim().trim_end_matches('.');
    let subject = reveal.strip_suffix(" reveals their hand")?;
    let rendered_discard = describe_effect(discard_effect);
    let rendered_discard = rendered_discard.trim().trim_end_matches('.');
    let (_, rest) = rendered_discard.split_once(" discards ")?;
    if rest.contains(". ") || subject.contains(". ") {
        return None;
    }
    let subject = if countered_controller && subject.eq_ignore_ascii_case("its controller") {
        "That spell's controller".to_string()
    } else {
        capitalize_first(subject)
    };
    Some(format!("{subject} reveals their hand, then discards {rest}"))
}

/// "Reveal your hand and discard a card of target opponent's choice." /
/// "that player reveals their hand and discards a card of your choice."
/// (Rakdos Augermage): a hand reveal, another player's pick from that hand,
/// and the revealer discarding exactly that pick.
pub(super) fn describe_coordinated_reveal_hand_discard_of_choice(
    sequence: &crate::effects::SequenceEffect,
) -> Option<String> {
    if sequence.surface != ironsmith_core::SequenceSurface::Coordinated
        || sequence.result_label.is_some()
    {
        return None;
    }
    let (look_effect, target_effect, choose_effect, discard_effect) =
        match sequence.effects.as_slice() {
            [look, choose, discard] => (look, None, choose, discard),
            [look, target, choose, discard] => (look, Some(target), choose, discard),
            _ => return None,
        };
    let look = structural_unwrap_render_wrappers(look_effect)
        .downcast_ref::<crate::effects::LookAtHandEffect>()?;
    let choose = structural_unwrap_render_wrappers(choose_effect)
        .downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    let discard = structural_unwrap_render_wrappers(discard_effect)
        .downcast_ref::<crate::effects::DiscardEffect>()?;
    let ChooseSpec::Player(revealer) = look.target.unhinted() else {
        return None;
    };
    if let Some(target_effect) = target_effect {
        let target_only = structural_unwrap_render_wrappers(target_effect)
            .downcast_ref::<crate::effects::TargetOnlyEffect>()?;
        let chooser_is_declared_target = matches!(
            (target_only.target.unhinted(), &choose.chooser),
            (ChooseSpec::Target(inner), PlayerFilter::Target(chooser))
                if **inner == ChooseSpec::Player((**chooser).clone())
        );
        if target_only.explicit_declaration
            || target_only.chooser.is_some()
            || !chooser_is_declared_target
        {
            return None;
        }
    }
    let picks_discard = discard.card_filter.as_ref().is_some_and(|filter| {
        matches!(
            filter.tagged_constraints.as_slice(),
            [constraint] if constraint.tag == choose.tag
                && constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
        )
    });
    if !look.reveal
        || !choose.count.is_single()
        || choose.is_search
        || choose.chooser == *revealer
        || discard.player != *revealer
        || discard.count != Value::Fixed(1)
        || discard.random
        || discard.any_number
        || !picks_discard
    {
        return None;
    }
    let reveal = describe_effect(look_effect);
    let reveal = reveal.trim().trim_end_matches('.');
    if reveal.contains(". ") || reveal.contains(", ") {
        return None;
    }
    let chooser = describe_possessive_player_filter(&choose.chooser);
    let verb = if *revealer == PlayerFilter::You { "discard" } else { "discards" };
    Some(format!("{reveal} and {verb} a card of {chooser} choice"))
}

/// "target player reveals their hand and discards all nonland cards ..."
/// (Void): a coordinated hand reveal and discard by the same player state
/// that player once.
fn describe_coordinated_reveal_hand_then_same_player_discard(
    sequence: &crate::effects::SequenceEffect,
) -> Option<String> {
    if sequence.surface != ironsmith_core::SequenceSurface::Coordinated
        || sequence.result_label.is_some()
    {
        return None;
    }
    let [look_effect, discard_effect] = sequence.effects.as_slice() else {
        return None;
    };
    let look = structural_unwrap_render_wrappers(look_effect)
        .downcast_ref::<crate::effects::LookAtHandEffect>()?;
    structural_unwrap_render_wrappers(discard_effect)
        .downcast_ref::<crate::effects::DiscardEffect>()?;
    if !look.reveal {
        return None;
    }
    let reveal = describe_effect(look_effect);
    let reveal = reveal.trim().trim_end_matches('.');
    let subject = reveal.strip_suffix(" reveals their hand")?;
    if subject.is_empty() || subject.eq_ignore_ascii_case("you") || subject.contains(". ") {
        return None;
    }
    let discard = describe_effect(discard_effect);
    let discard = discard.trim().trim_end_matches('.');
    // The discarding player may read back the revealing target through its
    // anaphoric alias ("that player discards ...").
    let prefix = if subject.to_ascii_lowercase().starts_with("target ")
        && discard.to_ascii_lowercase().starts_with("that player discards ")
    {
        "that player discards ".to_string()
    } else {
        format!("{subject} discards ")
    };
    if discard.len() <= prefix.len()
        || !discard.is_char_boundary(prefix.len())
        || !discard[..prefix.len()].eq_ignore_ascii_case(&prefix)
        || discard.contains(". ")
    {
        return None;
    }
    Some(format!("{reveal} and discards {}", &discard[prefix.len()..]))
}

/// "Untap those creatures and they gain haste until end of turn." (Seize the
/// Spotlight): the untapped set is captured and the keyword grant reads back
/// that whole set with the authored plural "they".
fn describe_coordinated_untap_set_then_they_gain_keyword(
    sequence: &crate::effects::SequenceEffect,
) -> Option<String> {
    if sequence.surface != ironsmith_core::SequenceSurface::Coordinated
        || sequence.result_label.is_some()
    {
        return None;
    }
    let [tag_effect, untap_effect, grant_effect] = sequence.effects.as_slice() else {
        return None;
    };
    let tagged = tag_effect.downcast_ref::<crate::effects::TagMatchingObjectsEffect>()?;
    let untap = untap_effect.downcast_ref::<crate::effects::UntapEffect>()?;
    let ChooseSpec::All(untapped) = untap.target.base() else {
        return None;
    };
    if *untapped != tagged.filter || untap.actor.is_some() {
        return None;
    }
    let grant = unwrap_basic_tag_wrappers(grant_effect)
        .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    if grant.condition.is_some()
        || !grant.runtime_modifications.is_empty()
        || !grant.additional_modifications.is_empty()
        || grant.set_quantifier_surface != Some(ironsmith_core::SetQuantifierSurface::Those)
        || !matches!(
            grant.target_spec.as_ref().map(|spec| spec.base()),
            Some(ChooseSpec::Tagged(tag)) if *tag == tagged.tag
        )
    {
        return None;
    }
    let Some(crate::continuous::Modification::AddAbility(ability)) = &grant.modification else {
        return None;
    };
    let ability_text = keyword_label_from_static_ability_id(ability.id())?;
    let until = describe_until(&grant.until);
    let duration = if until.is_empty() {
        String::new()
    } else {
        format!(" {until}")
    };
    let untap_text = describe_effect(untap_effect);
    let untap_text = untap_text.trim().trim_end_matches('.');
    if untap_text.is_empty() || untap_text.contains(". ") {
        return None;
    }
    Some(format!("{untap_text} and they gain {ability_text}{duration}"))
}

/// "Target player loses X life and mills X cards" (Lich Lord of Unx): the
/// coordinated clauses already name the announced player, so restated
/// player declarations of that same target read as nothing at all.
fn describe_coordinated_without_restated_player_declarations(
    sequence: &crate::effects::SequenceEffect,
) -> Option<String> {
    describe_coordinated_without_player_declarations(sequence, None)
}

/// `restated`: the declaration an enclosing coordinated sequence already
/// restated, so a single nested copy of it is redundant too. Without it, only
/// a declaration restated within this sequence is dropped; a lone
/// declaration keeps the ordinary coordinated rendering path.
fn describe_coordinated_without_player_declarations(
    sequence: &crate::effects::SequenceEffect,
    restated: Option<&ChooseSpec>,
) -> Option<String> {
    let declared = |effect: &Effect| {
        structural_unwrap_render_wrappers(effect)
            .downcast_ref::<crate::effects::TargetOnlyEffect>()
            .filter(|target| {
                target.chooser.is_none()
                    && target.target.is_target()
                    && matches!(target.target.base(), ChooseSpec::Player(_))
            })
            .map(|target| target.target.clone())
    };
    let declarations = sequence.effects.iter().filter_map(declared).collect::<Vec<_>>();
    let first = declarations.first()?;
    if declarations.iter().any(|spec| spec != first)
        || restated.is_some_and(|restated| restated != first)
        || (restated.is_none() && declarations.len() < 2)
    {
        return None;
    }
    let rest = sequence
        .effects
        .iter()
        .filter(|effect| declared(effect).is_none())
        .cloned()
        .collect::<Vec<_>>();
    if rest.is_empty() || rest.len() == sequence.effects.len() {
        return None;
    }
    let rendered = if let [only] = rest.as_slice() {
        structural_unwrap_render_wrappers(only)
            .downcast_ref::<crate::effects::SequenceEffect>()
            .filter(|nested| {
                nested.surface == ironsmith_core::SequenceSurface::Coordinated
                    && nested.result_label.is_none()
            })
            .and_then(|nested| describe_coordinated_without_player_declarations(nested, Some(first)))
            .unwrap_or_else(|| describe_effect(only))
    } else {
        let mut stripped = sequence.clone();
        stripped.effects = rest;
        describe_effect(&Effect::new(stripped))
    };
    let target_text = describe_choose_spec(first).to_ascii_lowercase();
    rendered
        .to_ascii_lowercase()
        .contains(&target_text)
        .then_some(rendered)
}

pub(super) fn describe_coordinated_sequence(
    sequence: &crate::effects::SequenceEffect,
) -> Option<String> {
    if sequence.result_label.is_none()
        && let Some(rendered) =
            super::effect_lists::describe_source_and_declared_companion_cant_be_blocked(
                &sequence.effects,
            )
    {
        return Some(rendered);
    }
    if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
        && sequence.result_label.is_none()
        && let Some(rendered) = describe_coordinated_without_restated_player_declarations(sequence)
    {
        return Some(rendered);
    }
    if sequence.result_label.is_none()
        && let Some(rendered) = describe_exile_source_then_return_under_chosen_opponent(sequence)
    {
        return Some(rendered);
    }
    if let Some(rendered) = describe_coordinated_untap_set_then_they_gain_keyword(sequence) {
        return Some(rendered);
    }
    if let Some(rendered) = describe_coordinated_reveal_hand_then_same_player_discard(sequence) {
        return Some(rendered);
    }
    if let Some(rendered) = describe_coordinated_reveal_hand_discard_of_choice(sequence) {
        return Some(rendered);
    }
    if let Some(rendered) = describe_coordinated_search_exile_face_down_pile_shuffle(sequence) {
        return Some(rendered);
    }
    if let Some(text) = describe_reciprocal_group_power_damage(sequence) {
        return Some(text);
    }
    // "search ... for any number of cards with the same name as that card
    // and exile them" (Deicide): the exiled set is the plural search result.
    if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
        && sequence.result_label.is_none()
        && let [choose_effect, exile_effect] = sequence.effects.as_slice()
        && let Some(choose) = choose_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()
        && choose.is_search
        && choose.count.max.is_none()
        && let Some(exile) = structural_unwrap_render_wrappers(exile_effect)
            .downcast_ref::<crate::effects::ExileEffect>()
        && matches!(exile.spec.base(), ChooseSpec::Tagged(tag) if tag == &choose.tag)
    {
        let search = describe_effect(choose_effect);
        let search = search.trim().trim_end_matches('.');
        if !search.is_empty() && !search.contains(". ") {
            return Some(format!("{search} and exile them"));
        }
    }
    if let Some(text) = describe_coordinated_shared_where_x_list(sequence) {
        return Some(text);
    }
    if let Some(text) = describe_coordinated_halves_rounded_down(&sequence.effects) {
        return Some(text);
    }
    if let Some(text) = describe_size_free_animation(sequence) {
        return Some(text);
    }
    if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
        && sequence.result_label.is_none()
        && let Some(text) = describe_referenced_unblockable_then_characteristics(&sequence.effects)
    {
        return Some(text);
    }
    if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
        && sequence.result_label.is_none()
        && let Some(text) = describe_action_then_same_objects_unblockable(&sequence.effects)
    {
        return Some(text);
    }
    if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
        && sequence.result_label.is_none()
        && let Some(text) = describe_target_player_controlled_set_modifiers(&sequence.effects)
    {
        return Some(text);
    }
    if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
        && sequence.result_label.is_none()
        && let Some(text) = describe_source_continuous_unblockable_bundle(
            &sequence.effects.iter().collect::<Vec<_>>(),
        )
    {
        return Some(text);
    }

    // A leading-duration group can be followed by another coordinated grant.
    // Flatten only when the existing matcher proves every modification acts on
    // the same captured target and expires at the same end of turn.
    if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
        && sequence.result_label.is_none()
        && let Some(first) = sequence.effects.first()
        && let Some(inner) = first.downcast_ref::<crate::effects::SequenceEffect>()
        && inner.surface == ironsmith_core::SequenceSurface::CoordinatedLeadingDuration
        && inner.result_label.is_none()
    {
        let mut flattened = inner.clone();
        if let [only] = inner.effects.as_slice()
            && let Some(nested) = only.downcast_ref::<crate::effects::SequenceEffect>()
            && nested.surface == ironsmith_core::SequenceSurface::Coordinated
            && nested.result_label.is_none()
        {
            flattened.effects = nested.effects.clone();
        }
        flattened.effects.extend_from_slice(&sequence.effects[1..]);
        if let Some(rendered) = describe_shared_target_end_of_turn_modifications(&flattened) {
            return Some(rendered);
        }
    }
    if sequence.result_label.is_none()
        && let Some(rendered) = describe_target_base_stat_choice_inline(&sequence.effects)
    {
        return Some(rendered);
    }
    if sequence.result_label.is_none()
        && let Some(rendered) = describe_exile_any_number_looked_then_reorder_rest(sequence)
    {
        return Some(rendered);
    }
    if sequence.result_label.is_none()
        && let Some(rendered) = describe_plural_search_then_reveal(sequence)
    {
        return Some(rendered);
    }
    if sequence.result_label.is_none()
        && let Some(rendered) = describe_consult_battlefield_then_bottom_rest(sequence)
    {
        return Some(rendered);
    }
    // "its controller reveals cards ... until they reveal a creature card,
    // puts that card onto the battlefield, then shuffles" as one comma-then
    // program inside a per-object iteration (Divergent Transformations).
    if sequence.result_label.is_none()
        && sequence.surface == ironsmith_core::SequenceSurface::CommaThen
        && let Some(rendered) =
            super::effect_lists::helpers_02::describe_consult_reveal_put_battlefield_then_shuffle_effects(
                &sequence.effects,
            )
    {
        return Some(rendered);
    }
    if sequence.result_label.is_none()
        && let Some(rendered) = describe_searched_partition_battlefield_and_hand(sequence)
    {
        return Some(rendered);
    }
    if matches!(
        sequence.surface,
        ironsmith_core::SequenceSurface::CommaThen
            | ironsmith_core::SequenceSurface::RepeatedCommaThen
    ) {
        return describe_comma_then_sequence(sequence);
    }
    if matches!(
        sequence.surface,
        ironsmith_core::SequenceSurface::ResultConjunction {
            leading_duration: false
        }
    ) && describe_untap_attacking_then_additional_combat(&sequence.effects).is_some()
    {
        return Some(
            "Untap all attacking creatures and after this phase, there is an additional combat phase"
                .to_string(),
        );
    }
    let leading_duration = matches!(
        sequence.surface,
        ironsmith_core::SequenceSurface::CoordinatedLeadingDuration
            | ironsmith_core::SequenceSurface::ResultConjunction {
                leading_duration: true
            }
    );
    // Lowering can keep the leading duration outside one coordinated group.
    // Only factor it through modifiers with proven shared target and duration;
    // the matcher rejects independent targets and mismatched lifetimes.
    if leading_duration
        && sequence.result_label.is_none()
        && let [inner_effect] = sequence.effects.as_slice()
        && let Some(inner) = inner_effect.downcast_ref::<crate::effects::SequenceEffect>()
        && inner.surface == ironsmith_core::SequenceSurface::Coordinated
        && inner.result_label.is_none()
        && let Some(rendered) = describe_coordinated_same_object_modifiers(&inner.effects, true)
    {
        return Some(rendered);
    }
    if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
        && sequence.result_label.is_none()
        && let Some(rendered) = describe_targeted_pump_then_grant_same_objects(&sequence.effects)
    {
        return Some(rendered);
    }
    if let Some(rendered) = describe_next_turn_pt_modifier_and_activation_lock(sequence) {
        return Some(rendered);
    }
    if let Some(rendered) = describe_leading_duration_declared_target_modifiers(sequence) {
        return Some(rendered);
    }
    if let Some(rendered) = describe_leading_duration_declared_target_for_each_pump(sequence) {
        return Some(rendered);
    }
    if let Some(rendered) = describe_target_players_base_pt_leading_duration(sequence) {
        return Some(rendered);
    }
    if let Some(rendered) = describe_single_dynamic_base_pt_leading_duration(sequence) {
        return Some(rendered);
    }
    if let Some(rendered) = describe_shared_target_end_of_turn_modifications(sequence) {
        return Some(rendered);
    }
    if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
        && let Some(rendered) = describe_explicit_you_action_sequence(&sequence.effects)
    {
        return Some(rendered);
    }
    if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
        && let Some(rendered) = describe_coordinated_action_then_you_gain_life(&sequence.effects)
    {
        return Some(rendered);
    }
    if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
        && let Some(rendered) = describe_you_life_change_and_exile_top(&sequence.effects)
    {
        return Some(rendered);
    }
    if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
        && sequence.result_label.is_none()
        && let Some(rendered) = describe_shared_dynamic_token_pair(&sequence.effects)
    {
        return Some(rendered);
    }
    if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
        && let Some(rendered) = describe_shared_actor_token_creation_list(&sequence.effects)
    {
        return Some(rendered);
    }
    // A target-damage + correlated fanout pair is more specific than the
    // broad action-fanout and coordinated-damage renderers below. Prove the
    // shared target tag and amount before either child is rendered alone,
    // because doing so repeats the damage count on the second recipient set.
    if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
        && let [first, second] = sequence.effects.as_slice()
        && let Some(compact) = describe_target_creature_damage_fanout_pair(first, second)
    {
        return Some(compact);
    }
    if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
        && let [return_root, venture_root] = sequence.effects.as_slice()
        && let Some(return_to_hand) =
            return_root.downcast_ref::<crate::effects::ReturnToHandEffect>()
        && let Some(venture) =
            venture_root.downcast_ref::<crate::effects::VentureIntoDungeonEffect>()
        && matches!(return_to_hand.spec.unhinted(), ChooseSpec::Source)
        && return_to_hand.actor_surface.is_none()
        && return_to_hand.destination_player_surface.is_none()
        && return_to_hand.exiled_with_source_surface.is_none()
        && return_to_hand.set_quantifier_surface.is_none()
        && return_to_hand.set_reference_surface.is_none()
        && venture.player == PlayerFilter::You
    {
        let returned = describe_effect(return_root);
        let returned = returned.trim().trim_end_matches('.');
        if !returned.is_empty() && !returned.contains(". ") {
            return Some(format!("{returned} and venture into the dungeon"));
        }
    }
    if let Some((compact, consumed)) = describe_linked_target_set_followup_prefix(&sequence.effects)
        .or_else(|| describe_same_name_exile_then_investigate_prefix(&sequence.effects))
        .or_else(|| describe_target_same_name_action_fanout_prefix(&sequence.effects))
    {
        if consumed == sequence.effects.len() {
            return Some(compact);
        }
        let suffix = describe_effect_list(&sequence.effects[consumed..]);
        return Some(format!(
            "{}. {}",
            compact.trim_end_matches('.'),
            capitalize_first(suffix.trim_end_matches('.'))
        ));
    }
    if let [first, second] = sequence.effects.as_slice()
        && let Some(compact) = describe_action_and_get_energy_pair(first, second)
    {
        return Some(compact);
    }
    // Target declarations coordinated with multiple actions are retained as
    // a singleton `SequenceEffect`, so the ordinary effect-list compactor
    // never sees this exact target/loss/gain triple. Reuse its fully typed
    // matcher here: it proves one target-player declaration, the same target
    // consumer, and one shared life amount before folding the authored X
    // basis to the end of the clause.
    if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
        && let [target_effect, lose_effect, gain_effect] = sequence.effects.as_slice()
        && let Some(target_only) = target_effect.downcast_ref::<crate::effects::TargetOnlyEffect>()
        && let Some(lose) = lose_effect.downcast_ref::<crate::effects::LoseLifeEffect>()
        && let Some(gain) = gain_effect.downcast_ref::<crate::effects::GainLifeEffect>()
        && let Some(compact) =
            describe_target_player_lose_then_you_gain_life(target_only, lose, gain)
    {
        return Some(compact);
    }
    if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
        && let [target_effect, draw_effect, lose_effect] = sequence.effects.as_slice()
        && let Some(target_only) = target_effect.downcast_ref::<crate::effects::TargetOnlyEffect>()
        && target_only.chooser.is_none()
        && !target_only.explicit_declaration
        && let Some(draw) = draw_effect.downcast_ref::<crate::effects::DrawCardsEffect>()
        && let Some(lose) = lose_effect.downcast_ref::<crate::effects::LoseLifeEffect>()
        && let Some(compact) = describe_target_player_draw_then_lose_life(draw, target_only, lose)
    {
        return Some(compact);
    }
    // A target announced solely inside a shared dynamic value remains an
    // executable TargetOnly sibling of the coordinated actions. Keep that
    // declaration silent after proving both actions use the same count and
    // that the count is scoped to the announced player's objects.
    if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
        && let [target_effect, draw_effect, lose_effect] = sequence.effects.as_slice()
        && let Some(target_only) = target_effect.downcast_ref::<crate::effects::TargetOnlyEffect>()
        && target_only.target == ChooseSpec::target_player()
        && target_only.chooser.is_none()
        && !target_only.explicit_declaration
        && let Some(draw) = draw_effect.downcast_ref::<crate::effects::DrawCardsEffect>()
        && let Some(lose) = lose_effect.downcast_ref::<crate::effects::LoseLifeEffect>()
        && let Value::Count(counted) = draw.count.unhinted()
        && counted.owner.as_ref() == Some(&PlayerFilter::target_player())
        && let Some(compact) = describe_draw_then_lose_life(draw, lose)
    {
        return Some(compact);
    }
    if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
        && let [first, second] = sequence.effects.as_slice()
        && let Some(compact) =
            describe_each_opponent_damage_then_controller_gain_shared_x(first, second)
    {
        return Some(compact);
    }
    if matches!(
        sequence.surface,
        ironsmith_core::SequenceSurface::Coordinated
            | ironsmith_core::SequenceSurface::ResultConjunction {
                leading_duration: false
            }
    ) && let Some(compact) = describe_source_sacrifice_then_coordinated_suffix(&sequence.effects)
    {
        return Some(compact);
    }
    if matches!(
        sequence.surface,
        ironsmith_core::SequenceSurface::Sequential
    ) {
        return None;
    }
    if let Some(compact) = describe_return_target_and_attached_objects_to_owners(&sequence.effects)
    {
        return Some(compact);
    }
    if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
        && let Some(compact) =
            describe_coordinated_mill_then_collection_selection(&sequence.effects)
    {
        return Some(compact);
    }
    if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
        && let [look_effect, exile_effect, grant_effect] = sequence.effects.as_slice()
        && let Some(look) = look_effect.downcast_ref::<crate::effects::LookAtTopCardsEffect>()
        && let Some(exile) = exile_effect.downcast_ref::<crate::effects::ExileEffect>()
        && let Some(grant) = grant_effect
            .downcast_ref::<crate::effects::GrantPlayTaggedEffect>()
            .filter(|permission| permission.alternative_cost.is_none())
        && let Some(compact) =
            describe_look_at_top_exile_face_down_then_play_while_exiled(look, exile, grant)
    {
        return Some(compact);
    }
    if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
        && let Some(compact) = describe_independent_explicit_may_coordination(&sequence.effects)
    {
        return Some(compact);
    }
    if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
        && let Some(compact) = describe_each_opponent_then_you_draw_and_gain(&sequence.effects)
    {
        return Some(compact);
    }
    if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
        && let Some(compact) =
            describe_coordinated_draw_then_pump_and_grant_same_filter(&sequence.effects)
    {
        return Some(compact);
    }
    if let Some(compact) = describe_gain_life_then_put_same_x_counters(&sequence.effects) {
        return Some(compact);
    }
    if let Some(compact) =
        describe_gain_life_then_distribute_creatures_died_counters(&sequence.effects)
    {
        return Some(compact);
    }
    if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
        && let Some(compact) =
            describe_sacrifice_then_controller_chosen_attachment(&sequence.effects)
    {
        return Some(compact);
    }
    if let Some(compact) = describe_target_and_shared_color_inline_ability_grant(&sequence.effects)
    {
        return Some(compact);
    }
    // This pair is a shared source subject, not a generic target/action
    // fanout. Select it before the broad continuous-effect coordinator so
    // the following damage verb stays conjugated ("deals", not "deal").
    if let Some(compact) =
        describe_coordinated_source_continuous_then_damage_controller(&sequence.effects)
    {
        return Some(compact);
    }
    if let Some(compact) = describe_target_cant_block_then_add_subtypes(&sequence.effects) {
        return Some(compact);
    }
    if let Some(compact) = describe_source_animation_then_unblockable(&sequence.effects) {
        return Some(compact);
    }
    if matches!(
        sequence.surface,
        ironsmith_core::SequenceSurface::ResultConjunction {
            leading_duration: false
        }
    ) && let Some(compact) = describe_tagged_untap_all_then_additional_combat(&sequence.effects)
    {
        return Some(compact);
    }
    if let Some(compact) =
        describe_source_animation_with_triggering_spell_color_protection(&sequence.effects)
    {
        return Some(compact);
    }
    let visible_effects = sequence
        .effects
        .iter()
        .filter(|effect| {
            structural_unwrap_render_wrappers(effect)
                .downcast_ref::<crate::effects::TagMatchingObjectsEffect>()
                .is_none()
        })
        .collect::<Vec<_>>();
    if let Some(compact) =
        describe_declared_target_for_each_pump_unblockable_bundle(&visible_effects)
    {
        return Some(compact);
    }
    if let [target, first, second] = visible_effects.as_slice()
        && let Some(compact) = describe_shared_target_trample_mana_value_pump(target, first, second)
    {
        return Some(compact);
    }
    if let [target, grant, pump] = visible_effects.as_slice()
        && let Some(compact) =
            describe_shared_declared_target_grant_then_pt_pump(target, grant, pump)
    {
        return Some(compact);
    }
    if let [first, second] = visible_effects.as_slice()
        && let Some(compact) = describe_target_continuous_fanout_pair(first, second)
    {
        return Some(compact);
    }
    if let Some(compact) = describe_target_player_source_control_transfer(&sequence.effects) {
        return Some(compact);
    }
    if let Some(compact) = describe_declared_target_player_draw_fanout(&sequence.effects) {
        return Some(compact);
    }
    if let Some(compact) = describe_declared_target_joint_draw(&sequence.effects) {
        return Some(compact);
    }
    if let Some(compact) =
        describe_target_player_cast_and_creatures_attack_restrictions(&sequence.effects)
    {
        return Some(compact);
    }
    if let Some(compact) = describe_coordinated_target_player_cast_and_activation_restrictions(
        &sequence.effects,
        leading_duration,
    ) {
        return Some(compact);
    }
    if let Some(compact) =
        describe_coordinated_control_and_lock(&sequence.effects, leading_duration)
    {
        return Some(compact);
    }
    if let Some(compact) = describe_you_lose_life_and_draw_additional(&sequence.effects) {
        return Some(capitalize_first(&compact));
    }
    if let [first, second] = sequence.effects.as_slice() {
        let pair = [first, second];
        if let Some(compact) = describe_target_pump_unblockable_bundle(&pair) {
            return Some(compact);
        }
    }
    if let Some(compact) = describe_coordinated_draw_followup(&sequence.effects) {
        return Some(compact);
    }
    if let Some(compact) = describe_source_control_transfer_then_untap(&sequence.effects) {
        return Some(compact);
    }
    if let Some(compact) = describe_damage_and_you_scry(&sequence.effects) {
        return Some(compact);
    }
    if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
        && let Some(compact) = describe_you_action_and_create_token(&sequence.effects)
    {
        return Some(compact);
    }
    if let [first, second] = sequence.effects.as_slice()
        && let Some(draw) = first.downcast_ref::<crate::effects::DrawCardsEffect>()
        && let Some(lose) = second.downcast_ref::<crate::effects::LoseLifeEffect>()
        && let Some(compact) = describe_draw_then_lose_life(draw, lose)
    {
        return Some(compact);
    }
    if let Some(compact) =
        describe_coordinated_put_counters_then_grant_same_filter(&sequence.effects)
    {
        return Some(compact);
    }
    let effect_refs = sequence.effects.iter().collect::<Vec<_>>();
    // "that player loses 1 life and discards a card" (Gibbering Descent):
    // one player performs both actions, so the subject is stated once.
    if let Some(compact) = describe_player_loses_life_and_discards_pair(&effect_refs) {
        return Some(compact);
    }
    if let Some(compact) = describe_tagged_pump_then_conditional_keyword(&effect_refs) {
        return Some(compact);
    }
    if let Some(compact) = describe_coordinated_create_token_then_grant_same_tag(&sequence.effects)
    {
        return Some(compact);
    }
    if let [first, second] = sequence.effects.as_slice()
        && let Some(compact) = describe_joint_subject_pair(first, second)
    {
        return Some(compact);
    }
    if let Some(compact) = describe_coordinated_copy_all_stack_sets(&sequence.effects) {
        return Some(compact);
    }
    if let [first, second] = sequence.effects.as_slice()
        && let Some(compact) = describe_target_continuous_fanout_pair(first, second)
            .or_else(|| describe_target_prevention_fanout_pair(first, second))
    {
        return Some(compact);
    }
    if let [first, second] = sequence.effects.as_slice()
        && let Some(compact) =
            describe_player_or_planeswalker_damage_then_controlled_creature_damage(first, second)
    {
        return Some(compact);
    }
    describe_leading_then_coordinated_same_object_modifiers(&sequence.effects)
        .or_else(|| describe_coordinated_create_token_then_grant_same_tag(&sequence.effects))
        .or_else(|| describe_coordinated_source_damage_then_grant(&sequence.effects))
        .or_else(|| describe_coordinated_tap_then_next_untap(&sequence.effects))
        .or_else(|| describe_coordinated_shared_continuous_action(&sequence.effects))
        .or_else(|| describe_coordinated_shared_cant_be_blocked(&sequence.effects))
        .or_else(|| describe_coordinated_continuous_then_must_be_blocked(&sequence.effects))
        .or_else(|| {
            describe_coordinated_named_possessive_base_pt_and_grant(
                &sequence.effects,
                leading_duration,
            )
        })
        .or_else(|| {
            describe_coordinated_independent_apply_pt_modifiers(&sequence.effects, leading_duration)
        })
        .or_else(|| describe_coordinated_permanent_same_object_modifiers(&sequence.effects))
        .or_else(|| describe_coordinated_same_object_modifiers(&sequence.effects, leading_duration))
        .or_else(|| describe_coordinated_damage(&sequence.effects))
        .or_else(|| describe_target_damage_and_each_other_same_controller(&sequence.effects))
        .or_else(|| describe_coordinated_damage_fanouts(&sequence.effects))
        .or_else(|| describe_coordinated_each_object_and_each_player_damage(&sequence.effects))
        .or_else(|| describe_coordinated_graveyard_to_hand(&sequence.effects))
        .or_else(|| describe_coordinated_same_action(&sequence.effects, "Destroy", "Destroy"))
        .or_else(|| describe_coordinated_same_action(&sequence.effects, "Exile", "Exile"))
        .or_else(|| {
            describe_coordinated_same_action(
                &sequence.effects,
                "ReturnFromGraveyardToHand",
                "Return",
            )
        })
        .or_else(|| {
            describe_coordinated_same_action(
                &sequence.effects,
                "ReturnFromGraveyardToBattlefield",
                "Return",
            )
        })
        .or_else(|| describe_coordinated_owned_commanders_to_hand(&sequence.effects))
        .or_else(|| describe_coordinated_return_to_hand_shared_destination(&sequence.effects))
        .or_else(|| describe_coordinated_same_action(&sequence.effects, "ReturnToHand", "Return"))
        .or_else(|| describe_coordinated_joint_player_sacrifices(&sequence.effects))
        .or_else(|| describe_coordinated_same_action(&sequence.effects, "Tap", "Tap"))
        .or_else(|| describe_coordinated_same_action(&sequence.effects, "Untap", "Untap"))
        .or_else(|| describe_coordinated_pt_modifiers(&sequence.effects, leading_duration))
        .or_else(|| {
            matches!(
                sequence.surface,
                ironsmith_core::SequenceSurface::Coordinated
            )
            .then(|| describe_coordinated_gain_life_and_suspect(&sequence.effects))
            .flatten()
        })
        .or_else(|| describe_leading_duration_typed_fallback(sequence))
        .or_else(|| describe_typed_coordinated_clause_fallback(&sequence.effects))
}

/// "Target player draws X cards, ~ deals X damage to any target, and you
/// gain X life, where X is ..." (Together as One): three or more coordinated
/// actions sharing one authored `where X` definition state it once.
fn describe_coordinated_shared_where_x_list(
    sequence: &crate::effects::SequenceEffect,
) -> Option<String> {
    if sequence.surface != ironsmith_core::SequenceSurface::Coordinated {
        return None;
    }
    let visible = sequence
        .effects
        .iter()
        .filter(|effect| {
            structural_unwrap_render_wrappers(effect)
                .downcast_ref::<crate::effects::TargetOnlyEffect>()
                .is_none_or(|target| target.explicit_declaration)
        })
        .collect::<Vec<_>>();
    if visible.len() < 3 {
        return None;
    }
    let mut shared_basis: Option<String> = None;
    let mut heads = Vec::with_capacity(visible.len());
    for effect in visible {
        let rendered = describe_effect(effect);
        let rendered = rendered.trim().trim_end_matches('.');
        let (head, basis) = rendered.rsplit_once(", where X is ")?;
        if head.contains(". ") || head.contains(", where X is ") {
            return None;
        }
        match &shared_basis {
            Some(known) if known != basis => return None,
            Some(_) => {}
            None => shared_basis = Some(basis.to_string()),
        }
        let head = match head.strip_prefix("Deal ") {
            Some(rest) => format!(
                "{} deals {rest}",
                crate::compiled_text::render_effects::self_deals_subject("this")
            ),
            None => lowercase_first(head),
        };
        heads.push(head);
    }
    let basis = shared_basis?;
    let last = heads.pop()?;
    Some(capitalize_first(&format!(
        "{}, and {last}, where X is {basis}",
        heads.join(", ")
    )))
}

/// Preserve the authored leading duration for one global dynamic base-P/T
/// modifier. The continuous-effect renderer deliberately describes a global
/// filter as an `Each ... has` sentence; the sequence surface proves that the
/// source instead authored a leading duration over the plural set.
fn describe_target_players_base_pt_leading_duration(
    sequence: &crate::effects::SequenceEffect,
) -> Option<String> {
    if sequence.surface != ironsmith_core::SequenceSurface::CoordinatedLeadingDuration
        || sequence.result_label.is_some()
    {
        return None;
    }
    let [declaration, modification] = sequence.effects.as_slice() else {
        return None;
    };
    let target = structural_unwrap_render_wrappers(declaration)
        .downcast_ref::<crate::effects::TargetOnlyEffect>()?;
    if target.explicit_declaration {
        return None;
    }
    let player = choose_spec_player_filter(&target.target)?;
    if !matches!(player, PlayerFilter::Target(_)) {
        return None;
    }
    let apply = structural_unwrap_render_wrappers(modification)
        .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    let crate::continuous::EffectTarget::Filter(filter) = &apply.target else {
        return None;
    };
    if filter.controller.as_ref() != Some(&player)
        || !matches!(apply.target_spec.as_ref()?.base(), ChooseSpec::All(selected) | ChooseSpec::Object(selected) if selected == filter)
        || apply.target_spec.as_ref()?.is_target()
        || !apply.additional_modifications.is_empty()
        || !apply.runtime_modifications.is_empty()
        || apply.condition.is_some()
        || apply.source_type.is_some()
        || apply.source_reference_surface.is_some()
        || apply.set_quantifier_surface.is_some()
        || apply.type_retention_surface.is_some()
        || apply.animation_pt_surface.is_some()
        || apply.animation_duration_surface.is_some()
    {
        return None;
    }
    let Some(crate::continuous::Modification::SetPowerToughness {
        power,
        toughness,
        sublayer: crate::continuous::PtSublayer::Setting,
    }) = &apply.modification
    else {
        return None;
    };
    let (Value::Fixed(power), Value::Fixed(toughness)) = (power.unhinted(), toughness.unhinted())
    else {
        return None;
    };
    let subject = pluralize_noun_phrase(strip_leading_article(
        &describe_object_filter_with_fixed_pt_shorthand(filter),
    ));
    Some(format!(
        "{}, {subject} have base power and toughness {power}/{toughness}",
        capitalize_first(&describe_until(&apply.until))
    ))
}

fn describe_single_dynamic_base_pt_leading_duration(
    sequence: &crate::effects::SequenceEffect,
) -> Option<String> {
    if sequence.surface != ironsmith_core::SequenceSurface::CoordinatedLeadingDuration
        || sequence.result_label.is_some()
    {
        return None;
    }
    let [effect] = sequence.effects.as_slice() else {
        return None;
    };
    let apply = structural_unwrap_render_wrappers(effect)
        .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    if !apply.additional_modifications.is_empty()
        || !apply.runtime_modifications.is_empty()
        || apply.until != Until::EndOfTurn
        || apply.condition.is_some()
        || apply.source_type.is_some()
        || apply.source_reference_surface.is_some()
        || apply.set_quantifier_surface.is_some()
        || apply.type_retention_surface.is_some()
        || apply.animation_pt_surface.is_some()
        || apply.animation_duration_surface.is_some()
        || apply.lock_filter_at_resolution
    {
        return None;
    }
    let crate::continuous::EffectTarget::Filter(filter) = &apply.target else {
        return None;
    };
    if apply.target_spec.as_ref().is_some_and(
        |spec| !matches!(spec.unhinted(), ChooseSpec::Object(spec_filter) if spec_filter == filter),
    ) {
        return None;
    }
    let Some(crate::continuous::Modification::SetPowerToughness {
        power,
        toughness,
        sublayer: crate::continuous::PtSublayer::Setting,
    }) = apply.modification.as_ref()
    else {
        return None;
    };
    if power.unhinted() != toughness.unhinted()
        || !power.has_surface_hint(ValueSurfaceHint::WhereXIs)
    {
        return None;
    }
    let where_x = describe_where_x_basis(power)?;
    let subject = pluralize_noun_phrase(strip_leading_article(
        &describe_object_filter_with_fixed_pt_shorthand(filter),
    ));
    Some(format!(
        "Until end of turn, {subject} have base power and toughness X/X, where X is {where_x}"
    ))
}

fn describe_leading_duration_typed_fallback(
    sequence: &crate::effects::SequenceEffect,
) -> Option<String> {
    if sequence.surface != ironsmith_core::SequenceSurface::CoordinatedLeadingDuration {
        return None;
    }
    // A leading restriction can carry its own duration surface as well as
    // the sequence's shared duration. Factor it with an adjacent continuous
    // effect only after proving both runtime effects end together.
    if let [restriction, continuous] = sequence.effects.as_slice()
        && let Some(cant) = restriction.downcast_ref::<crate::effects::CantEffect>()
        && cant.duration == Until::EndOfTurn
        && cant.start == crate::effect::RestrictionStart::Immediate
    {
        let inner = continuous
            .downcast_ref::<crate::effects::TaggedEffect>()
            .map_or(continuous, |tagged| &tagged.effect);
        if let Some(apply) = inner.downcast_ref::<crate::effects::ApplyContinuousEffect>()
            && apply.until == Until::EndOfTurn
        {
            let rendered = describe_effect(continuous);
            if let Some(body) = rendered
                .trim()
                .trim_end_matches('.')
                .strip_suffix(" until end of turn")
            {
                return Some(format!(
                    "Until end of turn, {}, and {}",
                    lowercase_first(&describe_restriction(&cant.restriction)),
                    lowercase_first(body)
                ));
            }
        }
    }
    let rendered = describe_typed_coordinated_clause_fallback(&sequence.effects)?;
    let rendered = rendered.trim().trim_end_matches('.');
    let body = rendered.strip_suffix(" until end of turn")?;
    Some(format!("Until end of turn, {}", lowercase_first(body)))
}

fn describe_next_turn_pt_modifier_and_activation_lock(
    sequence: &crate::effects::SequenceEffect,
) -> Option<String> {
    if sequence.surface != ironsmith_core::SequenceSurface::CoordinatedLeadingDuration {
        return None;
    }
    let [modifier_effect, target_effect, restriction_effect] = sequence.effects.as_slice() else {
        return None;
    };
    let modifier_tagged = modifier_effect.downcast_ref::<crate::effects::TaggedEffect>()?;
    let modifier = modifier_tagged
        .effect
        .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    let target = modifier.target_spec.as_ref()?;
    let ChooseSpec::Object(target_filter) = target.base() else {
        return None;
    };
    let mut semantic_target_filter = target_filter.clone();
    semantic_target_filter.set_explicit_card_type_noun(None);
    if semantic_target_filter != ObjectFilter::creature()
        || !target.is_target()
        || target.count() != crate::effect::ChoiceCount::up_to(1)
        || modifier.until != Until::YourNextTurn
        || modifier.condition.is_some()
        || modifier.modification.is_some()
        || !modifier.additional_modifications.is_empty()
        || !matches!(
            modifier.runtime_modifications.as_slice(),
            [crate::effects::continuous::RuntimeModification::ModifyPowerToughness { .. }]
        )
        || modifier.source_type.is_some()
        || modifier.source_reference_surface.is_some()
        || modifier.set_quantifier_surface.is_some()
        || modifier.type_retention_surface.is_some()
        || modifier.animation_pt_surface.is_some()
        || modifier.animation_duration_surface.is_some()
        || modifier.lock_filter_at_resolution
        || modifier.resolve_set_pt_values_at_resolution
        || !modifier.require_creature_target
    {
        return None;
    }

    let target_tagged = target_effect.downcast_ref::<crate::effects::TaggedEffect>()?;
    let target_only = target_tagged
        .effect
        .downcast_ref::<crate::effects::TargetOnlyEffect>()?;
    if target_only.chooser.is_some()
        || target_only.explicit_declaration
        || !matches!(
            target_only.target.unhinted(),
            ChooseSpec::Tagged(tag) if tag == &modifier_tagged.tag
        )
    {
        return None;
    }

    let restriction = restriction_effect.downcast_ref::<crate::effects::CantEffect>()?;
    let crate::effect::Restriction::ActivateAbilitiesOf(restricted_filter) =
        &restriction.restriction
    else {
        return None;
    };
    if !filter_is_exactly_tagged(restricted_filter, &modifier_tagged.tag)
        || restriction.duration != Until::YourNextTurn
        || restriction.start != crate::effect::RestrictionStart::Immediate
        || restriction.duration_surface
            != crate::effect::RestrictionDurationSurface::LeadingUntilYourNextTurn
    {
        return None;
    }

    let modifier_text = describe_effect(modifier_effect);
    let modifier_text = modifier_text
        .trim()
        .trim_end_matches('.')
        .strip_suffix(" until your next turn")?;
    Some(format!(
        "Until your next turn, {} and its activated abilities can't be activated",
        lowercase_first(modifier_text)
    ))
}

/// "Until end of turn, target creature loses all abilities and has base power
/// and toughness 0/1" (Humble): lowering declares the single target with a
/// synthetic `TargetOnly` prelude and then applies each end-of-turn
/// modification to that tag. Fold the prelude back into the shared subject.
pub(super) fn describe_leading_duration_declared_target_modifiers(
    sequence: &crate::effects::SequenceEffect,
) -> Option<String> {
    if sequence.surface != ironsmith_core::SequenceSurface::CoordinatedLeadingDuration
        || sequence.result_label.is_some()
    {
        return None;
    }
    let effects: &[Effect] = if let [only] = sequence.effects.as_slice()
        && let Some(inner) = only.downcast_ref::<crate::effects::SequenceEffect>()
    {
        if inner.surface != ironsmith_core::SequenceSurface::Coordinated
            || inner.result_label.is_some()
        {
            return None;
        }
        &inner.effects
    } else {
        &sequence.effects
    };
    let [declaration, modifiers @ ..] = effects else {
        return None;
    };
    if modifiers.is_empty() {
        return None;
    }
    let declaration_tagged = declaration.downcast_ref::<crate::effects::TaggedEffect>()?;
    let target_only = declaration_tagged
        .effect
        .downcast_ref::<crate::effects::TargetOnlyEffect>()?;
    if target_only.explicit_declaration
        || target_only.chooser.is_some()
        || !target_only.target.is_target()
        || !target_only.target.count().is_single()
    {
        return None;
    }
    let mut clauses = Vec::with_capacity(modifiers.len());
    for (index, effect) in modifiers.iter().enumerate() {
        let tagged = effect.downcast_ref::<crate::effects::TaggedEffect>()?;
        let apply = tagged
            .effect
            .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
        if apply.target_spec.as_ref().map(ChooseSpec::unhinted)
            != Some(ChooseSpec::Tagged(declaration_tagged.tag.clone()).unhinted())
            || apply.until != Until::EndOfTurn
            || apply.condition.is_some()
        {
            return None;
        }
        let rendered = if index + 1 < modifiers.len() {
            with_nonfinal_quoted_grant(|| describe_effect(effect))
        } else {
            describe_effect(effect)
        };
        let rendered = rendered.trim().trim_end_matches('.');
        let body = split_coordinated_duration(rendered, &Until::EndOfTurn)
            .map(|(body, where_x)| format!("{body}{where_x}"))
            .unwrap_or_else(|| rendered.to_string());
        let body = body
            .strip_prefix("It ")
            .or_else(|| body.strip_prefix("it "))?
            .to_string();
        if body.contains("until end of turn") {
            return None;
        }
        clauses.push(body);
    }
    let last = clauses.pop()?;
    let body = if clauses.is_empty() {
        last
    } else if clauses.len() == 1 {
        format!("{} and {last}", clauses[0])
    } else {
        format!("{}, and {last}", clauses.join(", "))
    };
    Some(format!(
        "Until end of turn, {} {body}",
        describe_choose_spec(&target_only.target)
    ))
}

/// "Until end of turn, target non-Brushwagg creature gets +1/+1 for each
/// supertype, card type, and subtype it has" (Embiggen): a synthetic target
/// declaration followed by a per-count pump of that same target whose count
/// also reads that target.
pub(super) fn describe_leading_duration_declared_target_for_each_pump(
    sequence: &crate::effects::SequenceEffect,
) -> Option<String> {
    if sequence.surface != ironsmith_core::SequenceSurface::CoordinatedLeadingDuration
        || sequence.result_label.is_some()
    {
        return None;
    }
    let [declaration, pump_effect] = sequence.effects.as_slice() else {
        return None;
    };
    let target_only = structural_unwrap_render_wrappers(declaration)
        .downcast_ref::<crate::effects::TargetOnlyEffect>()?;
    if target_only.explicit_declaration || target_only.chooser.is_some() {
        return None;
    }
    let pump = structural_unwrap_render_wrappers(pump_effect)
        .downcast_ref::<crate::effects::ModifyPowerToughnessForEachEffect>()?;
    if pump.target != target_only.target || pump.duration != Until::EndOfTurn {
        return None;
    }
    let target_text = describe_choose_spec(&pump.target);
    let rendered = describe_effect(pump_effect);
    let rendered = rendered.trim().trim_end_matches('.');
    let body = rendered.strip_suffix(" until end of turn")?;
    let (head, tail) = body.split_at(body.find(&target_text)? + target_text.len());
    let tail = tail.replace(&format!(" {target_text} "), " it ");
    let suffix = format!(" {target_text}");
    let tail = if tail.ends_with(&suffix) {
        format!("{} it", &tail[..tail.len() - suffix.len()])
    } else {
        tail
    };
    Some(format!("Until end of turn, {}{tail}", lowercase_first(head)))
}

/// "Creatures target player controls get -2/-0 and lose all creature types
/// until end of turn" (Ego Erasure): a synthetic target-player declaration
/// followed by end-of-turn modifications of one set that player controls.
pub(super) fn describe_target_player_controlled_set_modifiers(
    effects: &[Effect],
) -> Option<String> {
    let [declaration, modifiers @ ..] = effects else {
        return None;
    };
    if modifiers.len() < 2 {
        return None;
    }
    let target_only = structural_unwrap_render_wrappers(declaration)
        .downcast_ref::<crate::effects::TargetOnlyEffect>()?;
    if target_only.explicit_declaration || target_only.chooser.is_some() {
        return None;
    }
    let player = choose_spec_player_filter(&target_only.target)?;
    if !matches!(player, PlayerFilter::Target(_)) {
        return None;
    }
    let mut shared_filter: Option<&ObjectFilter> = None;
    let mut bodies = Vec::with_capacity(modifiers.len());
    let mut subject: Option<String> = None;
    for effect in modifiers {
        let apply = structural_unwrap_render_wrappers(effect)
            .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
        let crate::continuous::EffectTarget::Filter(filter) = &apply.target else {
            return None;
        };
        if filter.controller.as_ref() != Some(&player)
            || apply.until != Until::EndOfTurn
            || apply.condition.is_some()
            || shared_filter.is_some_and(|shared| shared != filter)
        {
            return None;
        }
        shared_filter = Some(filter);
        let rendered = describe_effect(effect);
        let rendered = rendered.trim().trim_end_matches('.');
        let body = rendered.strip_suffix(" until end of turn")?;
        let (head, predicate) = body.split_once(" controls ")?;
        let head = format!("{head} controls");
        if subject
            .as_ref()
            .is_some_and(|existing| !existing.eq_ignore_ascii_case(&head))
        {
            return None;
        }
        subject.get_or_insert(head);
        if predicate.contains("until end of turn") {
            return None;
        }
        bodies.push(predicate.to_string());
    }
    let subject = subject?;
    let last = bodies.pop()?;
    let body = if bodies.len() == 1 {
        format!("{} and {last}", bodies[0])
    } else {
        format!("{}, and {last}", bodies.join(", "))
    };
    Some(format!(
        "{} {body} until end of turn",
        capitalize_first(&subject)
    ))
}

pub(super) fn describe_shared_target_end_of_turn_modifications(
    sequence: &crate::effects::SequenceEffect,
) -> Option<String> {
    if !matches!(
        sequence.surface,
        ironsmith_core::SequenceSurface::Coordinated
            | ironsmith_core::SequenceSurface::CoordinatedLeadingDuration
    ) || sequence.effects.len() < 2
    {
        return None;
    }
    fn collect_modifiers<'a>(effects: &'a [Effect], leaves: &mut Vec<&'a Effect>) -> Option<()> {
        for effect in effects {
            if let Some(inner) = effect.downcast_ref::<crate::effects::SequenceEffect>() {
                if inner.surface != ironsmith_core::SequenceSurface::Coordinated
                    || inner.result_label.is_some()
                {
                    return None;
                }
                collect_modifiers(&inner.effects, leaves)?;
            } else {
                leaves.push(effect);
            }
        }
        Some(())
    }
    // "Until end of turn, up to two target creatures each have base power
    // and toughness 3/3, gain flying, and become blue Illusions ..."
    // (Phantasmal Form): lowering may open with a synthetic declaration of
    // the shared target and repeat the identical target spec on later
    // modifiers. Identical specs bind the one declared target slot at
    // runtime, so they read as the same objects.
    let mut leaves = Vec::new();
    collect_modifiers(&sequence.effects, &mut leaves)?;
    if leaves.len() >= 3
        && let Some(declaration) = leaves[0].downcast_ref::<crate::effects::TargetOnlyEffect>()
        && !declaration.explicit_declaration
        && declaration.chooser.is_none()
        && leaves[1]
            .downcast_ref::<crate::effects::TaggedEffect>()
            .and_then(|tagged| tagged.effect.downcast_ref::<crate::effects::ApplyContinuousEffect>())
            .and_then(|apply| apply.target_spec.as_ref())
            .is_some_and(|spec| spec.unhinted() == declaration.target.unhinted())
    {
        leaves.remove(0);
    }
    let [first_effect, following @ ..] = leaves.as_slice() else {
        return None;
    };
    let first_tagged = first_effect.downcast_ref::<crate::effects::TaggedEffect>()?;
    let first = first_tagged
        .effect
        .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    let target = first.target_spec.as_ref()?;
    if !target.is_target() || first.until != Until::EndOfTurn || first.condition.is_some() {
        return None;
    }
    let shared = ChooseSpec::Tagged(first_tagged.tag.clone());
    let mut following_effects = Vec::with_capacity(following.len());
    for effect in following {
        let tagged = effect.downcast_ref::<crate::effects::TaggedEffect>()?;
        let apply = tagged
            .effect
            .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
        let spec = apply.target_spec.as_ref().map(ChooseSpec::unhinted);
        if apply.until != Until::EndOfTurn || apply.condition.is_some() {
            return None;
        }
        if spec == Some(shared.unhinted()) {
            following_effects.push((*effect).clone());
        } else if spec == Some(target.unhinted()) {
            // Rendered with its own (identical) target phrase; the clause
            // loop below drops that repeated subject.
            following_effects.push((*effect).clone());
        } else {
            return None;
        }
    }
    // The plain shape (first modifier then same-target grants) keeps each
    // authored follower group as one clause.
    if sequence.effects[0].downcast_ref::<crate::effects::TaggedEffect>().is_some()
        && following_effects
            .iter()
            .zip(following.iter())
            .all(|(rendered, original)| rendered == *original)
    {
        following_effects = sequence.effects[1..].to_vec();
    }

    let strip_duration = |text: String| {
        let text = text.trim().trim_end_matches('.');
        if let Some((body, where_clause)) = split_coordinated_duration(text, &Until::EndOfTurn) {
            let where_clause = if where_clause == ", where X is X" {
                ""
            } else {
                where_clause.as_str()
            };
            format!("{body}{where_clause}")
        } else {
            text.to_string()
        }
    };
    // Some clauses spell their duration inside the phrase rather than as a
    // trailing "until end of turn". The sequence already opens with the
    // shared duration, so they render without that inline copy.
    let describe_effect =
        |effect: &Effect| crate::compiled_text::with_shared_turn_duration(|| describe_effect(effect));
    let mut clauses = Vec::with_capacity(following_effects.len() + 1);
    let mut first_clause = strip_duration(describe_effect(first_effect));
    if target.count().is_any_number() && !first_clause.contains(" each ") {
        for predicate in [" get ", " gain ", " become ", " lose ", " have "] {
            if let Some((head, tail)) = first_clause.split_once(predicate) {
                first_clause = format!("{head} each{predicate}{tail}");
                break;
            }
        }
    }
    let mut first_chars = first_clause.chars();
    let first_char = first_chars.next()?.to_lowercase().collect::<String>();
    clauses.push(format!("{first_char}{}", first_chars.as_str()));
    let repeated_subject = describe_choose_spec(target);
    let repeated_subject_capitalized = capitalize_first(&repeated_subject);
    for effect in &following_effects {
        let clause = strip_duration(describe_effect(effect));
        let clause = clause
            .strip_prefix(&format!("{repeated_subject_capitalized} "))
            .or_else(|| clause.strip_prefix(&format!("{repeated_subject} ")))
            .map(|rest| rest.strip_prefix("each ").unwrap_or(rest).to_string())
            .unwrap_or(clause);
        let clause = clause
            .strip_prefix("It ")
            .or_else(|| clause.strip_prefix("it "))
            .or_else(|| clause.strip_prefix("Each of them "))
            .or_else(|| clause.strip_prefix("each of them "))
            .or_else(|| clause.strip_prefix("They "))
            .or_else(|| clause.strip_prefix("they "))
            .unwrap_or(&clause);
        let clause = clause
            .strip_prefix("gains can attack ")
            .map(|tail| format!("can attack {tail}"))
            .unwrap_or_else(|| clause.to_string());
        let clause = if target.count().max != Some(1) {
            [
                ("gains ", "gain "),
                ("gets ", "get "),
                ("has ", "have "),
                ("loses ", "lose "),
                ("becomes ", "become "),
            ]
            .into_iter()
            .find_map(|(singular, plural)| {
                clause
                    .strip_prefix(singular)
                    .map(|tail| format!("{plural}{tail}"))
            })
            .unwrap_or(clause)
        } else {
            clause
        };
        clauses.push(clause);
    }
    if clauses.len() >= 2 {
        let penultimate = clauses.len() - 2;
        if clauses[penultimate].starts_with("gains \"") && clauses[penultimate].ends_with(".\"") {
            let shortened_len = clauses[penultimate].len() - 2;
            clauses[penultimate].truncate(shortened_len);
            clauses[penultimate].push_str(",\"");
        }
    }
    let final_clause = clauses.pop()?;
    let body = if clauses.len() == 1 {
        format!("{} and {final_clause}", clauses[0])
    } else if clauses.last().is_some_and(|clause| clause.ends_with(",\"")) {
        format!("{} and {final_clause}", clauses.join(", "))
    } else {
        format!("{}, and {final_clause}", clauses.join(", "))
    };
    if sequence.surface == ironsmith_core::SequenceSurface::CoordinatedLeadingDuration {
        Some(format!("Until end of turn, {body}"))
    } else {
        Some(format!("{} until end of turn", capitalize_first(&body)))
    }
}

#[cfg(test)]
mod coordinated_sequence_tests {
    use super::*;

    fn next_turn_modifier_and_activation_lock(
        modifier_tag: &str,
        restriction_tag: &str,
        duration: Until,
    ) -> Effect {
        let mut creature = ObjectFilter::creature();
        creature.set_explicit_card_type_noun(Some(CardType::Creature));
        let target = ChooseSpec::target(ChooseSpec::Object(creature))
            .with_count(crate::effect::ChoiceCount::up_to(1));
        let modifier = Effect::new(
            crate::effects::ApplyContinuousEffect::with_spec_runtime(
                target,
                crate::effects::continuous::RuntimeModification::ModifyPowerToughness {
                    power: Value::Fixed(-3),
                    toughness: Value::Fixed(0),
                },
                Until::YourNextTurn,
            )
            .require_creature_target(),
        )
        .tag(modifier_tag);
        let target_only = Effect::new(crate::effects::TargetOnlyEffect::new(ChooseSpec::Tagged(
            TagKey::from(modifier_tag),
        )))
        .tag("targeted_1");
        let restriction = Effect::new(
            crate::effects::CantEffect::new(
                crate::effect::Restriction::activate_abilities_of(ObjectFilter::tagged(
                    restriction_tag,
                )),
                duration,
            )
            .with_duration_surface(
                crate::effect::RestrictionDurationSurface::LeadingUntilYourNextTurn,
            ),
        );
        Effect::new(
            crate::effects::SequenceEffect::coordinated_with_leading_duration(vec![
                modifier,
                target_only,
                restriction,
            ]),
        )
    }

    #[test]
    fn next_turn_modifier_and_activation_lock_requires_one_correlated_target() {
        let exact =
            next_turn_modifier_and_activation_lock("pumped_0", "pumped_0", Until::YourNextTurn);
        assert_eq!(
            describe_effect(&exact),
            "Until your next turn, up to one target creature gets -3/-0 and its activated abilities can't be activated"
        );

        let wrong_tag =
            next_turn_modifier_and_activation_lock("pumped_0", "another_0", Until::YourNextTurn);
        assert_ne!(describe_effect(&wrong_tag), describe_effect(&exact));

        let wrong_duration =
            next_turn_modifier_and_activation_lock("pumped_0", "pumped_0", Until::EndOfTurn);
        assert_ne!(describe_effect(&wrong_duration), describe_effect(&exact));
    }

    fn coordinated_damage_life_sequence(
        announced_target: ChooseSpec,
        damage_target: ChooseSpec,
        gain_player: PlayerFilter,
    ) -> Effect {
        Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            Effect::new(crate::effects::TargetOnlyEffect::new(announced_target)),
            Effect::new(crate::effects::DealDamageEffect::new(
                Value::Fixed(4),
                damage_target,
            )),
            Effect::new(crate::effects::GainLifeEffect::with_filter(
                Value::Fixed(2),
                gain_player,
            )),
        ]))
    }

    #[test]
    fn coordinated_damage_and_life_gain_keeps_the_changed_subject() {
        let exact = coordinated_damage_life_sequence(
            ChooseSpec::AnyTarget,
            ChooseSpec::AnyTarget,
            PlayerFilter::You,
        );
        assert_eq!(
            describe_effect(&exact),
            "Deal 4 damage to any target and you gain 2 life"
        );

        let mismatched_target = coordinated_damage_life_sequence(
            ChooseSpec::AnyTarget,
            ChooseSpec::target_player(),
            PlayerFilter::You,
        );
        assert_ne!(describe_effect(&mismatched_target), describe_effect(&exact));

        let wrong_player = coordinated_damage_life_sequence(
            ChooseSpec::AnyTarget,
            ChooseSpec::AnyTarget,
            PlayerFilter::Opponent,
        );
        assert_ne!(describe_effect(&wrong_player), describe_effect(&exact));

        let source_wrapped_effects = vec![
            Effect::new(crate::effects::TargetOnlyEffect::new(ChooseSpec::AnyTarget)),
            Effect::new(crate::effects::ExecuteWithSourceEffect::new(
                ChooseSpec::Tagged(TagKey::from("triggering")),
                Effect::new(crate::effects::DealDamageEffect::new(
                    Value::Fixed(1),
                    ChooseSpec::AnyTarget,
                )),
            )),
            Effect::new(crate::effects::GainLifeEffect::you(Value::Fixed(1))),
        ];
        assert!(
            describe_coordinated_action_then_you_gain_life(&source_wrapped_effects).is_some(),
            "{source_wrapped_effects:#?}\ndamage={}\ngain={}",
            describe_effect(&source_wrapped_effects[1]),
            describe_effect(&source_wrapped_effects[2]),
        );
        let source_wrapped = Effect::new(crate::effects::SequenceEffect::coordinated(
            source_wrapped_effects,
        ));
        let rendered = describe_effect(&source_wrapped);
        assert!(rendered.contains(" and you gain 1 life"), "{rendered}");
        assert!(!rendered.contains(", and gain"), "{rendered}");
    }

    fn coordinated_player_action_life_sequence(
        announced_target: ChooseSpec,
        action: Effect,
    ) -> Effect {
        Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            Effect::new(crate::effects::TargetOnlyEffect::new(announced_target)),
            action,
            Effect::new(crate::effects::GainLifeEffect::you(Value::X)),
        ]))
    }

    #[test]
    fn coordinated_target_player_mill_and_life_gain_keep_the_changed_subject() {
        let exact = coordinated_player_action_life_sequence(
            ChooseSpec::target_player(),
            Effect::new(crate::effects::MillEffect::new(
                Value::X,
                PlayerFilter::target_player(),
            )),
        );
        assert_eq!(
            describe_effect(&exact),
            "Target player mills X cards and you gain X life"
        );

        let mismatched_target = coordinated_player_action_life_sequence(
            ChooseSpec::target_opponent(),
            Effect::new(crate::effects::MillEffect::new(
                Value::X,
                PlayerFilter::target_player(),
            )),
        );
        assert_ne!(describe_effect(&mismatched_target), describe_effect(&exact));
    }

    #[test]
    fn coordinated_target_opponent_discard_and_life_gain_keep_the_changed_subject() {
        let exact = coordinated_player_action_life_sequence(
            ChooseSpec::target_opponent(),
            Effect::new(crate::effects::DiscardEffect::new_with_filter(
                Value::Fixed(2),
                PlayerFilter::target_opponent(),
                false,
                None,
            )),
        );
        assert_eq!(
            describe_effect(&exact),
            "Target opponent discards two cards and you gain X life"
        );

        let wrong_actor = Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            Effect::new(crate::effects::TargetOnlyEffect::new(
                ChooseSpec::target_opponent(),
            )),
            Effect::new(crate::effects::DiscardEffect::new_with_filter(
                Value::Fixed(2),
                PlayerFilter::target_opponent(),
                false,
                None,
            )),
            Effect::new(crate::effects::GainLifeEffect::with_filter(
                Value::X,
                PlayerFilter::Opponent,
            )),
        ]));
        assert_ne!(describe_effect(&wrong_actor), describe_effect(&exact));
    }

    fn tagged_power(tag: &str) -> Value {
        Value::PowerOf(Box::new(ChooseSpec::Tagged(crate::TagKey::from(tag))))
            .with_surface_hint(ironsmith_core::ValueSurfaceHint::WhereXIs)
    }

    fn tagged_power_with_it_surface(tag: &str) -> Value {
        Value::PowerOf(Box::new(
            ChooseSpec::Tagged(crate::TagKey::from(tag)).with_surface_hint(
                crate::target::ChooseSpecSurfaceHint::SourceReference(
                    crate::target::SourceReferenceSurface::ThisPermanentType("it".to_string()),
                ),
            ),
        ))
        .with_surface_hint(ironsmith_core::ValueSurfaceHint::WhereXIs)
    }

    fn target_player_life_sequence(loss: Value, gain: Value) -> Effect {
        Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            Effect::new(crate::effects::TargetOnlyEffect::new(
                ChooseSpec::target_player(),
            )),
            Effect::new(crate::effects::LoseLifeEffect::with_filter(
                loss,
                PlayerFilter::target_player(),
            )),
            Effect::new(crate::effects::GainLifeEffect::you(gain)),
        ]))
    }

    fn target_player_graveyard_creature_count(owner: PlayerFilter) -> Value {
        let mut filter = ObjectFilter::default().in_zone(Zone::Graveyard);
        filter.owner = Some(owner);
        filter.card_types = vec![CardType::Creature];
        Value::Count(filter).with_surface_hint(ironsmith_core::ValueSurfaceHint::WhereXIs)
    }

    fn target_scoped_draw_and_lose(owner: PlayerFilter) -> Effect {
        let count = target_player_graveyard_creature_count(owner);
        Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            Effect::new(crate::effects::TargetOnlyEffect::new(
                ChooseSpec::target_player(),
            )),
            Effect::new(crate::effects::DrawCardsEffect::you(count.clone())),
            Effect::new(crate::effects::LoseLifeEffect::you(count)),
        ]))
    }

    #[test]
    fn target_declared_only_in_shared_count_is_not_rendered_as_choose_prelude() {
        assert_eq!(
            describe_effect(&target_scoped_draw_and_lose(PlayerFilter::target_player())),
            "You draw X cards and you lose X life, where X is the number of creature cards in target player's graveyard"
        );
    }

    #[test]
    fn unrelated_owner_count_keeps_the_executable_target_declaration_visible() {
        assert_ne!(
            describe_effect(&target_scoped_draw_and_lose(PlayerFilter::You)),
            "You draw X cards and you lose X life, where X is the number of creature cards in target player's graveyard"
        );
    }

    #[test]
    fn coordinated_target_player_life_pair_shares_one_tagged_power_basis() {
        let amount = tagged_power_with_it_surface("triggering");
        assert_eq!(
            describe_effect(&target_player_life_sequence(amount.clone(), amount)),
            "Target player loses X life and you gain X life, where X is its power"
        );
    }

    #[test]
    fn generic_tagged_power_keeps_explicit_creature_antecedent() {
        let amount = tagged_power("triggering");
        assert_eq!(
            describe_effect(&target_player_life_sequence(amount.clone(), amount)),
            "Target player loses X life and you gain X life, where X is that creature's power"
        );
    }

    #[test]
    fn coordinated_target_player_life_pair_rejects_mismatched_lki_tags() {
        let rendered = describe_effect(&target_player_life_sequence(
            tagged_power("triggering"),
            tagged_power("other"),
        ));
        assert_ne!(
            rendered,
            "Target player loses X life and you gain X life, where X is that creature's power"
        );
    }

    #[test]
    fn coordinated_target_player_life_pair_rejects_unequal_amounts() {
        let target = crate::effects::TargetOnlyEffect::new(ChooseSpec::target_player());
        let lose = crate::effects::LoseLifeEffect::with_filter(
            tagged_power("triggering"),
            PlayerFilter::target_player(),
        );
        let gain = crate::effects::GainLifeEffect::you(Value::Fixed(2));

        assert_eq!(
            describe_target_player_lose_then_you_gain_life(&target, &lose, &gain),
            None,
            "the shared-X surface must not claim unequal executable life amounts"
        );
    }

    #[test]
    fn repeated_explicit_may_clauses_keep_the_independent_clause_comma() {
        let sequence = Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            Effect::new(crate::effects::MayEffect::new(vec![Effect::draw(
                Value::Fixed(1),
            )])),
            Effect::new(crate::effects::MayEffect::new(vec![Effect::gain_life(1)])),
        ]));

        assert_eq!(
            describe_effect(&sequence),
            "You may draw a card, and you may gain 1 life"
        );
    }

    #[test]
    fn exactly_three_independent_clauses_use_the_oracle_list_conjunction() {
        let triggering = TagKey::from("triggering");
        let counters = Effect::new(crate::effects::ForEachObject::new(
            ObjectFilter::creature().controlled_by(PlayerFilter::You),
            vec![Effect::new(crate::effects::PutCountersEffect::new(
                CounterType::PlusOnePlusOne,
                1,
                ChooseSpec::Iterated,
            ))],
        ))
        .tag("counters_0");
        let effects = vec![
            Effect::new(crate::effects::SacrificeTargetEffect::new(
                ChooseSpec::Tagged(triggering),
            )),
            Effect::draw(Value::Fixed(1)),
            counters,
        ];

        assert_eq!(
            describe_typed_coordinated_clause_fallback(&effects).as_deref(),
            Some("Sacrifice it, draw a card, and put a +1/+1 counter on each creature you control")
        );
        assert_eq!(
            describe_effect(&Effect::new(crate::effects::SequenceEffect::coordinated(
                effects
            ))),
            "Sacrifice it, draw a card, and put a +1/+1 counter on each creature you control"
        );
    }

    #[test]
    fn coordinated_fallback_preserves_two_children_and_rejects_multisentence_third_child() {
        let pair = vec![Effect::draw(Value::Fixed(1)), Effect::gain_life(1)];
        assert_eq!(
            describe_typed_coordinated_clause_fallback(&pair).as_deref(),
            Some("Draw a card and you gain 1 life")
        );

        let nested = Effect::new(crate::effects::SequenceEffect::new(vec![
            Effect::draw(Value::Fixed(1)),
            Effect::gain_life(1),
        ]));
        let near_miss = vec![
            Effect::sacrifice_source(),
            Effect::draw(Value::Fixed(1)),
            nested,
        ];
        assert_eq!(describe_typed_coordinated_clause_fallback(&near_miss), None);
    }

    #[test]
    fn source_control_transfer_then_untap_conjugates_the_shared_player_subject() {
        let mut control = crate::effects::ApplyContinuousEffect::new_runtime(
            crate::continuous::EffectTarget::Source,
            crate::effects::continuous::RuntimeModification::ChangeControllerToPlayer(
                PlayerFilter::Attacking,
            ),
            Until::Forever,
        );
        control.target_spec = Some(ChooseSpec::Source.with_surface_hint(
            crate::target::ChooseSpecSurfaceHint::SourceReference(
                crate::target::SourceReferenceSurface::ThisPermanentType(
                    "this artifact".to_string(),
                ),
            ),
        ));
        let sequence = Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            Effect::new(control).tag(TagKey::from("controlled")),
            Effect::untap(ChooseSpec::Source).tag(TagKey::from("untapped")),
        ]));

        assert_eq!(
            describe_effect(&sequence),
            "The attacking player gains control of this artifact and untaps it"
        );
    }

    #[test]
    fn leading_if_consequence_stays_in_the_same_lowercase_clause() {
        let conditional = Effect::new(crate::effects::ConditionalEffect::new(
            Condition::ValueComparison {
                left: Value::Fixed(5),
                operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                right: Value::Fixed(5),
            },
            vec![Effect::sacrifice_source()],
            Vec::new(),
        ));

        let rendered = describe_effect(&conditional);
        assert!(rendered.contains(", sacrifice this source"), "{rendered}");
    }

    #[test]
    fn coordinated_non_target_exiles_share_the_authored_verb() {
        let human = ObjectFilter::default()
            .with_subtype(crate::types::Subtype::Human)
            .you_control()
            .in_zone(Zone::Battlefield);
        let artifact = ObjectFilter::artifact()
            .you_control()
            .in_zone(Zone::Battlefield);
        let exile = |filter| {
            Effect::new(crate::effects::MoveToZoneEffect::new(
                ChooseSpec::Object(filter).with_count(crate::effect::ChoiceCount::exactly(1)),
                Zone::Exile,
                true,
            ))
        };
        let sequence = Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            exile(human),
            exile(artifact),
        ]));

        assert_eq!(
            describe_effect(&sequence),
            "Exile a Human you control and an artifact you control"
        );
    }

    #[test]
    fn coordinated_damage_elides_only_the_typed_shared_action() {
        let sequence = Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            Effect::deal_damage(Value::Fixed(2), ChooseSpec::target_creature()),
            Effect::deal_damage(
                Value::Fixed(2),
                ChooseSpec::PlayerOrPlaneswalker(PlayerFilter::Any),
            ),
        ]));
        assert_eq!(
            describe_effect(&sequence),
            "Deal 2 damage to target creature and 2 damage to target player or planeswalker"
        );
    }

    #[test]
    fn coordinated_opponent_damage_and_life_gain_share_one_dynamic_amount() {
        let amount = Value::Count(
            ObjectFilter::creature()
                .in_zone(Zone::Battlefield)
                .controlled_by(PlayerFilter::You),
        )
        .with_surface_hint(ValueSurfaceHint::WhereXIs);
        let sequence = Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            Effect::for_players(
                PlayerFilter::Opponent,
                vec![Effect::deal_damage(
                    amount.clone(),
                    ChooseSpec::Player(PlayerFilter::IteratedPlayer),
                )],
            ),
            Effect::gain_life(amount),
        ]));

        assert_eq!(
            describe_effect(&sequence),
            "it deals X damage to each opponent and you gain X life, where X is the number of creatures you control"
        );
    }

    #[test]
    fn coordinated_tagged_damage_and_life_gain_share_one_dynamic_amount() {
        let amount = Value::Count(
            ObjectFilter::default()
                .in_zone(Zone::Graveyard)
                .owned_by(PlayerFilter::You)
                .with_ability_marker("cycling"),
        )
        .with_surface_hint(ValueSurfaceHint::WhereXIs);
        let sequence = Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            Effect::deal_damage(amount.clone(), ChooseSpec::AnyTarget)
                .tag(TagKey::from("damaged_0")),
            Effect::gain_life(amount),
        ]));

        assert_eq!(
            describe_effect(&sequence),
            "Deal X damage to any target and you gain X life, where X is the number of cards with cycling in your graveyard"
        );
    }

    #[test]
    fn permanent_same_subject_continuous_chain_renders_each_typed_action() {
        let filter = ObjectFilter::creature()
            .controlled_by(PlayerFilter::Target(Box::new(PlayerFilter::Opponent)));
        let remove = Effect::new(
            crate::effects::ApplyContinuousEffect::new_runtime(
                crate::continuous::EffectTarget::Filter(filter.clone()),
                crate::effects::continuous::RuntimeModification::RemoveAllAbilities,
                Until::Forever,
            )
            .with_set_quantifier_surface(Some(ironsmith_core::SetQuantifierSurface::Each))
            .lock_filter_at_resolution(),
        );
        let add_subtype = Effect::new(crate::effects::ApplyContinuousEffect::new(
            crate::continuous::EffectTarget::Filter(filter.clone()),
            crate::continuous::Modification::AddSubtypes(vec![crate::types::Subtype::Coward]),
            Until::Forever,
        ));
        let set_pt = Effect::new(crate::effects::ApplyContinuousEffect::new(
            crate::continuous::EffectTarget::Filter(filter),
            crate::continuous::Modification::SetPowerToughness {
                power: Value::Fixed(1),
                toughness: Value::Fixed(1),
                sublayer: crate::continuous::PtSublayer::Setting,
            },
            Until::Forever,
        ));
        let sequence = Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            Effect::new(crate::effects::TargetOnlyEffect::new(ChooseSpec::target(
                ChooseSpec::Player(PlayerFilter::Opponent),
            ))),
            remove,
            add_subtype,
            set_pt,
        ]));

        assert_eq!(
            describe_effect(&sequence),
            "Each creature target opponent controls loses all abilities, becomes a Coward in addition to its other types, and has base power and toughness 1/1"
        );
    }

    #[test]
    fn mixed_cant_block_and_subtype_chain_folds_the_shared_target_declaration() {
        let target_tag = TagKey::from("targeted_0");
        let target_spec = ChooseSpec::target(ChooseSpec::Object(ObjectFilter::creature()));
        let target =
            Effect::new(crate::effects::TargetOnlyEffect::new(target_spec)).tag(target_tag.clone());
        let cant = Effect::new(crate::effects::CantEffect::until_end_of_turn(
            crate::effect::Restriction::block(ObjectFilter::tagged(target_tag.clone())),
        ));
        let subtype = Effect::new(crate::effects::ApplyContinuousEffect::with_spec(
            ChooseSpec::Tagged(target_tag),
            crate::continuous::Modification::AddSubtypes(vec![crate::types::Subtype::Coward]),
            Until::EndOfTurn,
        ))
        .tag("subtyped_1");
        let sequence = Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            target, cant, subtype,
        ]));

        assert_eq!(
            describe_effect(&sequence),
            "Target creature can't block this turn and becomes a Coward in addition to its other types until end of turn"
        );
    }

    #[test]
    fn source_animation_and_unblockable_chain_keeps_all_characteristics() {
        let mut animation = crate::effects::ApplyContinuousEffect::with_spec(
            ChooseSpec::Source,
            crate::continuous::Modification::AddCardTypes(vec![
                CardType::Artifact,
                CardType::Creature,
            ]),
            Until::EndOfTurn,
        )
        .with_source_reference_surface(crate::target::SourceReferenceSurface::ThisPermanentType(
            "artifact".to_string(),
        ))
        .with_animation_pt_surface(Some(
            ironsmith_core::AnimationPtSurface::LeadingPowerToughness,
        ));
        animation.additional_modifications.extend([
            crate::continuous::Modification::SetPowerToughness {
                power: Value::Fixed(2),
                toughness: Value::Fixed(2),
                sublayer: crate::continuous::PtSublayer::Setting,
            },
            crate::continuous::Modification::SetColors(
                crate::color::ColorSet::BLUE.union(crate::color::ColorSet::BLACK),
            ),
            crate::continuous::Modification::RemoveAllSubtypesOfFamily(
                crate::types::SubtypeFamily::Creature,
            ),
            crate::continuous::Modification::AddSubtypes(vec![crate::types::Subtype::Horror]),
        ]);
        let sequence = Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            Effect::new(animation),
            Effect::new(crate::effects::CantEffect::until_end_of_turn(
                crate::effect::Restriction::be_blocked(ObjectFilter::source()),
            )),
        ]));

        assert_eq!(
            describe_effect(&sequence),
            "This artifact becomes a 2/2 blue and black Horror artifact creature until end of turn and can't be blocked this turn"
        );
    }

    fn triggering_spell_color_protection_bundle(
        colors: [crate::color::ColorSet; 5],
    ) -> Vec<Effect> {
        let mut animation = crate::effects::ApplyContinuousEffect::with_spec(
            ChooseSpec::Source,
            crate::continuous::Modification::SetCardTypes(vec![CardType::Creature]),
            Until::Forever,
        )
        .with_animation_pt_surface(Some(
            ironsmith_core::AnimationPtSurface::LeadingPowerToughness,
        ))
        .with_additional_modification(crate::continuous::Modification::SetPowerToughness {
            power: Value::Fixed(4),
            toughness: Value::Fixed(4),
            sublayer: crate::continuous::PtSublayer::Setting,
        })
        .resolve_set_pt_values_at_resolution();
        animation.additional_modifications.extend([
            crate::continuous::Modification::RemoveAllSubtypesOfFamily(
                crate::types::SubtypeFamily::Creature,
            ),
            crate::continuous::Modification::AddSubtypes(vec![crate::types::Subtype::Giant]),
        ]);

        let mut effects = vec![Effect::new(animation)];
        for color in colors {
            let mut filter = ObjectFilter::default();
            filter.colors = Some(color);
            let grant = Effect::new(crate::effects::ApplyContinuousEffect::with_spec(
                ChooseSpec::Source,
                crate::continuous::Modification::AddAbility(
                    crate::static_abilities::StaticAbility::protection(
                        crate::ability::ProtectionFrom::Color(color),
                    ),
                ),
                Until::Forever,
            ));
            effects.push(Effect::new(crate::effects::ConditionalEffect::if_only(
                crate::effect::Condition::TaggedObjectMatches(TagKey::from("triggering"), filter),
                vec![grant],
            )));
        }
        effects
    }

    #[test]
    fn triggering_spell_color_protection_bundle_requires_all_five_exact_grants() {
        let colors = [
            crate::color::ColorSet::WHITE,
            crate::color::ColorSet::BLUE,
            crate::color::ColorSet::BLACK,
            crate::color::ColorSet::RED,
            crate::color::ColorSet::GREEN,
        ];
        let effects = triggering_spell_color_protection_bundle(colors);
        assert_eq!(
            describe_source_animation_with_triggering_spell_color_protection(&effects),
            Some(
                "it becomes a 4/4 Giant creature with protection from each of that spell's colors"
                    .to_string()
            )
        );

        let duplicate_red = [
            crate::color::ColorSet::WHITE,
            crate::color::ColorSet::BLUE,
            crate::color::ColorSet::BLACK,
            crate::color::ColorSet::RED,
            crate::color::ColorSet::RED,
        ];
        assert_eq!(
            describe_source_animation_with_triggering_spell_color_protection(
                &triggering_spell_color_protection_bundle(duplicate_red)
            ),
            None
        );
    }

    #[test]
    fn coordinated_sacrifice_then_attachment_keeps_the_choice_implicit() {
        let triggering = TagKey::from("triggering");
        let destination = TagKey::from("attachment_target_0");
        let sequence = Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            Effect::new(crate::effects::SacrificeTargetEffect::new(
                ChooseSpec::Tagged(triggering),
            )),
            Effect::new(
                crate::effects::ChooseObjectsEffect::new(
                    ObjectFilter::creature().controlled_by(PlayerFilter::You),
                    ChoiceCount::exactly(1),
                    PlayerFilter::You,
                    destination.clone(),
                )
                .in_zone(Zone::Battlefield),
            ),
            Effect::attach_objects(ChooseSpec::Source, ChooseSpec::Tagged(destination)),
        ]));

        assert_eq!(
            describe_effect(&sequence),
            "Sacrifice it and attach this source to a creature you control"
        );
    }

    #[test]
    fn coordinated_copy_all_stack_sets_preserves_both_fanouts() {
        let spells = ObjectFilter::spell().controlled_by(PlayerFilter::You);
        let mut triggered = ObjectFilter::ability();
        triggered.stack_kind = Some(StackObjectKind::TriggeredAbility);
        let mut abilities = ObjectFilter::default().in_zone(Zone::Stack);
        abilities.controller = Some(PlayerFilter::You);
        abilities.other = true;
        abilities.any_of = vec![ObjectFilter::activated_ability(), triggered];
        let sequence = Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            Effect::new(crate::effects::CopySpellEffect::single(ChooseSpec::All(
                spells,
            ))),
            Effect::new(crate::effects::CopySpellEffect::single(ChooseSpec::All(
                abilities,
            ))),
        ]));

        assert_eq!(
            describe_effect(&sequence),
            "Copy all spells you control, then copy all other activated and triggered abilities you control"
        );
        assert_eq!(
            describe_result_branch_effect_list(std::slice::from_ref(&sequence)),
            "Copy all spells you control, then copy all other activated and triggered abilities you control",
            "an ordinary coordinated specialist nested in a result branch must not use the generic result joiner"
        );
    }

    #[test]
    fn coordinated_gain_life_and_suspect_ignore_redundant_target_declaration() {
        let target = ChooseSpec::target(ChooseSpec::Object(
            ObjectFilter::creature().controlled_by(PlayerFilter::Opponent),
        ))
        .with_count(ChoiceCount::up_to(1));
        let sequence = Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            Effect::new(crate::effects::TargetOnlyEffect::new(target.clone())),
            Effect::gain_life(Value::Fixed(3)),
            Effect::suspect(target).tag("suspected_0"),
        ]));

        assert_eq!(
            describe_effect(&sequence),
            "You gain 3 life and suspect up to one target creature an opponent controls"
        );
    }

    #[test]
    fn coordinated_draw_followup_elides_repeated_you_subject() {
        let counters = Effect::new(crate::effects::PutCountersEffect::new(
            CounterType::Stun,
            3,
            ChooseSpec::Source,
        ))
        .tag("stunned_source");
        let counter_then_draw = Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            counters,
            Effect::draw(Value::Fixed(3)),
        ]));
        let sacrifice_then_draw = Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            Effect::sacrifice_source(),
            Effect::draw(Value::Fixed(3)),
        ]));

        assert_eq!(
            describe_effect(&counter_then_draw),
            "Put three stun counters on this source and draw three cards"
        );
        assert_eq!(
            describe_effect(&sacrifice_then_draw),
            "Sacrifice this source and draw three cards"
        );

        let result_branch = Effect::new(crate::effects::SequenceEffect::result_conjunction(
            vec![Effect::sacrifice_source(), Effect::draw(Value::Fixed(3))],
            false,
        ));
        assert_eq!(
            describe_result_branch_effect_list(std::slice::from_ref(&result_branch)),
            "Sacrifice this source and draw three cards"
        );
    }

    #[test]
    fn leading_result_conjunction_keeps_followup_in_a_new_sentence() {
        let result = Effect::new(crate::effects::SequenceEffect::result_conjunction(
            vec![
                Effect::draw(Value::Fixed(1)),
                Effect::gain_life(Value::Fixed(2)),
            ],
            false,
        ));
        let followup = Effect::scry(Value::Fixed(1));

        assert_eq!(
            describe_result_branch_effect_list(&[result, followup]),
            "Draw a card and gain 2 life. Scry 1"
        );
    }

    #[test]
    fn ordinary_coordination_does_not_inherit_result_sentence_boundary() {
        let coordinated = Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            Effect::draw(Value::Fixed(1)),
            Effect::gain_life(Value::Fixed(2)),
        ]));
        let followup = Effect::scry(Value::Fixed(1));

        assert_eq!(
            describe_leading_result_conjunction_then_followups(&[coordinated, followup]),
            None,
            "only an explicitly typed result conjunction may force this sentence boundary"
        );
    }

    #[test]
    fn counted_sacrifice_reflexive_rejoins_source_sentences() {
        let oracle = "Whenever this creature attacks, sacrifice any number of artifacts. When you sacrifice one or more artifacts this way, tap up to that many target creatures and draw that many cards.";
        let definition = crate::compiler_test_support::CardDefinitionBuilder::new(
            crate::ids::CardId::new(),
            "Counted Sacrifice Reflexive",
        )
        .card_types(vec![CardType::Creature])
        .parse_text(oracle)
        .expect("the counted sacrifice reflexive trigger should compile");

        assert_eq!(
            crate::compiled_text::compiled_text_lines(&definition),
            vec![oracle.to_string()]
        );
    }

    #[test]
    fn coordinated_equal_draws_use_iterated_player_back_reference() {
        let sequence = Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            Effect::draw(Value::Fixed(1)),
            Effect::new(crate::effects::DrawCardsEffect::new(
                Value::Fixed(1),
                PlayerFilter::IteratedPlayer,
            )),
        ]));

        assert_eq!(
            describe_effect(&sequence),
            "You and that player each draw a card"
        );
    }

    #[test]
    fn coordinated_player_restrictions_share_target_and_leading_duration() {
        let target_player = PlayerFilter::target_player();
        let leading = crate::effect::RestrictionDurationSurface::LeadingUntilEndOfTurn;
        let sequence = Effect::new(
            crate::effects::SequenceEffect::coordinated_with_leading_duration(vec![
                Effect::new(crate::effects::TargetOnlyEffect::new(
                    ChooseSpec::target_player(),
                )),
                Effect::new(
                    crate::effects::CantEffect::until_end_of_turn(
                        crate::effect::Restriction::cast_spells_matching(
                            target_player.clone(),
                            ObjectFilter::instant_or_sorcery(),
                        ),
                    )
                    .with_duration_surface(leading),
                ),
                Effect::new(
                    crate::effects::CantEffect::until_end_of_turn(
                        crate::effect::Restriction::activate_non_mana_abilities(target_player),
                    )
                    .with_duration_surface(leading),
                ),
            ]),
        );

        assert_eq!(
            describe_effect(&sequence),
            "Until end of turn, target player can't cast instant or sorcery spells, and that player can't activate abilities that aren't mana abilities"
        );
        let sequence = sequence
            .downcast_ref::<crate::effects::SequenceEffect>()
            .expect("expected the coordinated restriction sequence");
        assert_eq!(
            describe_effect_list(&sequence.effects),
            "Until end of turn, target player can't cast instant or sorcery spells, and that player can't activate abilities that aren't mana abilities",
            "migrated source-line lowering may expose the same typed members directly"
        );
        assert_eq!(
            describe_pre_clause_structural_effect_list(&sequence.effects).as_deref(),
            Some(
                "Until end of turn, target player can't cast instant or sorcery spells, and that player can't activate abilities that aren't mana abilities"
            )
        );
    }

    #[test]
    fn coordinated_additional_draw_keeps_both_you_subjects() {
        let additional = Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            Effect::lose_life(Value::Fixed(1)),
            Effect::draw(
                Value::Fixed(1)
                    .with_surface_hint(ironsmith_core::ValueSurfaceHint::AdditionalCards),
            ),
        ]));
        let ordinary = Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            Effect::lose_life(Value::Fixed(1)),
            Effect::draw(Value::Fixed(1)),
        ]));

        assert_eq!(
            describe_effect(&additional),
            "You lose 1 life and you draw an additional card"
        );
        let ordinary_sequence = ordinary
            .downcast_ref::<crate::effects::SequenceEffect>()
            .expect("ordinary control should remain a coordinated sequence");
        assert!(
            describe_you_lose_life_and_draw_additional(&ordinary_sequence.effects).is_none(),
            "ordinary draw must not opt into the explicit AdditionalCards surface"
        );
    }

    #[test]
    fn coordinated_fixed_draw_and_life_loss_keeps_both_you_subjects() {
        let sequence = Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            Effect::draw(Value::Fixed(2)),
            Effect::lose_life(Value::Fixed(2)),
        ]));

        assert_eq!(
            describe_effect(&sequence),
            "You draw two cards and you lose 2 life"
        );

        let mismatched = Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            Effect::draw(Value::Fixed(2)),
            Effect::lose_life(Value::Fixed(1)),
        ]));
        assert_ne!(
            describe_effect(&mismatched),
            "You draw two cards and you lose 1 life",
            "the exact shared-count coordinator must not claim mismatched values"
        );
    }

    #[test]
    fn coordinated_gain_then_draw_keeps_one_actor_subject() {
        let fixed = Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            Effect::gain_life(Value::Fixed(3)),
            Effect::draw(Value::Fixed(3)),
        ]));
        let variable = Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            Effect::gain_life(Value::X),
            Effect::draw(Value::X),
        ]));

        assert_eq!(
            describe_effect(&fixed),
            "You gain 3 life and draw three cards"
        );
        assert_eq!(
            describe_effect(&variable),
            "You gain X life and draw X cards"
        );
    }

    #[test]
    fn coordinated_opponent_action_draw_and_gain_keeps_three_authored_clauses() {
        let discard_draw_gain = Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            Effect::for_players(
                PlayerFilter::Opponent,
                vec![Effect::new(crate::effects::DiscardEffect::new(
                    1,
                    PlayerFilter::IteratedPlayer,
                    false,
                ))],
            ),
            Effect::draw(Value::Fixed(1)),
            Effect::gain_life(Value::Fixed(2)),
        ]));
        let lose_gain_draw = Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            Effect::for_players(
                PlayerFilter::Opponent,
                vec![Effect::new(crate::effects::LoseLifeEffect::with_filter(
                    1,
                    PlayerFilter::IteratedPlayer,
                ))],
            ),
            Effect::gain_life(Value::Fixed(1)),
            Effect::draw(Value::Fixed(1)),
        ]));

        assert_eq!(
            describe_effect(&discard_draw_gain),
            "Each opponent discards a card, you draw a card, and you gain 2 life"
        );
        assert_eq!(
            describe_effect(&lose_gain_draw),
            "Each opponent loses 1 life, you gain 1 life, and you draw a card"
        );
    }

    #[test]
    fn typed_coordinated_fallback_preserves_ordinary_source_conjunctions() {
        let effects = vec![
            Effect::draw(Value::Fixed(1)),
            Effect::gain_life(Value::Fixed(2)),
        ];
        let established_surface = describe_effect_list(&effects);
        let ordinary = Effect::new(crate::effects::SequenceEffect::coordinated(effects.clone()));
        let result = Effect::new(crate::effects::SequenceEffect::result_conjunction(
            effects, false,
        ));

        assert_ne!(describe_effect(&ordinary), established_surface);
        assert_eq!(
            describe_effect(&ordinary),
            "Draw a card and you gain 2 life"
        );
        assert_eq!(
            describe_typed_coordinated_result_branch(std::slice::from_ref(&ordinary)),
            None
        );
        assert_eq!(
            describe_typed_coordinated_result_branch(std::slice::from_ref(&result)).as_deref(),
            Some("Draw a card and you gain 2 life")
        );
    }

    #[test]
    fn unrelated_coordinated_bundle_keeps_effect_list_fallback() {
        let battlefield = Effect::new(crate::effects::ReturnToHandEffect::all(
            ObjectFilter::creature().in_zone(Zone::Battlefield),
        ));
        let graveyards = Effect::new(crate::effects::ReturnToHandEffect::all(
            ObjectFilter::creature().in_zone(Zone::Graveyard),
        ));
        let sequence = Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            battlefield,
            graveyards,
        ]));

        assert_eq!(
            describe_effect(&sequence),
            "Return all creatures on the battlefield and all creature cards in graveyards to their owners' hands"
        );
    }

    #[test]
    fn coordinated_owned_commanders_from_command_and_graveyard_keep_one_move_surface() {
        let command = Effect::new(crate::effects::ReturnToHandEffect::all(
            ObjectFilter::default()
                .owned_by(PlayerFilter::You)
                .commander()
                .in_zone(Zone::Command),
        ));
        let graveyard = Effect::new(crate::effects::ReturnToHandEffect::all(
            ObjectFilter::default()
                .owned_by(PlayerFilter::You)
                .commander()
                .in_zone(Zone::Graveyard),
        ));
        let sequence = Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            command.clone(),
            graveyard.clone(),
        ]));

        assert_eq!(
            describe_effect(&sequence),
            "Put all commanders you own from the command zone and from your graveyard into your hand"
        );

        let wrong_zone = Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            command,
            Effect::new(crate::effects::ReturnToHandEffect::all(
                ObjectFilter::default()
                    .owned_by(PlayerFilter::You)
                    .commander()
                    .in_zone(Zone::Exile),
            )),
        ]));
        assert_ne!(
            describe_effect(&wrong_zone),
            "Put all commanders you own from the command zone and from your graveyard into your hand"
        );
    }

    #[test]
    fn sequential_damage_is_not_conjoined_by_adjacency() {
        let sequence = Effect::new(crate::effects::SequenceEffect::new(vec![
            Effect::deal_damage(Value::Fixed(2), ChooseSpec::target_creature()),
            Effect::deal_damage(
                Value::Fixed(2),
                ChooseSpec::PlayerOrPlaneswalker(PlayerFilter::Any),
            ),
        ]));
        assert_ne!(
            describe_effect(&sequence),
            "Deal 2 damage to target creature and 2 damage to player or planeswalker"
        );
    }

    #[test]
    fn coordinated_tap_then_next_untap_keeps_and_surface() {
        let damaged = TagKey::from("damaged");
        let sequence = Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            Effect::tap(ChooseSpec::Tagged(damaged.clone())),
            Effect::cant_until(
                crate::effect::Restriction::Untap(ObjectFilter::tagged(damaged)),
                Until::ControllersNextUntapStep,
            ),
        ]));

        assert_eq!(
            describe_effect(&sequence),
            "Tap that creature and it doesn't untap during its controller's next untap step"
        );
    }

    #[test]
    fn coordinated_target_pump_and_keyword_share_target_and_duration() {
        let pumped = TagKey::from("pumped_0");
        let pump = Effect::new(crate::effects::ApplyContinuousEffect::with_spec_runtime(
            ChooseSpec::target_creature(),
            crate::effects::continuous::RuntimeModification::ModifyPowerToughness {
                power: Value::Fixed(2),
                toughness: Value::Fixed(2),
            },
            Until::EndOfTurn,
        ))
        .tag(pumped.clone());
        let grant = Effect::new(crate::effects::ApplyContinuousEffect::with_spec(
            ChooseSpec::Tagged(pumped),
            crate::continuous::Modification::AddAbility(
                crate::static_abilities::StaticAbility::trample(),
            ),
            Until::EndOfTurn,
        ));
        let sequence = Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            pump, grant,
        ]));

        assert_eq!(
            describe_effect(&sequence),
            "Target creature gets +2/+2 and gains trample until end of turn"
        );
    }

    fn declared_target_grant_then_dynamic_pump(pump_target: &str) -> Vec<Effect> {
        let target_tag = TagKey::from("targeted_0");
        let mut creature = ObjectFilter::creature().controlled_by(PlayerFilter::You);
        creature.other = true;
        creature.set_explicit_card_type_noun(Some(CardType::Creature));
        let target = Effect::new(crate::effects::TargetOnlyEffect::new(ChooseSpec::target(
            ChooseSpec::Object(creature),
        )))
        .tag(target_tag.clone());
        let grant = Effect::new(crate::effects::ApplyContinuousEffect::with_spec(
            ChooseSpec::Tagged(target_tag),
            crate::continuous::Modification::AddAbility(
                crate::static_abilities::StaticAbility::trample(),
            ),
            Until::EndOfTurn,
        ))
        .tag("granted_0");
        let x = Value::PowerOf(Box::new(ChooseSpec::Source.with_surface_hint(
            ironsmith_core::ChooseSpecSurfaceHint::SourceReference(
                ironsmith_core::SourceReferenceSurface::ThisPermanentType(
                    "this creature".to_string(),
                ),
            ),
        )))
        .with_surface_hint(ValueSurfaceHint::WhereXIs);
        let pump = Effect::new(
            crate::effects::ApplyContinuousEffect::with_spec_runtime(
                ChooseSpec::Tagged(TagKey::from(pump_target)),
                crate::effects::continuous::RuntimeModification::ModifyPowerToughness {
                    power: x.clone(),
                    toughness: x,
                },
                Until::EndOfTurn,
            )
            .require_creature_target(),
        );
        vec![target, grant, pump]
    }

    #[test]
    fn declared_target_shared_by_grant_and_pump_keeps_subject_surface() {
        let effects = declared_target_grant_then_dynamic_pump("targeted_0");
        assert_eq!(
            describe_effect_list(&effects),
            "Another target creature you control gains trample and gets +X/+X until end of turn, where X is this creature's power"
        );

        let changed_tag = declared_target_grant_then_dynamic_pump("different_target");
        assert!(
            describe_shared_declared_target_grant_then_pt_pump(
                &changed_tag[0],
                &changed_tag[1],
                &changed_tag[2],
            )
            .is_none(),
            "independent target identities must not be merged"
        );
    }

    fn shared_target_trample_mana_value_pair(
        pump_target: ChooseSpec,
        grant_duration: Until,
        mana_value_tag: &str,
        where_x_surface: bool,
    ) -> Vec<Effect> {
        let target_tag = TagKey::from("targeted_0");
        let target = Effect::new(crate::effects::TargetOnlyEffect::new(
            ChooseSpec::target_creature(),
        ))
        .tag(target_tag.clone());
        let grant = Effect::new(crate::effects::ApplyContinuousEffect::with_spec(
            ChooseSpec::Tagged(target_tag),
            crate::continuous::Modification::AddAbility(
                crate::static_abilities::StaticAbility::trample(),
            ),
            grant_duration,
        ))
        .tag("granted_0");
        let power = Value::ManaValueOf(Box::new(ChooseSpec::Tagged(TagKey::from(mana_value_tag))));
        let power = if where_x_surface {
            power.with_surface_hint(ValueSurfaceHint::WhereXIs)
        } else {
            power
        };
        let pump = Effect::new(
            crate::effects::ApplyContinuousEffect::with_spec_runtime(
                pump_target,
                crate::effects::continuous::RuntimeModification::ModifyPowerToughness {
                    power,
                    toughness: Value::Fixed(0),
                },
                Until::EndOfTurn,
            )
            .require_creature_target(),
        )
        .tag("pumped_1");
        vec![target, grant, pump]
    }

    #[test]
    fn shared_target_trample_mana_value_pump_factors_target_and_eot_duration() {
        let effects = shared_target_trample_mana_value_pair(
            ChooseSpec::Tagged(TagKey::from("granted_0")),
            Until::EndOfTurn,
            "granted_0",
            true,
        );
        let expected = "Target creature gains trample and gets +X/+0 until end of turn, where X is that creature's mana value";

        assert_eq!(
            describe_shared_target_trample_mana_value_pump(&effects[0], &effects[1], &effects[2],)
                .as_deref(),
            Some(expected)
        );
        assert_eq!(describe_effect_list(&effects), expected);
        let expected_clause = lowercase_first(expected);
        assert_eq!(
            describe_effect_clause_list(&effects).as_deref(),
            Some(expected_clause.as_str())
        );
        assert_eq!(
            describe_effect(&Effect::new(crate::effects::SequenceEffect::coordinated(
                effects
            ))),
            expected
        );

        let direct_target_value = shared_target_trample_mana_value_pair(
            ChooseSpec::Tagged(TagKey::from("targeted_0")),
            Until::EndOfTurn,
            "targeted_0",
            false,
        );
        assert_eq!(
            describe_effect_list(&direct_target_value),
            expected,
            "a direct ManaValueOf still proves X when both consumers share the declared target"
        );
    }

    #[test]
    fn shared_target_trample_mana_value_pump_rejects_unproven_identity_or_duration() {
        let different_target = ChooseSpec::Tagged(TagKey::from("different_target"));
        let mismatched_target = shared_target_trample_mana_value_pair(
            different_target,
            Until::EndOfTurn,
            "granted_0",
            true,
        );
        let permanent_grant = shared_target_trample_mana_value_pair(
            ChooseSpec::Tagged(TagKey::from("granted_0")),
            Until::Forever,
            "granted_0",
            true,
        );
        let unrelated_basis = shared_target_trample_mana_value_pair(
            ChooseSpec::Tagged(TagKey::from("granted_0")),
            Until::EndOfTurn,
            "another_effect",
            true,
        );

        for effects in [mismatched_target, permanent_grant, unrelated_basis] {
            assert_eq!(
                describe_shared_target_trample_mana_value_pump(
                    &effects[0],
                    &effects[1],
                    &effects[2],
                ),
                None
            );
        }
    }

    #[test]
    fn coordinated_source_pump_and_damage_share_the_source_subject() {
        let pump = Effect::new(crate::effects::ApplyContinuousEffect::with_spec_runtime(
            ChooseSpec::Source,
            crate::effects::continuous::RuntimeModification::ModifyPowerToughness {
                power: Value::Fixed(1),
                toughness: Value::Fixed(0),
            },
            Until::EndOfTurn,
        ));
        let sequence = Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            pump,
            Effect::deal_damage(Value::Fixed(1), ChooseSpec::SourceController),
        ]));
        let expected = "This source gets +1/+0 until end of turn and deals 1 damage to you";

        let coordinated = sequence
            .downcast_ref::<crate::effects::SequenceEffect>()
            .expect("coordinated sequence");
        let continuous = structural_unwrap_render_wrappers(&coordinated.effects[0])
            .downcast_ref::<crate::effects::ApplyContinuousEffect>()
            .expect("continuous source modification");
        assert_eq!(continuous.target_spec.as_ref(), Some(&ChooseSpec::Source));
        let damage = structural_unwrap_render_wrappers(&coordinated.effects[1])
            .downcast_ref::<crate::effects::DealDamageEffect>()
            .expect("source damage");
        assert_eq!(damage.target, ChooseSpec::SourceController);
        assert_eq!(
            describe_coordinated_source_continuous_then_damage_controller(&coordinated.effects,)
                .as_deref(),
            Some(expected),
        );

        assert_eq!(describe_effect(&sequence), expected);
    }

    #[test]
    fn coordinated_named_possessive_base_pt_and_grant_stays_one_source_clause() {
        let source_surface = crate::target::SourceReferenceSurface::FullName(
            "Moon Girl and Devil Dinosaur".to_string(),
        );
        let base_pt = Effect::new(
            crate::effects::ApplyContinuousEffect::with_spec(
                ChooseSpec::Source,
                crate::continuous::Modification::SetPowerToughness {
                    power: Value::Fixed(6),
                    toughness: Value::Fixed(6),
                    sublayer: crate::continuous::PtSublayer::Setting,
                },
                Until::EndOfTurn,
            )
            .with_source_reference_surface(source_surface.clone()),
        );
        let trample = Effect::new(
            crate::effects::ApplyContinuousEffect::with_spec(
                ChooseSpec::Source,
                crate::continuous::Modification::AddAbility(
                    crate::static_abilities::StaticAbility::trample(),
                ),
                Until::EndOfTurn,
            )
            .with_source_reference_surface(source_surface),
        );
        let sequence = Effect::new(
            crate::effects::SequenceEffect::coordinated_with_leading_duration(vec![
                base_pt, trample,
            ]),
        );

        assert_eq!(
            describe_effect(&sequence),
            "Until end of turn, Moon Girl and Devil Dinosaur's base power and toughness become 6/6 and they gain trample"
        );

        let ordinary_coordinated = Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            Effect::new(crate::effects::ApplyContinuousEffect::with_spec(
                ChooseSpec::Source.with_surface_hint(
                    crate::target::ChooseSpecSurfaceHint::SourceReference(
                        crate::target::SourceReferenceSurface::FullName(
                            "Moon Girl and Devil Dinosaur".to_string(),
                        ),
                    ),
                ),
                crate::continuous::Modification::SetPowerToughness {
                    power: Value::Fixed(6),
                    toughness: Value::Fixed(6),
                    sublayer: crate::continuous::PtSublayer::Setting,
                },
                Until::EndOfTurn,
            )),
            Effect::new(
                crate::effects::ApplyContinuousEffect::with_spec(
                    ChooseSpec::Source,
                    crate::continuous::Modification::AddAbility(
                        crate::static_abilities::StaticAbility::trample(),
                    ),
                    Until::EndOfTurn,
                )
                .with_source_reference_surface(
                    crate::target::SourceReferenceSurface::ThisPermanentType("it".to_string()),
                ),
            ),
        ]));
        assert_eq!(
            describe_effect(&ordinary_coordinated),
            "Until end of turn, Moon Girl and Devil Dinosaur's base power and toughness become 6/6 and they gain trample"
        );
    }

    #[test]
    fn coordinated_target_identity_distinguishes_introductions_from_shared_chains() {
        let apply = |target| {
            Effect::new(crate::effects::ApplyContinuousEffect::with_spec(
                target,
                crate::continuous::Modification::AddAbility(
                    crate::static_abilities::StaticAbility::flying(),
                ),
                Until::EndOfTurn,
            ))
        };

        let first_target = apply(ChooseSpec::target_creature()).tag("first_target");
        let second_target = apply(ChooseSpec::target_creature()).tag("second_target");
        assert!(!coordinated_apply_targets_previous(
            &first_target,
            &second_target,
            coordinated_apply_continuous(&first_target).expect("first target apply"),
            coordinated_apply_continuous(&second_target).expect("second target apply"),
        ));

        let first_source = Effect::with_id(1, apply(ChooseSpec::Source).tag("first_source_result"));
        let second_source =
            Effect::with_id(2, apply(ChooseSpec::Source).tag("second_source_result"));
        assert!(coordinated_apply_targets_previous(
            &first_source,
            &second_source,
            coordinated_apply_continuous(&first_source).expect("first source apply"),
            coordinated_apply_continuous(&second_source).expect("second source apply"),
        ));

        let shared = TagKey::from("shared_target");
        let first_shared = apply(ChooseSpec::Tagged(shared.clone())).tag("first_shared_result");
        let second_shared = apply(ChooseSpec::Tagged(shared)).tag("second_shared_result");
        assert!(coordinated_apply_targets_previous(
            &first_shared,
            &second_shared,
            coordinated_apply_continuous(&first_shared).expect("first shared apply"),
            coordinated_apply_continuous(&second_shared).expect("second shared apply"),
        ));
    }

    #[test]
    fn coordinated_independent_pt_modifiers_keep_each_target_group() {
        let first_target = ChooseSpec::target(ChooseSpec::Object(
            ObjectFilter::creature().controlled_by(PlayerFilter::Opponent),
        ));
        let later_target = ChooseSpec::target_creature().with_count(ChoiceCount::up_to(1));
        let modifier = |target, amount, tag: &'static str| {
            Effect::new(crate::effects::ApplyContinuousEffect::with_spec_runtime(
                target,
                crate::effects::continuous::RuntimeModification::ModifyPowerToughness {
                    power: Value::Fixed(amount),
                    toughness: Value::Fixed(0),
                },
                Until::YourNextTurn,
            ))
            .tag(tag)
        };
        let sequence = Effect::new(
            crate::effects::SequenceEffect::coordinated_with_leading_duration(vec![
                modifier(first_target, -3, "first_target"),
                modifier(later_target.clone(), -2, "second_target"),
                modifier(later_target, -1, "third_target"),
            ]),
        );

        let rendered = describe_effect(&sequence);
        assert!(
            rendered.starts_with("Until your next turn, target creature an opponent controls"),
            "{rendered}"
        );
        assert!(rendered.contains("gets -3/-0"), "{rendered}");
        assert!(rendered.contains("gets -2/-0"), "{rendered}");
        assert!(rendered.contains("gets -1/-0"), "{rendered}");
        assert_eq!(rendered.matches("gets ").count(), 3, "{rendered}");
        assert_eq!(
            rendered
                .to_ascii_lowercase()
                .matches("until your next turn")
                .count(),
            1,
            "{rendered}"
        );
    }

    #[test]
    fn coordinated_animation_preserves_remove_and_grant_siblings() {
        let animated = TagKey::from("animated_0");
        let removed = TagKey::from("removed_1");
        let target = ChooseSpec::target(ChooseSpec::Object(ObjectFilter::creature().you_control()));
        let animation = Effect::new(
            crate::effects::ApplyContinuousEffect::with_spec(
                target.clone(),
                crate::continuous::Modification::SetCardTypes(vec![CardType::Creature]),
                Until::EndOfTurn,
            )
            .with_additional_modification(crate::continuous::Modification::SetPowerToughness {
                power: Value::Fixed(4),
                toughness: Value::Fixed(4),
                sublayer: crate::continuous::PtSublayer::Setting,
            })
            .with_additional_modification(crate::continuous::Modification::SetColors(
                crate::color::ColorSet::BLUE,
            ))
            .with_additional_modification(
                crate::continuous::Modification::RemoveAllSubtypesOfFamily(
                    crate::types::SubtypeFamily::Creature,
                ),
            )
            .with_additional_modification(crate::continuous::Modification::AddSubtypes(vec![
                Subtype::Dragon,
                Subtype::Illusion,
            ]))
            .with_animation_pt_surface(Some(
                ironsmith_core::AnimationPtSurface::ExplicitBasePowerToughness,
            ))
            .with_animation_duration_surface(Some(
                ironsmith_core::AnimationDurationSurface::Leading,
            )),
        )
        .tag(animated.clone());
        let remove = Effect::new(crate::effects::ApplyContinuousEffect::with_spec_runtime(
            target.clone(),
            crate::effects::continuous::RuntimeModification::RemoveAllAbilities,
            Until::EndOfTurn,
        ))
        .tag(removed.clone());
        let grant = Effect::new(crate::effects::ApplyContinuousEffect::with_spec(
            target,
            crate::continuous::Modification::AddAbility(
                crate::static_abilities::StaticAbility::flying(),
            ),
            Until::EndOfTurn,
        ));
        let sequence = Effect::new(
            crate::effects::SequenceEffect::coordinated_with_leading_duration(vec![
                animation, remove, grant,
            ]),
        );

        let rendered = describe_effect(&sequence);
        assert_eq!(
            rendered,
            "Until end of turn, target creature you control becomes a blue Dragon Illusion with base power and toughness 4/4, loses all abilities, and gains flying"
        );
    }

    #[test]
    fn coordinated_graveyard_returns_share_one_typed_route() {
        let returned = |subtype| {
            let target = ChooseSpec::target(ChooseSpec::Object(
                ObjectFilter::default()
                    .in_zone(Zone::Graveyard)
                    .owned_by(PlayerFilter::You)
                    .with_subtype(subtype),
            ))
            .with_count(ChoiceCount::up_to(1));
            Effect::new(crate::effects::ReturnFromGraveyardToHandEffect::new(
                target, false,
            ))
        };
        let sequence = Effect::new(crate::effects::SequenceEffect::coordinated(vec![
            returned(Subtype::Pirate),
            returned(Subtype::Vampire),
            returned(Subtype::Dinosaur),
        ]));
        let rendered = describe_effect(&sequence);
        assert!(rendered.starts_with("Return "), "{rendered}");
        assert!(rendered.contains(", and "), "{rendered}");
        assert_eq!(
            rendered
                .matches(" from your graveyard to your hand")
                .count(),
            1
        );
        assert!(!rendered.contains(". Return"), "{rendered}");
    }
}

fn declared_target_player_filter(
    target_only: &crate::effects::TargetOnlyEffect,
) -> Option<&PlayerFilter> {
    match target_only.target.base() {
        ChooseSpec::Player(filter) => Some(filter),
        _ => None,
    }
}

fn declared_target_player_surface(
    target_only: &crate::effects::TargetOnlyEffect,
) -> Option<String> {
    let declared = declared_target_player_filter(target_only)?;
    if target_only.target.is_target() {
        return Some(describe_choose_spec(&target_only.target));
    }
    if matches!(
        declared,
        PlayerFilter::Excluding { base, excluded }
            if matches!(base.as_ref(), PlayerFilter::Any)
                && matches!(excluded.as_ref(), PlayerFilter::You)
    ) {
        return Some("another target player".to_string());
    }
    Some(format!(
        "target {}",
        strip_leading_article(&describe_player_filter(declared))
    ))
}

fn player_reference_matches_declared_target(
    reference: &PlayerFilter,
    declared: &PlayerFilter,
) -> bool {
    match reference {
        PlayerFilter::Target(inner) | PlayerFilter::AliasedTarget(inner) => {
            player_reference_matches_declared_target(inner, declared)
        }
        _ => reference == declared,
    }
}

/// A synthetic target declaration and its source-control application are one
/// authored clause: "Target player ... gains control of it." Keep the exact
/// target filter instead of letting the application render only its anaphoric
/// player subject.
pub(super) fn describe_target_player_source_control_transfer(effects: &[Effect]) -> Option<String> {
    let [target_effect, control_effect] = effects else {
        return None;
    };
    let target_only = structural_unwrap_render_wrappers(target_effect)
        .downcast_ref::<crate::effects::TargetOnlyEffect>()?;
    let declared = declared_target_player_filter(target_only)?;
    if target_only.chooser.is_some() || !target_only.target.count().is_single() {
        return None;
    }

    let control = structural_unwrap_render_wrappers(control_effect)
        .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    let [crate::effects::continuous::RuntimeModification::ChangeControllerToPlayer(player)] =
        control.runtime_modifications.as_slice()
    else {
        return None;
    };
    if control.target != crate::continuous::EffectTarget::Source
        || control.until != Until::Forever
        || control.condition.is_some()
        || control.modification.is_some()
        || !control.additional_modifications.is_empty()
        || !control
            .target_spec
            .as_ref()
            .is_some_and(|spec| matches!(spec.base(), ChooseSpec::Source))
        || !player_reference_matches_declared_target(player, declared)
    {
        return None;
    }

    Some(format!(
        "{} gains control of it",
        capitalize_first(&describe_choose_spec(&target_only.target))
    ))
}

/// A permanent control transfer followed by untapping that same source has
/// the player as the grammatical subject of both coordinated verbs:
/// "that player gains control of this artifact and untaps it."
fn describe_source_control_transfer_then_untap(effects: &[Effect]) -> Option<String> {
    let [control_effect, untap_effect] = effects else {
        return None;
    };
    let control = structural_unwrap_render_wrappers(control_effect)
        .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    let untap = structural_unwrap_render_wrappers(untap_effect)
        .downcast_ref::<crate::effects::UntapEffect>()?;
    if control.target != crate::continuous::EffectTarget::Source
        || control.until != Until::Forever
        || control.condition.is_some()
        || control.modification.is_some()
        || !control.additional_modifications.is_empty()
        || !matches!(
            control.runtime_modifications.as_slice(),
            [crate::effects::continuous::RuntimeModification::ChangeControllerToPlayer(_)]
        )
        || !control
            .target_spec
            .as_ref()
            .is_some_and(|target| matches!(target.base(), ChooseSpec::Source))
        || !matches!(untap.target.base(), ChooseSpec::Source)
    {
        return None;
    }

    let control_text = describe_effect(control_effect);
    let control_text = control_text.trim().trim_end_matches('.');
    (!control_text.is_empty() && !control_text.contains(". "))
        .then(|| format!("{control_text} and untaps it"))
}

/// A target-only prelude followed by the two affected-player draw effects is
/// the executable form of "you and another target player each draw ...".
/// Render the declared target surface directly so its exclusion is not
/// weakened to the later alias "that player".
pub(super) fn describe_declared_target_joint_draw(effects: &[Effect]) -> Option<String> {
    let [target_effect, first_effect, second_effect] = effects else {
        return None;
    };
    let target_only = structural_unwrap_render_wrappers(target_effect)
        .downcast_ref::<crate::effects::TargetOnlyEffect>()?;
    let declared = declared_target_player_filter(target_only)?;
    if target_only.chooser.is_some() || !target_only.target.count().is_single() {
        return None;
    }
    let first = unwrap_basic_tag_wrappers(first_effect)
        .downcast_ref::<crate::effects::DrawCardsEffect>()?;
    let second = unwrap_basic_tag_wrappers(second_effect)
        .downcast_ref::<crate::effects::DrawCardsEffect>()?;
    if first.player != PlayerFilter::You
        || first.count != second.count
        || !player_reference_matches_declared_target(&second.player, declared)
    {
        return None;
    }

    Some(format!(
        "You and {} each draw {}",
        declared_target_player_surface(target_only)?,
        describe_card_count(&first.count)
    ))
}

/// Preserve a counted target-player declaration when lowering executes the
/// action through a `ForPlayersEffect`. If the counted objects are attached
/// to the same player excluded from the target set, the two structured
/// references share the oracle anaphor "that player".
pub(super) fn describe_declared_target_player_draw_fanout(effects: &[Effect]) -> Option<String> {
    let [target_effect, fanout_effect] = effects else {
        return None;
    };
    let target_only = structural_unwrap_render_wrappers(target_effect)
        .downcast_ref::<crate::effects::TargetOnlyEffect>()?;
    let declared = declared_target_player_filter(target_only)?;
    let count = target_only.target.count();
    if target_only.chooser.is_some() || count.is_single() {
        return None;
    }
    let PlayerFilter::Excluding { base, excluded } = declared else {
        return None;
    };
    if !matches!(base.as_ref(), PlayerFilter::Any) {
        return None;
    }

    let fanout = structural_unwrap_render_wrappers(fanout_effect)
        .downcast_ref::<crate::effects::ForPlayersEffect>()?;
    if fanout.starting_with_controller
        || fanout.stop_after_first_happened
        || !player_reference_matches_declared_target(&fanout.filter, declared)
    {
        return None;
    }
    let [draw_effect] = fanout.effects.as_slice() else {
        return None;
    };
    let draw =
        unwrap_basic_tag_wrappers(draw_effect).downcast_ref::<crate::effects::DrawCardsEffect>()?;
    if draw.player != PlayerFilter::IteratedPlayer {
        return None;
    }
    let Value::Count(attached_filter) = &draw.count else {
        return None;
    };
    if attached_filter.attached_to_object.is_some()
        || attached_filter.attached_to_player.as_ref() != Some(excluded.as_ref())
    {
        return None;
    }

    let mut unattached = attached_filter.clone();
    unattached.attached_to_player = None;
    unattached.zone = None;
    let counted = describe_count_filter_value_subject(&unattached);
    let target_surface = match (count.min, count.max) {
        (0, None) => "Any number of target players other than that player".to_string(),
        _ => describe_choose_spec(&target_only.target),
    };
    Some(format!(
        "{target_surface} each draw cards equal to the number of {counted} attached to that player"
    ))
}

/// "You and that player each <verb> ..." for adjacent same-payload effects
/// whose only difference is the affected player (you + a back-reference).
pub(in crate::compiled_text) fn describe_must_block_then_control_block_assignments(
    first: &Effect,
    second: &Effect,
) -> Option<String> {
    let must_block =
        unwrap_basic_tag_wrappers(first).downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    let control = unwrap_basic_tag_wrappers(second)
        .downcast_ref::<crate::effects::ControlCombatChoicesThisTurnEffect>()?;
    if control.attackers || !control.blockers || control.this_combat {
        return None;
    }
    let crate::continuous::EffectTarget::Filter(filter) = &must_block.target else {
        return None;
    };
    if !filter.card_types.contains(&CardType::Creature) {
        return None;
    }
    let (target, plural_target) = describe_apply_continuous_target(must_block);
    describe_attack_block_if_able_apply_continuous(must_block, &target)?;

    Some(format!(
        "{} {} this turn if able, and you choose how those creatures block",
        capitalize_first(&target),
        if plural_target { "block" } else { "blocks" },
    ))
}

/// One half of a "deals N damage to each A and each B" sentence: a damage
/// fanout over an object set or a player set, with an optional explicit
/// source.
enum DamageFanoutRecipients<'a> {
    Objects(&'a ObjectFilter),
    Players(&'a PlayerFilter),
}

fn damage_fanout_recipients_view(
    effect: &Effect,
) -> Option<(Option<&ChooseSpec>, &Value, DamageFanoutRecipients<'_>)> {
    let effect = unwrap_basic_tag_wrappers(effect);
    if let Some(with_source) = effect.downcast_ref::<crate::effects::ExecuteWithSourceEffect>() {
        let (inner_source, amount, recipients) = damage_fanout_recipients_view(&with_source.effect)?;
        if inner_source.is_some() {
            return None;
        }
        return Some((Some(&with_source.source), amount, recipients));
    }
    if let Some(each) = effect.downcast_ref::<crate::effects::DealDamageEachEffect>() {
        return Some((None, &each.amount, DamageFanoutRecipients::Objects(&each.filter)));
    }
    if let Some(damage) = effect.downcast_ref::<crate::effects::DealDamageEffect>()
        && let ChooseSpec::All(filter) = &damage.target
    {
        return Some((None, &damage.amount, DamageFanoutRecipients::Objects(filter)));
    }
    if let Some(for_each) = effect.downcast_ref::<crate::effects::ForEachObject>()
        && let [inner] = for_each.effects.as_slice()
        && let Some((source, amount)) =
            iterated_damage_view(inner, |target| matches!(target, ChooseSpec::Iterated))
    {
        return Some((source, amount, DamageFanoutRecipients::Objects(&for_each.filter)));
    }
    if let Some(for_players) = effect.downcast_ref::<crate::effects::ForPlayersEffect>()
        && let [inner] = for_players.effects.as_slice()
    {
        let (source, amount) = iterated_damage_view(inner, |target| {
            matches!(target, ChooseSpec::Player(PlayerFilter::IteratedPlayer))
        })?;
        return Some((source, amount, DamageFanoutRecipients::Players(&for_players.filter)));
    }
    None
}

fn iterated_damage_view(
    effect: &Effect,
    is_iterated: impl Fn(&ChooseSpec) -> bool,
) -> Option<(Option<&ChooseSpec>, &Value)> {
    let effect = unwrap_basic_tag_wrappers(effect);
    let (source, damage) = if let Some(with_source) =
        effect.downcast_ref::<crate::effects::ExecuteWithSourceEffect>()
    {
        (
            Some(&with_source.source),
            unwrap_basic_tag_wrappers(&with_source.effect)
                .downcast_ref::<crate::effects::DealDamageEffect>()?,
        )
    } else {
        (None, effect.downcast_ref::<crate::effects::DealDamageEffect>()?)
    };
    if !is_iterated(&damage.target) {
        return None;
    }
    Some((source, &damage.amount))
}

/// "it deals N damage to each creature and each player": two damage fanouts
/// with the same source and the same amount read as one damage sentence
/// with a joined recipient list. Creatures lead players, and players lead
/// any other permanent type, matching printed Oracle order.
fn describe_same_source_damage_fanout_pair(first: &Effect, second: &Effect) -> Option<String> {
    let (first_source, first_amount, first_recipients) = damage_fanout_recipients_view(first)?;
    let (second_source, second_amount, second_recipients) = damage_fanout_recipients_view(second)?;
    if first_source != second_source || first_amount.unhinted() != second_amount.unhinted() {
        return None;
    }
    let describe = |recipients: &DamageFanoutRecipients<'_>| -> Option<(u8, String)> {
        match recipients {
            DamageFanoutRecipients::Objects(filter) => {
                let rank = if filter.card_types == [CardType::Creature] { 0 } else { 2 };
                Some((rank, describe_each_damage_recipient(filter)?))
            }
            DamageFanoutRecipients::Players(PlayerFilter::Any) => Some((1, "each player".into())),
            DamageFanoutRecipients::Players(PlayerFilter::Opponent) => {
                Some((1, "each opponent".into()))
            }
            DamageFanoutRecipients::Players(_) => None,
        }
    };
    let (first_rank, first_text) = describe(&first_recipients)?;
    let (second_rank, second_text) = describe(&second_recipients)?;
    if first_rank == second_rank {
        return None;
    }
    let recipients = if first_rank < second_rank {
        format!("{first_text} and {second_text}")
    } else {
        format!("{second_text} and {first_text}")
    };
    let (amount_text, where_x) = describe_damage_amount_clause(first_amount);
    // Without an explicit source, use the subjectless imperative form like
    // the single damage effects do; the ability-level self-reference pass
    // supplies the subject ("it", "Omnath").
    let mut text = match first_source {
        Some(source) => format!(
            "{} deals {amount_text} to {recipients}",
            describe_choose_spec(source)
        ),
        None => format!("{} {amount_text} to {recipients}", crate::compiled_text::render_effects::deal_lead()),
    };
    if let Some(where_x) = where_x {
        text.push_str(&format!(", where X is {where_x}"));
    }
    Some(text)
}

/// "Destroy that creature and this creature": two plain untargeted destroy
/// actions read as one instruction over both objects.
pub(in crate::compiled_text) fn describe_destroy_object_pair(
    first: &Effect,
    second: &Effect,
) -> Option<String> {
    let first_destroy =
        unwrap_basic_tag_wrappers(first).downcast_ref::<crate::effects::DestroyEffect>()?;
    let second_destroy =
        unwrap_basic_tag_wrappers(second).downcast_ref::<crate::effects::DestroyEffect>()?;
    if first_destroy.spec.is_target() || second_destroy.spec.is_target() {
        return None;
    }
    let first_text = describe_effect(first);
    let second_text = describe_effect(second);
    let first_object = first_text.strip_prefix("Destroy ")?;
    let second_object = second_text.strip_prefix("Destroy ")?;
    if first_object.contains(". ") || second_object.contains(". ") {
        return None;
    }
    Some(format!("Destroy {first_object} and {second_object}"))
}

/// "this creature gets +X/+0 until end of turn and deals X damage to the
/// player or planeswalker it's attacking" (Myr Battlesphere): the source's
/// own power boost and the source's damage share one subject, and when both
/// read the same prior result, the damage names it as the pump's X.
fn describe_source_pump_then_damage_pair(first: &Effect, second: &Effect) -> Option<String> {
    let apply =
        unwrap_basic_tag_wrappers(first).downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    if apply.target != crate::continuous::EffectTarget::Source
        || apply.condition.is_some()
        || apply.modification.is_some()
        || !apply.additional_modifications.is_empty()
    {
        return None;
    }
    let [
        crate::effects::continuous::RuntimeModification::ModifyPowerToughness { power, .. },
    ] = apply.runtime_modifications.as_slice()
    else {
        return None;
    };
    // Both halves are single clauses: one power/toughness change of the
    // source, and one plain damage event with no excess-damage rider.
    let (source, damage) = damage_with_source_view(second)?;
    if source.is_some_and(|source| !matches!(source.base(), ChooseSpec::Source))
        || damage.excess_to_controller.is_some()
        || !matches!(power.unhinted(), Value::EffectValue(_))
        || power.unhinted() != damage.amount.unhinted()
    {
        return None;
    }
    let pump = describe_effect(first);
    let pump = pump.trim().trim_end_matches('.');
    let mut named = damage.clone();
    named.amount = Value::X;
    let damage_text = crate::compiled_text::render_effects::with_continuation_deal_lead(|| {
        describe_effect(&Effect::new(named))
    });
    let damage_text = damage_text.trim().trim_end_matches('.');
    Some(format!("{pump} and {damage_text}"))
}

pub(in crate::compiled_text) fn describe_joint_subject_pair(
    first: &Effect,
    second: &Effect,
) -> Option<String> {
    fn join_shared_where_x(first: &Effect, second: &Effect) -> Option<String> {
        let split = |rendered: String| {
            let rendered = rendered.trim().trim_end_matches('.').to_string();
            let (head, basis) = rendered.rsplit_once(", where X is ")?;
            Some((head.to_string(), basis.to_string()))
        };
        let (first_head, first_basis) = split(describe_effect(first))?;
        let (second_head, second_basis) = split(describe_clause_after(Some(first), second))?;
        if first_basis != second_basis {
            return None;
        }
        Some(format!(
            "{first_head} and {}, where X is {first_basis}",
            lowercase_first(&second_head)
        ))
    }

    fn joint_other_surface(player: &PlayerFilter) -> Option<&'static str> {
        match player {
            PlayerFilter::DamagedPlayer
            | PlayerFilter::TaggedPlayer(_)
            | PlayerFilter::ChosenPlayer
            | PlayerFilter::IteratedPlayer => Some("that player"),
            PlayerFilter::Target(inner) if **inner == PlayerFilter::Opponent => {
                Some("target opponent")
            }
            PlayerFilter::Target(inner) if **inner == PlayerFilter::Any => Some("target player"),
            PlayerFilter::Target(inner) | PlayerFilter::AliasedTarget(inner)
                if matches!(
                    inner.as_ref(),
                    PlayerFilter::Excluding { base, excluded }
                        if matches!(base.as_ref(), PlayerFilter::Any)
                            && matches!(excluded.as_ref(), PlayerFilter::You)
                ) =>
            {
                Some("another target player")
            }
            _ => None,
        }
    }

    fn joined_damage_text(amount: &Value, recipients: &str) -> String {
        let (amount_text, where_x) = describe_damage_amount_clause(amount);
        let mut text = format!(
            "{} deals {amount_text} to {recipients}",
            crate::compiled_text::render_effects::self_deals_subject("this")
        );
        if let Some(where_x) = where_x {
            text.push_str(&format!(", where X is {where_x}"));
        }
        text
    }

    if let Some(compact) = describe_must_block_then_control_block_assignments(first, second) {
        return Some(compact);
    }

    if let Some(compact) = describe_linked_same_source_damage_pair(first, second) {
        return Some(compact);
    }

    if let Some(compact) = describe_source_pump_then_damage_pair(first, second) {
        return Some(compact);
    }

    // A coordinated damage/life pair can share one authored dynamic amount
    // definition. Lowering keeps the damage tagged for runtime provenance,
    // but that wrapper must not force each action to repeat its own
    // `where X is ...` clause. Requiring the same typed amount and an
    // explicit controller life-gain subject keeps this compaction local to
    // the structurally proven shared-X sentence.
    if let Some(damage) = deal_damage_effect_view(first)
        && let Some(gain) =
            unwrap_basic_tag_wrappers(second).downcast_ref::<crate::effects::GainLifeEffect>()
        && matches!(gain.player.base(), ChooseSpec::Player(PlayerFilter::You))
        && damage.amount.unhinted() == gain.amount.unhinted()
        && let Some(compact) = join_shared_where_x(first, second)
    {
        return Some(compact);
    }

    if let Some(for_players) =
        unwrap_basic_tag_wrappers(first).downcast_ref::<crate::effects::ForPlayersEffect>()
        && for_players.filter == PlayerFilter::Opponent
        && !for_players.starting_with_controller
        && !for_players.stop_after_first_happened
        && let [inner] = for_players.effects.as_slice()
        && let Some(lose) =
            unwrap_basic_tag_wrappers(inner).downcast_ref::<crate::effects::LoseLifeEffect>()
        && matches!(
            lose.player,
            ChooseSpec::Player(PlayerFilter::IteratedPlayer)
        )
        && let Some(gain) =
            unwrap_basic_tag_wrappers(second).downcast_ref::<crate::effects::GainLifeEffect>()
        && matches!(gain.player, ChooseSpec::Player(PlayerFilter::You))
        && lose.amount.unhinted() == gain.amount.unhinted()
        && let Some(basis) = describe_where_x_basis(&lose.amount)
    {
        return Some(format!(
            "Each opponent loses X life and you gain X life, where X is {basis}"
        ));
    }

    if let Some(for_players) =
        unwrap_basic_tag_wrappers(first).downcast_ref::<crate::effects::ForPlayersEffect>()
        && for_players.filter == PlayerFilter::Opponent
        && !for_players.starting_with_controller
        && !for_players.stop_after_first_happened
        && let [inner] = for_players.effects.as_slice()
        && let Some(lose) =
            unwrap_basic_tag_wrappers(inner).downcast_ref::<crate::effects::LoseLifeEffect>()
        && matches!(
            lose.player,
            ChooseSpec::Player(PlayerFilter::IteratedPlayer)
        )
        && let Some(gain) =
            unwrap_basic_tag_wrappers(second).downcast_ref::<crate::effects::GainLifeEffect>()
        && matches!(gain.player, ChooseSpec::Player(PlayerFilter::You))
        && let Some(compact) = join_shared_where_x(first, second)
    {
        return Some(compact);
    }

    if let Some(_lose) =
        unwrap_basic_tag_wrappers(first).downcast_ref::<crate::effects::LoseLifeEffect>()
        && let Some(gain) =
            unwrap_basic_tag_wrappers(second).downcast_ref::<crate::effects::GainLifeEffect>()
        && matches!(gain.player, ChooseSpec::Player(PlayerFilter::You))
        && let Some(compact) = join_shared_where_x(first, second)
    {
        return Some(compact);
    }

    if let Some(lose) =
        unwrap_basic_tag_wrappers(first).downcast_ref::<crate::effects::LoseLifeEffect>()
        && let Some(create) =
            unwrap_basic_tag_wrappers(second).downcast_ref::<crate::effects::CreateTokenEffect>()
        && matches!(lose.player, ChooseSpec::Player(PlayerFilter::You))
        && create.controller == PlayerFilter::You
        && let Some(compact) = join_shared_where_x(first, second)
    {
        return Some(compact);
    }

    // Multiple actions can share one authored `where X is ...` definition.
    // Keep that definition once at the end of the coordinated sentence rather
    // than independently expanding it on both executable effects.
    if let Some(gain) =
        unwrap_basic_tag_wrappers(first).downcast_ref::<crate::effects::GainLifeEffect>()
        && matches!(gain.player.base(), ChooseSpec::Player(PlayerFilter::You))
        && let Some(put) =
            unwrap_basic_tag_wrappers(second).downcast_ref::<crate::effects::PutCountersEffect>()
        && gain.amount.unhinted() == put.amount.unhinted()
        && let Some(compact) = join_shared_where_x(first, second)
    {
        return Some(compact);
    }

    if let Some(first_gain) =
        unwrap_basic_tag_wrappers(first).downcast_ref::<crate::effects::GainLifeEffect>()
        && let Some(second_gain) =
            unwrap_basic_tag_wrappers(second).downcast_ref::<crate::effects::GainLifeEffect>()
        && first_gain.amount == second_gain.amount
        && matches!(&first_gain.player, ChooseSpec::Player(PlayerFilter::You))
        && let ChooseSpec::Player(second_player) = &second_gain.player
        && let Some(other) = joint_other_surface(second_player)
    {
        return Some(format!(
            "You and {other} each gain {}",
            describe_life_amount_phrase(&first_gain.amount)
        ));
    }

    if let Some(first_draw) =
        unwrap_basic_tag_wrappers(first).downcast_ref::<crate::effects::DrawCardsEffect>()
        && let Some(second_draw) =
            unwrap_basic_tag_wrappers(second).downcast_ref::<crate::effects::DrawCardsEffect>()
        && first_draw.count == second_draw.count
        && first_draw.player == PlayerFilter::You
        && let Some(other) = joint_other_surface(&second_draw.player)
    {
        return Some(format!(
            "You and {other} each draw {}",
            describe_card_count(&first_draw.count)
        ));
    }

    // "Target creature you control deals damage equal to its power to each
    // of two other target creatures" — tagged target prelude + execute-with-
    // source power damage compact to the oracle's single sentence.
    if let Some(first_tagged) = first.downcast_ref::<crate::effects::TaggedEffect>()
        && let Some(target_only) = first_tagged
            .effect
            .downcast_ref::<crate::effects::TargetOnlyEffect>()
        && let Some(second_exec) = unwrap_basic_tag_wrappers(second)
            .downcast_ref::<crate::effects::ExecuteWithSourceEffect>()
        && matches!(&second_exec.source, ChooseSpec::Tagged(tag) if *tag == first_tagged.tag)
        && let Some(damage) = second_exec
            .effect
            .downcast_ref::<crate::effects::DealDamageEffect>()
        && matches!(
            &damage.amount,
            Value::PowerOf(spec)
                if matches!(spec.as_ref(), ChooseSpec::Tagged(tag) if *tag == first_tagged.tag)
        )
    {
        let source_text = describe_choose_spec(&target_only.target);
        let raw_target = describe_choose_spec(&damage.target);
        let target_text = if let Some((count_word, rest)) = raw_target.split_once(" target other ")
        {
            format!("each of {count_word} other target {rest}")
        } else {
            raw_target
        };
        return Some(format!(
            "{} deals damage equal to its power to {target_text}",
            capitalize_first(&source_text)
        ));
    }

    if let Some(compact) = describe_same_source_damage_fanout_pair(first, second) {
        return Some(compact);
    }

    if let Some(compact) = describe_destroy_object_pair(first, second) {
        return Some(compact);
    }

    // "deals X damage to each creature and each player" — for-each-creature
    // damage followed by for-each-player damage with the same amount.
    if let Some(for_each) =
        unwrap_basic_tag_wrappers(first).downcast_ref::<crate::effects::ForEachObject>()
        && let [inner] = for_each.effects.as_slice()
        && let Some(first_damage) =
            unwrap_basic_tag_wrappers(inner).downcast_ref::<crate::effects::DealDamageEffect>()
        && matches!(first_damage.target, ChooseSpec::Iterated)
        && for_each.filter.card_types == [CardType::Creature]
        && for_each.filter.controller.is_none()
        && for_each.filter.subtypes.is_empty()
        && for_each.filter.tagged_constraints.is_empty()
        && let Some(for_players) =
            unwrap_basic_tag_wrappers(second).downcast_ref::<crate::effects::ForPlayersEffect>()
        && for_players.filter == PlayerFilter::Any
        && let [player_inner] = for_players.effects.as_slice()
        && let Some(second_damage) = unwrap_basic_tag_wrappers(player_inner)
            .downcast_ref::<crate::effects::DealDamageEffect>()
        && second_damage.amount == first_damage.amount
        && matches!(
            &second_damage.target,
            ChooseSpec::Player(PlayerFilter::IteratedPlayer)
        )
    {
        let creature_filter = describe_damage_fanout_filter(&for_each.filter)?;
        let recipients = format!("each {creature_filter} and each player");
        return Some(joined_damage_text(&first_damage.amount, &recipients));
    }

    // "deals X damage to each creature and each planeswalker" — same as
    // the creature/player compaction above, but both halves are object
    // fanouts.
    if let Some(for_each) =
        unwrap_basic_tag_wrappers(first).downcast_ref::<crate::effects::ForEachObject>()
        && let [inner] = for_each.effects.as_slice()
        && let Some(first_damage) =
            unwrap_basic_tag_wrappers(inner).downcast_ref::<crate::effects::DealDamageEffect>()
        && matches!(first_damage.target, ChooseSpec::Iterated)
        && for_each.filter.card_types == [CardType::Creature]
        && for_each.filter.controller.is_none()
        && for_each.filter.subtypes.is_empty()
        && for_each.filter.tagged_constraints.is_empty()
        && let Some(for_each_planeswalker) =
            unwrap_basic_tag_wrappers(second).downcast_ref::<crate::effects::ForEachObject>()
        && let [planeswalker_inner] = for_each_planeswalker.effects.as_slice()
        && let Some(second_damage) = unwrap_basic_tag_wrappers(planeswalker_inner)
            .downcast_ref::<crate::effects::DealDamageEffect>()
        && matches!(second_damage.target, ChooseSpec::Iterated)
        && second_damage.amount == first_damage.amount
        && for_each_planeswalker.filter.card_types == [CardType::Planeswalker]
        && for_each_planeswalker.filter.controller.is_none()
        && for_each_planeswalker.filter.subtypes.is_empty()
        && for_each_planeswalker.filter.tagged_constraints.is_empty()
    {
        let creature_filter = describe_damage_fanout_filter(&for_each.filter)?;
        let planeswalker_filter = describe_damage_fanout_filter(&for_each_planeswalker.filter)?;
        let recipients = format!("each {creature_filter} and each {planeswalker_filter}");
        return Some(joined_damage_text(&first_damage.amount, &recipients));
    }

    if let Some(first_create) =
        unwrap_basic_tag_wrappers(first).downcast_ref::<crate::effects::CreateTokenEffect>()
        && let Some(second_create) =
            unwrap_basic_tag_wrappers(second).downcast_ref::<crate::effects::CreateTokenEffect>()
        && first_create.count == second_create.count
        && first_create.controller == PlayerFilter::You
        && let Some(other) = joint_other_surface(&second_create.controller)
    {
        // Compare the rendered token descriptions (after the count word) so
        // instance-specific token ids don't break the pairing.
        let first_rendered = describe_effect(first);
        let first_body = first_rendered
            .trim()
            .trim_end_matches('.')
            .strip_prefix("Create ")?
            .to_string();
        let second_rendered = describe_effect(second);
        let second_lower = second_rendered.to_ascii_lowercase();
        let creates_idx = second_lower.find("creates ")?;
        let second_body = second_rendered[creates_idx + "creates ".len()..]
            .trim_end_matches('.')
            .to_string();
        let description_after_count = |body: &str| {
            body.split_once(' ')
                .map(|(_, rest)| rest.to_ascii_lowercase())
        };
        if description_after_count(&first_body)? == description_after_count(&second_body)? {
            return Some(format!("You and {other} each create {first_body}"));
        }
    }

    None
}

pub(in crate::compiled_text) fn describe_player_or_planeswalker_damage_then_controlled_creature_damage(
    first: &Effect,
    second: &Effect,
) -> Option<String> {
    let (first_source, first_damage) = coordinated_damage_view(first)?;
    let mut expected_filter = ObjectFilter::creature();
    expected_filter.controller = Some(PlayerFilter::TargetPlayerOrControllerOfTarget);
    // "+2: Angrath deals 1 damage to target opponent or planeswalker and each
    // creature that player or that planeswalker's controller controls": the
    // controlled-creature fanout lowers as one DealDamageEach.
    let first_target_text = describe_choose_spec(&first_damage.target);
    if matches!(
        first_target_text.as_str(),
        "target player or planeswalker" | "target opponent or planeswalker"
    ) && first_source.is_none_or(|source| matches!(source.unhinted(), ChooseSpec::Source))
        && let Some(each) = unwrap_basic_tag_wrappers(second)
            .downcast_ref::<crate::effects::DealDamageEachEffect>()
        && each.amount == first_damage.amount
        && {
            let mut normalized = each.filter.clone();
            normalized.union_surface = Default::default();
            normalized == expected_filter
        }
    {
        // "..., where X is twice the number of age counters on this
        // enchantment minus 2" (Heart of Bogardan): the shared amount's
        // definition closes the sentence once.
        let (amount_text, where_x) = describe_damage_amount_clause(&first_damage.amount);
        let where_x = where_x.map(|basis| format!(", where X is {basis}")).unwrap_or_default();
        return Some(format!(
            "{} {amount_text} to {first_target_text} and each creature that player or that planeswalker's controller controls{where_x}", crate::compiled_text::render_effects::deal_lead()
        ));
    }
    // "Cerebral Eruption deals damage equal to the revealed card's mana value
    // to that player and each creature that player controls": the declared
    // player and the fanout over that same player's creatures.
    if first_source.is_none()
        && let ChooseSpec::Player(PlayerFilter::AliasedTarget(declared)) =
            first_damage.target.unhinted()
        && let Some(each) = unwrap_basic_tag_wrappers(second)
            .downcast_ref::<crate::effects::DealDamageEachEffect>()
        && each.amount == first_damage.amount
        && {
            let mut expected = ObjectFilter::creature();
            expected.controller = Some(PlayerFilter::Target(declared.clone()));
            let mut normalized = each.filter.clone();
            normalized.union_surface = Default::default();
            normalized == expected
        }
        && let (amount_text, None) = describe_damage_amount_clause(&first_damage.amount)
    {
        return Some(format!(
            "{} {amount_text} to that player and each creature that player controls", crate::compiled_text::render_effects::deal_lead()
        ));
    }
    if first_target_text != "target player or planeswalker" {
        return None;
    }
    let (second_source, second_damage, second_recipient) = if let Some(for_each) =
        unwrap_basic_tag_wrappers(second).downcast_ref::<crate::effects::ForEachObject>()
    {
        if for_each.filter != expected_filter {
            return None;
        }
        let [inner] = for_each.effects.as_slice() else {
            return None;
        };
        let (source, damage) = coordinated_damage_view(inner)?;
        if !matches!(damage.target, ChooseSpec::Iterated) {
            return None;
        }
        (
            source,
            damage,
            "each creature that player or that planeswalker's controller controls",
        )
    } else {
        let (source, damage) = coordinated_damage_view(second)?;
        if !damage.target.is_target()
            || damage.target.count() != ChoiceCount::up_to(1)
            || damage.target.count_value().is_some()
        {
            return None;
        }
        let ChooseSpec::Object(filter) = damage.target.base() else {
            return None;
        };
        let mut normalized = filter.clone();
        normalized.union_surface = Default::default();
        normalized.source_surface = None;
        if normalized != expected_filter {
            return None;
        }
        (
            source,
            damage,
            "up to one target creature that player or that planeswalker's controller controls",
        )
    };
    if first_source.map(ChooseSpec::unhinted) != second_source.map(ChooseSpec::unhinted) {
        return None;
    }

    let (amount_text, where_x) = describe_damage_amount_clause(&first_damage.amount);
    let mut text = if second_damage.amount == first_damage.amount {
        if second_recipient.starts_with("up to one") {
            format!(
                "{} {amount_text} to target player or planeswalker and {amount_text} to {second_recipient}", crate::compiled_text::render_effects::deal_lead()
            )
        } else {
            format!("{} {amount_text} to target player or planeswalker and {second_recipient}", crate::compiled_text::render_effects::deal_lead())
        }
    } else {
        let (fanout_amount_text, fanout_where_x) =
            describe_damage_amount_clause(&second_damage.amount);
        if where_x.is_some() || fanout_where_x.is_some() {
            return None;
        }
        format!(
            "{} {amount_text} to target player or planeswalker and {fanout_amount_text} to {second_recipient}", crate::compiled_text::render_effects::deal_lead()
        )
    };
    if let Some(where_x) = where_x {
        text.push_str(&format!(", where X is {where_x}"));
    }
    Some(text)
}

/// Recombine an explicit player-owned object choice with the linked attach
/// action that consumes it. Lowering keeps these separate so the named player
/// actually makes the choice at runtime; Oracle expresses both operations as
/// one "that player attaches ... of their choice" clause.
pub(super) fn describe_player_chosen_attachment(effects: &[Effect]) -> Option<String> {
    let [choose_effect, attach_effect] = effects else {
        return None;
    };
    let choose = choose_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    let attach = attach_effect.downcast_ref::<crate::effects::AttachObjectsEffect>()?;
    if !choose.count.is_single()
        || choose.count_value.is_some()
        || choose.aggregate_constraint.is_some()
        || choose.is_search
        || choose.reveal
        || choose.count.is_random()
        || choose_primary_zone(choose) != Some(Zone::Battlefield)
        || !matches!(&attach.target, ChooseSpec::Tagged(tag) if tag == &choose.tag)
    {
        return None;
    }

    let actor = describe_player_filter(&choose.chooser);
    let verb = player_verb(&actor, "attach", "attaches");
    let object = describe_attach_objects_spec(&attach.objects);
    let selection = describe_choose_selection(choose);
    let possessive = describe_possessive_player_filter(&choose.chooser);
    Some(format!(
        "{} {verb} {object} to {selection} of {possessive} choice",
        capitalize_first(&actor)
    ))
}

pub(crate) fn describe_false_only_conditional(
    condition: &crate::effect::Condition,
    false_branch: &str,
) -> String {
    if let crate::effect::Condition::PlayerTaggedObjectMatches {
        player,
        tag,
        filter,
        mode,
    } = condition
        && *mode == crate::effect::TaggedObjectMatchMode::CurrentOrLastKnown
    {
        let verb = if tag.as_str().starts_with("discarded_") {
            Some("discard")
        } else if tag.as_str().starts_with("sacrificed_") {
            Some("sacrifice")
        } else if tag.as_str().starts_with("exiled_") {
            Some("exile")
        } else if tag.as_str().starts_with("destroyed_") {
            Some("destroy")
        } else {
            None
        };
        if let Some(verb) = verb {
            let object_text = if (tag.as_str().starts_with("discarded_")
                || tag.as_str().starts_with("exiled_")
                || tag.as_str().starts_with("revealed_"))
                && !filter.card_types.is_empty()
                && filter.zone.is_none()
                && filter.controller.is_none()
                && filter.owner.is_none()
                && filter.subtypes.is_empty()
                && filter.any_of.is_empty()
                && filter.tagged_constraints.is_empty()
            {
                let words = filter
                    .card_types
                    .iter()
                    .map(|card_type| describe_card_type_word_local(*card_type).to_string())
                    .collect::<Vec<_>>();
                with_indefinite_article(&format!("{} card", join_with_or(&words)))
            } else {
                let desc = filter.description();
                let stripped = strip_leading_article(&desc).to_ascii_lowercase();
                if (tag.as_str().starts_with("discarded_")
                    || tag.as_str().starts_with("exiled_")
                    || tag.as_str().starts_with("revealed_"))
                    && stripped == "land"
                {
                    "a land card".to_string()
                } else if (tag.as_str().starts_with("discarded_")
                    || tag.as_str().starts_with("exiled_")
                    || tag.as_str().starts_with("revealed_"))
                    && stripped == "creature"
                {
                    "a creature card".to_string()
                } else {
                    with_indefinite_article(&desc)
                }
            };
            return format!(
                "If {} didn't {} {} this way, {}",
                describe_player_filter(player),
                verb,
                object_text,
                false_branch
            );
        }
    }

    if matches!(condition, crate::effect::Condition::ThisSpellEscaped) {
        let branch = false_branch.trim().trim_end_matches('.');
        if branch.is_empty() {
            return "Unless it escaped".to_string();
        }
        return format!("{branch} unless it escaped");
    }

    format!(
        "Unless {}, {}",
        lowercase_first(&describe_condition(condition)),
        false_branch
    )
}

fn battlefield_move_verb_and_destination(
    move_to_zone: &crate::effects::MoveToZoneEffect,
) -> (&'static str, &'static str) {
    match move_to_zone.verb_surface {
        ironsmith_core::MoveToZoneVerbSurface::Put => ("put", "onto"),
        ironsmith_core::MoveToZoneVerbSurface::Canonical
        | ironsmith_core::MoveToZoneVerbSurface::Return => ("return", "to"),
    }
}

pub(crate) fn describe_exile_then_return(
    tagged: &crate::effects::TaggedEffect,
    move_back: &crate::effects::MoveToZoneEffect,
) -> Option<String> {
    if move_back.zone != Zone::Battlefield {
        return None;
    }
    let crate::target::ChooseSpec::Tagged(return_tag) = &move_back.target else {
        return None;
    };
    if return_tag != &tagged.tag {
        return None;
    }
    let exile_move = move_to_zone_surface_view(&tagged.effect)?;
    if exile_move.zone != Zone::Exile {
        return None;
    }
    let target_is_source = matches!(exile_move.target.unhinted(), ChooseSpec::Source);
    let target = if target_is_source {
        describe_source_motion_reference(&exile_move.target, "this permanent")
    } else {
        describe_choose_spec(&exile_move.target)
    };
    let return_object = match move_back.target_reference_surface {
        Some(ironsmith_core::SearchResultReferenceSurface::It) => "it",
        Some(ironsmith_core::SearchResultReferenceSurface::ThatCard) => "that card",
        Some(ironsmith_core::SearchResultReferenceSurface::Them) => "them",
        Some(ironsmith_core::SearchResultReferenceSurface::ThoseCards) => "those cards",
        Some(ironsmith_core::SearchResultReferenceSurface::TheCard) => "the card",
        Some(ironsmith_core::SearchResultReferenceSurface::TopCardOfExiledPile) => "that card",
        None if target_is_source => "it",
        None if choose_spec_allows_multiple(&exile_move.target) => "those cards",
        None => "that card",
    };
    let owner_control_suffix = if choose_spec_allows_multiple(&exile_move.target) {
        " under their owners' control"
    } else {
        " under its owner's control"
    };
    // "tapped and attacking" (The Neutrinos): the attacking entry state.
    let tapped_suffix = match (move_back.enters_tapped, move_back.enters_attacking) {
        (true, true) => " tapped and attacking",
        (false, true) => " attacking",
        (true, false) => " tapped",
        (false, false) => "",
    };
    let face_down_suffix = if move_back.enters_face_down {
        " face down"
    } else {
        ""
    };
    let transformed_suffix = if move_back.enters_transformed {
        " transformed"
    } else {
        ""
    };
    let controller_suffix = match move_back.battlefield_controller {
        crate::effects::BattlefieldController::Preserve => "",
        crate::effects::BattlefieldController::Owner => owner_control_suffix,
        crate::effects::BattlefieldController::You => " under your control",
    };
    // A fused entry counter ("with a +1/+1 counter on it") lowers onto the
    // return move; keep its authored surface.
    let counters_suffix = describe_entry_counters_suffix(&move_back.enters_with_counters);
    let (move_verb, destination) = battlefield_move_verb_and_destination(move_back);
    Some(format!(
        "Exile {target}, then {move_verb} {return_object} {destination} the battlefield{tapped_suffix}{face_down_suffix}{transformed_suffix}{controller_suffix}{counters_suffix}"
    ))
}

pub(super) fn describe_source_exile_then_return(first: &Effect, second: &Effect) -> Option<String> {
    let exile_move = move_to_zone_surface_view(unwrap_basic_tag_wrappers(first))?;
    let move_back =
        unwrap_basic_tag_wrappers(second).downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)?;
    if exile_move.zone != Zone::Exile || move_back.zone != Zone::Battlefield {
        return None;
    }
    if !matches!(exile_move.target.unhinted(), ChooseSpec::Source) {
        return None;
    }
    if !matches!(move_back.target.base(), ChooseSpec::Tagged(tag) if tag.as_str() == crate::tag::SOURCE_EXILED_TAG)
    {
        return None;
    }

    let target = describe_source_motion_reference(&exile_move.target, "this permanent");
    let return_object = if choose_spec_allows_multiple(&exile_move.target) {
        "them"
    } else {
        "it"
    };
    let owner_control_suffix = if choose_spec_allows_multiple(&exile_move.target) {
        " under their owners' control"
    } else {
        " under its owner's control"
    };
    // "tapped and attacking" (The Neutrinos): the attacking entry state.
    let tapped_suffix = match (move_back.enters_tapped, move_back.enters_attacking) {
        (true, true) => " tapped and attacking",
        (false, true) => " attacking",
        (true, false) => " tapped",
        (false, false) => "",
    };
    let face_down_suffix = if move_back.enters_face_down {
        " face down"
    } else {
        ""
    };
    let transformed_suffix = if move_back.enters_transformed {
        " transformed"
    } else {
        ""
    };
    let controller_suffix = match move_back.battlefield_controller {
        crate::effects::BattlefieldController::Preserve => "",
        crate::effects::BattlefieldController::Owner => owner_control_suffix,
        crate::effects::BattlefieldController::You => " under your control",
    };
    // A fused entry counter ("with a +1/+1 counter on it") lowers onto the
    // return move; keep its authored surface.
    let counters_suffix = describe_entry_counters_suffix(&move_back.enters_with_counters);
    let (move_verb, destination) = battlefield_move_verb_and_destination(move_back);
    Some(format!(
        "Exile {target}, then {move_verb} {return_object} {destination} the battlefield{tapped_suffix}{face_down_suffix}{transformed_suffix}{controller_suffix}{counters_suffix}"
    ))
}

pub(super) fn describe_source_motion_reference(spec: &ChooseSpec, named_fallback: &str) -> String {
    let Some(surface) = spec.source_reference_surface() else {
        return named_fallback.to_string();
    };
    match surface {
        crate::target::SourceReferenceSurface::ThisPermanentType(text)
            if text.eq_ignore_ascii_case("it") =>
        {
            text.clone()
        }
        crate::target::SourceReferenceSurface::ThisPermanentType(text)
            if matches!(
                text.to_ascii_lowercase().as_str(),
                "this"
                    | "it"
                    | "itself"
                    | "him"
                    | "himself"
                    | "her"
                    | "herself"
                    | "them"
                    | "themselves"
            ) =>
        {
            named_fallback.to_string()
        }
        crate::target::SourceReferenceSurface::ThisPermanentType(text) => text.clone(),
        // Authored name references ("exile Grist, then return it ...") keep
        // their surface; oracle-faithful motion clauses name the source.
        crate::target::SourceReferenceSurface::FullName(name)
        | crate::target::SourceReferenceSurface::ShortName(name) => name.clone(),
    }
}

pub(super) fn describe_exile_then_return_transformed_with_counter(
    exile_effect: &Effect,
    return_effect: &Effect,
    transform_effect: Option<&Effect>,
    put_counter_effect: &Effect,
) -> Option<String> {
    let exile_tag = wrapped_effect_tag(exile_effect);
    let exile_move = move_to_zone_surface_view(unwrap_basic_tag_wrappers(exile_effect))?;
    let move_back = unwrap_basic_tag_wrappers(return_effect)
        .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)?;
    let put_counter = unwrap_basic_tag_wrappers(put_counter_effect)
        .downcast_ref::<crate::effects::PutCountersEffect>()?;
    if move_back.zone != Zone::Battlefield
        || exile_move.zone != Zone::Exile
        || put_counter.distributed
        || put_counter.target_count.is_some()
    {
        return None;
    }
    let crate::target::ChooseSpec::Tagged(return_tag) = &move_back.target else {
        return None;
    };
    let exile_target_is_source = matches!(exile_move.target.unhinted(), ChooseSpec::Source);
    let returns_exiled_source =
        return_tag.as_str() == "__source_exiled__" && exile_target_is_source;
    let returns_wrapped_exile = return_tag.as_str().starts_with("exiled_")
        && exile_tag.is_some_and(|exile_tag| exile_tag == return_tag);
    if !returns_exiled_source && !returns_wrapped_exile {
        return None;
    }
    let transformed_target_matches = if let Some(transform_effect) = transform_effect {
        let transform = unwrap_basic_tag_wrappers(transform_effect)
            .downcast_ref::<crate::effects::TransformEffect>()?;
        matches!(&transform.target, ChooseSpec::Tagged(tag) if tag == return_tag)
    } else {
        move_back.enters_transformed
    };
    if !transformed_target_matches
        || !matches!(&put_counter.target, ChooseSpec::Tagged(tag) if tag == return_tag)
    {
        return None;
    }

    let target = if exile_target_is_source {
        describe_source_motion_reference(&exile_move.target, "it")
    } else {
        describe_choose_spec(&exile_move.target)
    };
    let return_object = if choose_spec_allows_multiple(&exile_move.target) {
        "them"
    } else {
        "it"
    };
    let owner_control_suffix = if choose_spec_allows_multiple(&exile_move.target) {
        " under their owners' control"
    } else {
        " under its owner's control"
    };
    let tapped_suffix = if move_back.enters_tapped {
        " tapped"
    } else {
        ""
    };
    let controller_suffix = match move_back.battlefield_controller {
        crate::effects::BattlefieldController::Preserve => "",
        crate::effects::BattlefieldController::Owner => owner_control_suffix,
        crate::effects::BattlefieldController::You => " under your control",
    };
    let counter_text = describe_put_counter_phrase(&put_counter.amount, put_counter.counter_type);
    // This legacy four-effect shape historically implied `put` when no
    // explicit verb surface was retained. Preserve that canonical fallback,
    // while still honoring an explicitly authored `return`.
    let (move_verb, destination) = match move_back.verb_surface {
        ironsmith_core::MoveToZoneVerbSurface::Return => ("return", "to"),
        ironsmith_core::MoveToZoneVerbSurface::Canonical
        | ironsmith_core::MoveToZoneVerbSurface::Put => ("put", "onto"),
    };
    Some(format!(
        "Exile {target}, then {move_verb} {return_object} {destination} the battlefield{tapped_suffix} transformed{controller_suffix} with {counter_text} on it"
    ))
}

pub(crate) fn describe_exile_return_then_transform(
    exile_effect: &Effect,
    return_effect: &Effect,
    transform_effect: &Effect,
) -> Option<String> {
    let exile_move = unwrap_basic_tag_wrappers(exile_effect)
        .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)?;
    let move_back = unwrap_basic_tag_wrappers(return_effect)
        .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)?;
    let transform = unwrap_basic_tag_wrappers(transform_effect)
        .downcast_ref::<crate::effects::TransformEffect>()?;
    if exile_move.zone != Zone::Exile || move_back.zone != Zone::Battlefield {
        return None;
    }
    let exile_target_is_source = matches!(exile_move.target.unhinted(), ChooseSpec::Source);
    let returns_exiled_source = exile_target_is_source
        && matches!(move_back.target.unhinted(), ChooseSpec::Tagged(tag) if tag.as_str() == "__source_exiled__")
        && move_back.target.unhinted() == transform.target.unhinted();
    let return_and_transform_source = matches!(move_back.target.unhinted(), ChooseSpec::Source)
        && matches!(transform.target.unhinted(), ChooseSpec::Source);
    let direct_same_target = exile_move.target.unhinted() == move_back.target.unhinted()
        && move_back.target.unhinted() == transform.target.unhinted();
    let source_name_exile = return_and_transform_source
        && is_plain_source_name_exile_filter(exile_move.target.unhinted());
    if !returns_exiled_source && !direct_same_target && !source_name_exile {
        return None;
    }

    let target = if return_and_transform_source || exile_target_is_source {
        let fallback = describe_choose_spec(&exile_move.target);
        describe_source_motion_reference(&exile_move.target, &fallback)
    } else {
        describe_choose_spec(&exile_move.target)
    };
    let return_object = if choose_spec_allows_multiple(&exile_move.target) {
        "them"
    } else {
        "it"
    };
    let owner_control_suffix = if choose_spec_allows_multiple(&exile_move.target) {
        " under their owners' control"
    } else {
        " under its owner's control"
    };
    // "Return it to the battlefield tapped and transformed".
    let tapped_suffix = if move_back.enters_tapped {
        " tapped and"
    } else {
        ""
    };
    let controller_suffix = match move_back.battlefield_controller {
        crate::effects::BattlefieldController::Preserve => "",
        crate::effects::BattlefieldController::Owner => owner_control_suffix,
        crate::effects::BattlefieldController::You => " under your control",
    };
    let (move_verb, destination) = battlefield_move_verb_and_destination(move_back);
    Some(format!(
        "Exile {target}, then {move_verb} {return_object} {destination} the battlefield{tapped_suffix} transformed{controller_suffix}"
    ))
}

pub(super) fn is_plain_source_name_exile_filter(spec: &ChooseSpec) -> bool {
    let ChooseSpec::Object(filter) = spec else {
        return false;
    };
    filter.zone == Some(Zone::Battlefield)
        && filter.controller.is_none()
        && filter.card_types.is_empty()
        && filter.all_card_types.is_empty()
        && filter.excluded_card_types.is_empty()
        && filter.subtypes.len() == 1
        && filter.name.is_none()
        && !filter.source
        && filter.any_of.is_empty()
}

pub(super) fn move_to_zone_for_transform_compaction(
    effect: &Effect,
) -> Option<(
    &crate::effects::MoveToZoneEffect,
    Option<&crate::tag::TagKey>,
)> {
    if let Some(move_to_zone) = effect.downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move) {
        return Some((move_to_zone, None));
    }
    if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
        let move_to_zone = tagged
            .effect
            .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)?;
        return Some((move_to_zone, Some(&tagged.tag)));
    }
    if let Some(with_id) = effect.downcast_ref::<crate::effects::WithIdEffect>() {
        return move_to_zone_for_transform_compaction(&with_id.effect);
    }
    None
}

pub(super) fn face_change_targets_returned_object(
    move_back: &crate::effects::MoveToZoneEffect,
    returned_tag: Option<&crate::tag::TagKey>,
    face_change_target: &ChooseSpec,
) -> bool {
    if let Some(returned_tag) = returned_tag
        && matches!(face_change_target, ChooseSpec::Tagged(face_change_tag) if face_change_tag == returned_tag)
    {
        return true;
    }
    move_back.target.unhinted() == face_change_target.unhinted()
}

pub(crate) fn describe_return_then_transform_or_convert(
    return_effect: &Effect,
    face_change_effect: &Effect,
) -> Option<String> {
    let (move_back, returned_tag) = move_to_zone_for_transform_compaction(return_effect)?;
    let (face_change_target, face_change_surface) = if let Some(transform) =
        face_change_effect.downcast_ref::<crate::effects::TransformEffect>()
    {
        (&transform.target, "transformed")
    } else if let Some(convert) = face_change_effect.downcast_ref::<crate::effects::ConvertEffect>()
    {
        (&convert.target, "converted")
    } else {
        return None;
    };
    if move_back.zone != Zone::Battlefield {
        return None;
    }
    if !face_change_targets_returned_object(move_back, returned_tag, face_change_target) {
        return None;
    }

    let return_object = if choose_spec_allows_multiple(&move_back.target) {
        "them"
    } else {
        "it"
    };
    let owner_control_suffix = if choose_spec_allows_multiple(&move_back.target) {
        " under their owners' control"
    } else {
        " under its owner's control"
    };
    let tapped_suffix = if move_back.enters_tapped {
        " tapped"
    } else {
        ""
    };
    let controller_suffix = match move_back.battlefield_controller {
        crate::effects::BattlefieldController::Preserve => "",
        crate::effects::BattlefieldController::Owner => owner_control_suffix,
        crate::effects::BattlefieldController::You => " under your control",
    };
    let (move_verb, destination) = battlefield_move_verb_and_destination(move_back);
    Some(format!(
        "{} {return_object} {destination} the battlefield{tapped_suffix} {face_change_surface}{controller_suffix}",
        capitalize_first(move_verb)
    ))
}

pub(crate) fn describe_reveal_top_then_if_put_into_hand(
    reveal_top: &crate::effects::RevealTopEffect,
    conditional: &crate::effects::ConditionalEffect,
) -> Option<String> {
    if !conditional.if_false.is_empty() || conditional.if_true.len() != 1 {
        return None;
    }
    let reveal_tag = reveal_top.tag.as_ref()?;
    let Condition::TaggedObjectMatches(cond_tag, filter) = &conditional.condition else {
        return None;
    };
    if cond_tag != reveal_tag {
        return None;
    }
    let move_to_zone = conditional.if_true[0].downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)?;
    if move_to_zone.zone != Zone::Hand {
        return None;
    }
    if !matches!(
        move_to_zone.target.base(),
        ChooseSpec::Tagged(tag) if tag == reveal_tag
    ) {
        return None;
    }

    let subject = describe_player_filter(&reveal_top.player);
    let is_you = subject == "you";
    let reveal_sentence = if is_you {
        "Reveal the top card of your library".to_string()
    } else {
        let mut reveal_subject = subject;
        if matches!(
            reveal_top.player,
            PlayerFilter::Defending | PlayerFilter::Attacking | PlayerFilter::DamagedPlayer
        ) && let Some(rest) = reveal_subject.strip_prefix("the ")
        {
            reveal_subject = rest.to_string();
        }
        let verb = player_verb(&reveal_subject, "reveal", "reveals");
        format!("{reveal_subject} {verb} the top card of their library")
    };

    // Match the common oracle pattern for "if it's a <type> card".
    let desc = filter.description();
    let stripped = strip_leading_article(&desc).trim().to_ascii_lowercase();
    let noun_phrase = if stripped.ends_with(" card") {
        stripped.clone()
    } else if matches!(
        stripped.as_str(),
        "land"
            | "creature"
            | "artifact"
            | "enchantment"
            | "planeswalker"
            | "battle"
            | "permanent"
            | "instant"
            | "sorcery"
    ) {
        format!("{stripped} card")
    } else {
        return None;
    };
    let condition_text = format!("it's {}", with_indefinite_article(&noun_phrase));

    let move_sentence = if is_you {
        "put it into your hand".to_string()
    } else {
        "that player puts it into their hand".to_string()
    };

    Some(format!(
        "{reveal_sentence}. If {condition_text}, {move_sentence}"
    ))
}

pub(super) fn move_to_zone_for_tag<'a>(
    effect: &'a Effect,
    tag: &crate::TagKey,
) -> Option<&'a crate::effects::MoveToZoneEffect> {
    if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
        return move_to_zone_for_tag(&tagged.effect, tag);
    }
    let move_to_zone = effect.downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)?;
    matches!(move_to_zone.target.base(), ChooseSpec::Tagged(target_tag) if target_tag == tag)
        .then_some(move_to_zone)
}

pub(super) fn describe_reveal_top_may_put_otherwise_hand(
    reveal_top: &crate::effects::RevealTopEffect,
    with_id: &crate::effects::WithIdEffect,
    if_effect: &crate::effects::IfEffect,
) -> Option<String> {
    if if_effect.condition != with_id.id
        || !matches!(if_effect.predicate, EffectPredicate::DidNotHappen)
        || !if_effect.else_.is_empty()
        || if_effect.then.len() != 1
    {
        return None;
    }

    let reveal_tag = reveal_top.tag.as_ref()?;
    let may = with_id.effect.downcast_ref::<crate::effects::MayEffect>()?;
    let [may_effect] = may.effects.as_slice() else {
        return None;
    };
    let conditional = may_effect.downcast_ref::<crate::effects::ConditionalEffect>()?;
    if !conditional.if_false.is_empty() || conditional.if_true.len() != 1 {
        return None;
    }
    let Condition::TaggedObjectMatches(cond_tag, _) = &conditional.condition else {
        return None;
    };
    if cond_tag != reveal_tag {
        return None;
    }

    let battlefield_move = move_to_zone_for_tag(&conditional.if_true[0], reveal_tag)?;
    if battlefield_move.zone != Zone::Battlefield || battlefield_move.to_top {
        return None;
    }
    let hand_move = move_to_zone_for_tag(&if_effect.then[0], reveal_tag)?;
    if hand_move.zone != Zone::Hand || hand_move.to_top {
        return None;
    }

    let revealer = describe_player_filter(&reveal_top.player);
    let revealer_is_you = revealer == "you";
    let reveal_sentence = if revealer_is_you {
        "Reveal the top card of your library".to_string()
    } else {
        let verb = player_verb(&revealer, "reveal", "reveals");
        format!("{revealer} {verb} the top card of their library")
    };

    let decider = may
        .decider
        .as_ref()
        .map(describe_player_filter)
        .unwrap_or_else(|| "you".to_string());
    let may_prefix = if decider == "you" {
        "You may".to_string()
    } else {
        format!("{decider} may")
    };

    let tapped_suffix = if battlefield_move.enters_tapped {
        " tapped"
    } else {
        ""
    };
    let owner_control_suffix = if choose_spec_allows_multiple(&battlefield_move.target) {
        " under their owners' control"
    } else {
        " under its owner's control"
    };
    let controller_suffix = match battlefield_move.battlefield_controller {
        crate::effects::BattlefieldController::Preserve => "",
        crate::effects::BattlefieldController::Owner => owner_control_suffix,
        crate::effects::BattlefieldController::You => " under your control",
    };
    let condition = lowercase_first(&describe_condition(&conditional.condition));

    let hand_clause = if revealer_is_you {
        "put that card into your hand".to_string()
    } else {
        format!("{revealer} puts that card into their hand")
    };

    Some(format!(
        "{reveal_sentence}. {may_prefix} put that card onto the battlefield{tapped_suffix}{controller_suffix} if {condition}. Otherwise, {hand_clause}"
    ))
}

pub(crate) fn describe_tagged_target_then_power_damage(
    tagged: &crate::effects::TaggedEffect,
    deal: &crate::effects::DealDamageEffect,
) -> Option<String> {
    let target_only = structural_unwrap_render_wrappers(&tagged.effect)
        .downcast_ref::<crate::effects::TargetOnlyEffect>()?;
    if target_only.explicit_declaration || target_only.chooser.is_some() {
        return None;
    }
    let Value::PowerOf(source_spec) = deal.amount.unhinted() else {
        return None;
    };
    let source_tag = match source_spec.unhinted() {
        ChooseSpec::Tagged(tag) => tag,
        _ => return None,
    };
    if source_tag.as_str() != tagged.tag.as_str() {
        return None;
    }

    if let ChooseSpec::Player(
        PlayerFilter::ControllerOf(controller_ref) | PlayerFilter::OwnerOf(controller_ref),
    ) = deal.target.base()
        && matches!(controller_ref, crate::filter::ObjectRef::Tagged(tag) if tag.as_str() == source_tag.as_str())
    {
        return None;
    }

    let source_text = describe_choose_spec(&target_only.target);
    if matches!(
        deal.target,
        ChooseSpec::Tagged(ref target_tag) if target_tag == source_tag
    ) {
        return Some(format!(
            "{source_text} deals damage to itself equal to its power"
        ));
    }

    let raw_target = describe_choose_spec(&deal.target);
    // Multi-target full damage reads "each of two other target creatures".
    let target_text = if let Some((count_word, rest)) = raw_target.split_once(" target other ") {
        format!("each of {count_word} other target {rest}")
    } else {
        raw_target
    };
    Some(format!(
        "{source_text} deals damage equal to its power to {target_text}"
    ))
}

pub(super) fn describe_execute_power_damage_from_tag(
    effect: &Effect,
    source_tag: &crate::TagKey,
) -> Option<crate::effects::DealDamageEffect> {
    let effect = structural_unwrap_render_wrappers(effect);
    let with_source = effect.downcast_ref::<crate::effects::ExecuteWithSourceEffect>()?;
    let ChooseSpec::Tagged(tag) = with_source.source.unhinted() else {
        return None;
    };
    if tag.as_str() != source_tag.as_str() {
        return None;
    }
    let mut deal = structural_unwrap_render_wrappers(&with_source.effect)
        .downcast_ref::<crate::effects::DealDamageEffect>()?
        .clone();
    let Value::PowerOf(power_source) = deal.amount.unhinted() else {
        return None;
    };
    match power_source.unhinted() {
        ChooseSpec::Source => {
            // ExecuteWithSource binds both the damage source and its power.
            deal.amount = Value::PowerOf(Box::new(ChooseSpec::Tagged(source_tag.clone())));
        }
        ChooseSpec::Tagged(power_tag) if power_tag.as_str() == source_tag.as_str() => {}
        _ => return None,
    }
    Some(deal)
}

/// "deals 2 damage to you for each Treasure you control": the grammar keeps
/// a trailing per-object multiplier as a `ForEach`-hinted count, either on
/// the whole amount or on the count scaled by the fixed per-object amount.
/// Returns the per-object damage and the singular basis.
pub(crate) fn describe_damage_for_each_amount(amount: &Value) -> Option<(i32, String)> {
    if amount.has_surface_hint(ValueSurfaceHint::EqualTo) {
        return None;
    }
    if amount.has_surface_hint(ValueSurfaceHint::ForEach) {
        return describe_for_each_multiplier_and_basis(amount);
    }
    let Value::Scaled(inner, multiplier) = amount.unhinted() else {
        return None;
    };
    if *multiplier <= 0 || !inner.has_surface_hint(ValueSurfaceHint::ForEach) {
        return None;
    }
    describe_for_each_multiplier_and_basis(
        &amount
            .unhinted()
            .clone()
            .with_surface_hint(ValueSurfaceHint::ForEach),
    )
}

pub(super) fn describe_damage_amount_clause(amount: &Value) -> (String, Option<String>) {
    if matches!(amount.unhinted(), Value::XTimes(2)) {
        return ("twice X damage".to_string(), None);
    }
    if let Some((amount_text, where_x)) = describe_damage_amount_with_revealed_count_where_x(amount)
    {
        return (amount_text, Some(where_x));
    }
    // "damage to the player equal to the number of cards they drew this
    // way" (Malignant Growth).
    if amount.has_surface_hint(ValueSurfaceHint::EqualTo)
        && amount.has_surface_hint(ValueSurfaceHint::CardsDrawnThisWay)
    {
        let drawer = match amount.unhinted() {
            Value::PriorEffectMetric { query, .. } | Value::PendingPriorEffectMetric(query) => {
                match query.player.as_ref() {
                    Some(PlayerFilter::You) => "you drew",
                    Some(_) => "they drew",
                    None => "drawn",
                }
            }
            _ => "drawn",
        };
        return (
            format!("damage equal to the number of cards {drawer} this way"),
            None,
        );
    }
    if value_prefers_equal_to(amount)
        || power_damage_prefers_equal_to(amount)
        || (!value_prefers_where_x(amount) && count_damage_prefers_equal_to(amount))
    {
        return (format!("damage equal to {}", describe_value(amount)), None);
    }
    if let Some(where_x) = describe_where_x_basis(amount) {
        return ("X damage".to_string(), Some(where_x));
    }
    if let Some(x) = paid_x_backref(amount) {
        return (format!("{x} damage"), None);
    }
    if is_effect_count_reference(amount, None) {
        return ("that much damage".to_string(), None);
    }
    // "deals twice that much damage" (Borborygmos and Fblthp).
    if let Value::Scaled(inner, 2) = amount.unhinted()
        && !inner.has_surface_hint(ValueSurfaceHint::WhereXIs)
        && matches!(inner.unhinted(), Value::EffectValue(_))
        && is_effect_count_reference(inner, None)
    {
        return ("twice that much damage".to_string(), None);
    }
    let desc = describe_value(amount);
    // A counting phrase reads as oracle's "damage equal to ..." tail, not as
    // an inline determiner.
    for prefix in ["the number of ", "the amount of ", "the total "] {
        if desc.starts_with(prefix) {
            return (format!("damage equal to {desc}"), None);
        }
    }
    (format!("{desc} damage"), None)
}

pub(super) fn describe_where_x_offset_value(value: &Value) -> Option<(String, String)> {
    let Value::Add(left, right) = value.unhinted() else {
        return None;
    };
    let (basis_value, offset) = match (left.as_ref(), right.as_ref()) {
        (Value::Fixed(offset), basis) | (basis, Value::Fixed(offset))
            if value_prefers_where_x(basis) =>
        {
            (basis, *offset)
        }
        _ => return None,
    };
    let basis = describe_where_x_basis(basis_value)?;
    let amount = if offset > 0 {
        format!("X plus {offset}")
    } else if offset < 0 {
        format!("X minus {}", -offset)
    } else {
        "X".to_string()
    };
    Some((amount, basis))
}

pub(super) fn choose_spec_filter_where_x_clause(spec: &ChooseSpec) -> Option<String> {
    fn comparison_value(comparison: &Option<crate::filter::Comparison>) -> Option<&Value> {
        let value = match comparison.as_ref()? {
            crate::filter::Comparison::EqualExpr(value)
            | crate::filter::Comparison::NotEqualExpr(value)
            | crate::filter::Comparison::LessThanExpr(value)
            | crate::filter::Comparison::LessThanOrEqualExpr(value)
            | crate::filter::Comparison::GreaterThanExpr(value)
            | crate::filter::Comparison::GreaterThanOrEqualExpr(value) => value,
            _ => return None,
        };
        // "power greater than target creature's power" names the inline
        // target directly; there is no X to define.
        let inline_target = matches!(
            value.unhinted(),
            Value::PowerOf(spec) | Value::ToughnessOf(spec) | Value::ManaValueOf(spec)
                if spec.is_target()
        );
        (!inline_target
            && !value.has_surface_hint(ironsmith_core::ValueSurfaceHint::ExplicitComparison))
        .then_some(value)
    }

    fn filter_basis(filter: &ObjectFilter) -> Option<String> {
        [&filter.power, &filter.toughness, &filter.mana_value]
            .into_iter()
            .filter_map(comparison_value)
            .find_map(describe_where_x_basis)
            .or_else(|| {
                // "with total mana value X or less, where X is the result"
                // (Ancient Brass Dragon): the target set's aggregate bound.
                let constraint = filter.target_set_aggregate_constraint.as_deref()?;
                let bound = constraint.minimum.as_ref().unwrap_or(&constraint.maximum);
                bound
                    .has_surface_hint(ironsmith_core::ValueSurfaceHint::WhereXIs)
                    .then(|| describe_where_x_basis(bound))
                    .flatten()
            })
            .or_else(|| filter.any_of.iter().find_map(filter_basis))
    }

    let filter = match spec.unhinted() {
        ChooseSpec::Object(filter) | ChooseSpec::All(filter) => filter,
        ChooseSpec::Target(inner)
        | ChooseSpec::WithCount(inner, _)
        | ChooseSpec::WithCountValue(inner, _, _) => {
            return choose_spec_filter_where_x_clause(inner);
        }
        _ => return None,
    };
    filter_basis(filter).map(|basis| format!(", where X is {basis}"))
}

/// A damage recipient that is the player already chosen as a target (a
/// player spec over `PlayerFilter::Target`, not a targeting spec of its own).
pub(in crate::compiled_text) fn damage_target_refers_to_chosen_target_player(
    target: &ChooseSpec,
) -> bool {
    matches!(
        target.unhinted(),
        ChooseSpec::Player(PlayerFilter::Target(inner)) if matches!(inner.as_ref(), PlayerFilter::Any)
    )
}

/// "deals damage to <recipient> equal to <amount>": the recipient leads an
/// amount that may itself introduce the target player ("equal to the number
/// of cards in target player's hand", Tibalt, the Fiend-Blooded), so a
/// recipient naming that target player reads as the target, not as a
/// back-reference to it.
pub(in crate::compiled_text) fn describe_deal_damage_equal_to(
    target: &ChooseSpec,
    amount: &str,
) -> String {
    let recipient = if damage_target_refers_to_chosen_target_player(target) {
        describe_choose_spec(target)
    } else {
        describe_damage_target(target)
    };
    format!("{} damage to {recipient} equal to {amount}", crate::compiled_text::render_effects::deal_lead())
}

pub(in crate::compiled_text) fn describe_damage_target(target: &ChooseSpec) -> String {
    if let Some(phrase) = crate::compiled_text::named_reference_phrase(target) {
        return phrase;
    }
    // The kicker-scaled target set is announced by its own "Choose any
    // target, then choose another target for each time this spell was
    // kicked" declaration; the damage then refers back to that set.
    if let ChooseSpec::WithCountValue(_, _, count) = target.unhinted()
        && is_one_plus_kick_count(count)
    {
        return "each of them".to_string();
    }
    if let Some(text) = describe_counted_any_damage_target(target) {
        return text;
    }
    // "deals 3 damage to that player" (Thought Hemorrhage): a player spec
    // naming the already chosen target player refers back to it; only a
    // targeting spec announces a new "target player".
    if damage_target_refers_to_chosen_target_player(target) {
        return "that player".to_string();
    }
    if let ChooseSpec::Object(filter) = target.unhinted()
        && filter.set_quantifier_surface() == Some(ironsmith_core::SetQuantifierSurface::Each)
    {
        let mut singular = filter.clone();
        singular.set_set_quantifier_surface(None);
        let described = describe_choose_spec(&ChooseSpec::Object(singular));
        if let Some(noun) = described.strip_prefix("another ") {
            return format!("each other {noun}");
        }
        return format!("each {}", strip_leading_article(described.trim()).trim());
    }
    if let ChooseSpec::ObjectOrPlayer(filter, PlayerFilter::DamagedPlayer) = target.unhinted() {
        let mut expected = ObjectFilter::permanent();
        expected
            .tagged_constraints
            .push(crate::filter::TaggedObjectConstraint {
                tag: crate::TagKey::from("damaged"),
                relation: crate::filter::TaggedOpbjectRelation::IsTaggedObject,
            });
        let expected_explicit = ObjectFilter::permanent_card()
            .in_zone(Zone::Battlefield)
            .match_tagged(
                crate::TagKey::from("damaged"),
                crate::filter::TaggedOpbjectRelation::IsTaggedObject,
            );
        if filter == &expected || filter == &expected_explicit {
            return "that permanent or player".to_string();
        }
    }
    if let ChooseSpec::Player(PlayerFilter::ControllerOf(reference)) = target.base() {
        return match reference {
            crate::target::ObjectRef::Tagged(tag) if tag.as_str().starts_with("damaged_") => {
                match ironsmith_core::filter_model::tagged_object_noun(tag.as_str()) {
                    Some(noun) => format!("that {noun}'s controller"),
                    None => "that permanent's controller".to_string(),
                }
            }
            crate::target::ObjectRef::Tagged(tag)
                if tag.as_str() == "triggering"
                    || tag.as_str().starts_with("targeted_")
                    || tag.as_str() == "__it__" =>
            {
                "that creature's controller".to_string()
            }
            crate::target::ObjectRef::Target => "that permanent's controller".to_string(),
            // "Detonate deals X damage to that artifact's controller": the
            // tag names a single declared target, whose noun it keeps.
            crate::target::ObjectRef::Tagged(tag)
                if declared_tag_is_single_target(tag.as_str())
                    // An untyped permanent target (Word of Blasting's Wall)
                    // has no noun of its own to keep.
                    && declared_tag_target_subject(tag.as_str()).as_deref()
                        != Some("That permanent") =>
            {
                let subject = declared_tag_target_subject(tag.as_str()).unwrap_or_default();
                format!("{}'s controller", lowercase_first(&subject))
            }
            _ => match crate::compiled_text::normalize_common::triggering_stack_object_noun() {
                Some(noun) => format!("that {noun}'s controller"),
                None => "that object's controller".to_string(),
            },
        };
    }
    if let ChooseSpec::Player(PlayerFilter::OwnerOf(reference)) = target.base() {
        return match reference {
            crate::target::ObjectRef::Tagged(tag) if tag.as_str().starts_with("damaged_") => {
                "that permanent's owner".to_string()
            }
            crate::target::ObjectRef::Tagged(tag)
                if tag.as_str() == "triggering"
                    || tag.as_str().starts_with("targeted_")
                    || tag.as_str() == "__it__" =>
            {
                "that creature's owner".to_string()
            }
            crate::target::ObjectRef::Target => "that permanent's owner".to_string(),
            _ => "that object's owner".to_string(),
        };
    }
    // Oracle quantifies a damage fanout with "each", never "all".
    if let ChooseSpec::All(filter) = target.unhinted()
        && let Some(each) = describe_each_damage_recipient(filter)
    {
        return each;
    }
    describe_choose_spec(target)
}

/// "each <object>" for a damage fanout, when the singular fanout surface
/// keeps the whole recipient domain (it must not drop a controller relation).
pub(in crate::compiled_text) fn describe_each_damage_recipient(
    filter: &ObjectFilter,
) -> Option<String> {
    let each = describe_damage_fanout_filter(filter)?;
    if filter.controller.is_some() && !each.contains(" control") {
        return None;
    }
    Some(format!("each {each}"))
}

pub(super) fn describe_counted_any_damage_target(target: &ChooseSpec) -> Option<String> {
    // "each of up to X targets, where X is the number of times he was
    // kicked" (Batroc the Leaper): the counted value carries its where-X
    // definition.
    if let ChooseSpec::WithCountValue(inner, count, count_value) = target.unhinted()
        && matches!(inner.unhinted(), ChooseSpec::AnyTarget)
        && !count.random
        && count.is_up_to_dynamic_x()
        && count_value.has_surface_hint(ValueSurfaceHint::WhereXIs)
    {
        let basis = match count_value.unhinted() {
            Value::KickCount => "the number of times it was kicked".to_string(),
            other => describe_value(other),
        };
        return Some(format!("each of up to X targets, where X is {basis}"));
    }
    let ChooseSpec::WithCount(inner, count) = target.unhinted() else {
        return None;
    };
    if !matches!(inner.unhinted(), ChooseSpec::AnyTarget) || count.random {
        return None;
    }
    if count.is_up_to_dynamic_x() {
        return Some("each of up to X targets".to_string());
    }
    if count.is_dynamic_x() {
        return Some("each of X targets".to_string());
    }

    match (count.min, count.max) {
        (0, Some(1)) => Some("up to one target".to_string()),
        (0, Some(max)) if max > 1 => {
            let count_text = number_word(max as i32).unwrap_or_else(|| max.to_string());
            Some(format!("each of up to {count_text} targets"))
        }
        (min, Some(max)) if min == max && max > 1 => {
            let count_text = number_word(max as i32).unwrap_or_else(|| max.to_string());
            Some(format!("each of {count_text} targets"))
        }
        (1, Some(2)) => Some("each of one or two targets".to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod quantified_damage_target_tests {
    use super::*;

    #[test]
    fn each_other_surface_is_not_collapsed_to_another_object() {
        let mut filter = ObjectFilter::creature().in_zone(Zone::Battlefield);
        filter.other = true;
        filter.set_set_quantifier_surface(Some(ironsmith_core::SetQuantifierSurface::Each));
        assert_eq!(
            describe_damage_target(&ChooseSpec::Object(filter)),
            "each other creature"
        );
    }

    #[test]
    fn ordinary_other_target_keeps_singular_surface() {
        let mut filter = ObjectFilter::creature().in_zone(Zone::Battlefield);
        filter.other = true;
        assert_eq!(
            describe_damage_target(&ChooseSpec::Object(filter)),
            "another creature"
        );
    }
}

pub(super) fn count_damage_prefers_equal_to(amount: &Value) -> bool {
    match amount.unhinted() {
        Value::Count(_) | Value::CountScaled(_, _) | Value::ManaSymbolsInManaCostOf { .. } => true,
        Value::CountersOnSource(_) | Value::CountersOn(_, _) => true,
        Value::Scaled(inner, _) => count_damage_prefers_equal_to(inner),
        _ => false,
    }
}

pub(super) fn power_damage_prefers_equal_to(amount: &Value) -> bool {
    match amount.unhinted() {
        Value::SourcePower | Value::SourceToughness | Value::PowerOf(_) | Value::ToughnessOf(_) => {
            true
        }
        Value::Scaled(inner, _)
        | Value::DividedRoundedDown(inner, _)
        | Value::HalfRoundedDown(inner) => power_damage_prefers_equal_to(inner),
        Value::Add(left, right) => {
            power_damage_prefers_equal_to(left) || power_damage_prefers_equal_to(right)
        }
        _ => false,
    }
}

pub(super) fn describe_counter_count_with_where_x(
    value: &Value,
    counter_type: CounterType,
) -> Option<(String, String)> {
    if !value_prefers_where_x(value) {
        return None;
    }
    let where_x = describe_where_x_basis(value)?;
    Some((
        format!("X {} counters", describe_counter_type(counter_type)),
        where_x,
    ))
}

pub(crate) fn describe_target_power_damage_to_other_and_self(
    target_effect: &Effect,
    other_damage_effect: &Effect,
    self_damage_effect: &Effect,
) -> Option<String> {
    let target_tag = wrapped_effect_tag(target_effect)?;
    let target_only = structural_unwrap_render_wrappers(target_effect)
        .downcast_ref::<crate::effects::TargetOnlyEffect>()?;
    let other_damage = describe_execute_power_damage_from_tag(other_damage_effect, target_tag)?;
    let self_damage = describe_execute_power_damage_from_tag(self_damage_effect, target_tag)?;
    if !matches!(other_damage.target, ChooseSpec::AnyOtherTarget) {
        return None;
    }
    if !matches!(
        self_damage.target,
        ChooseSpec::Tagged(ref found_tag) if found_tag.as_str() == target_tag.as_str()
    ) {
        return None;
    }

    let subject = capitalize_first(&describe_choose_spec(&target_only.target));
    let verb = if choose_spec_is_plural(&target_only.target) {
        "deal"
    } else {
        "deals"
    };
    Some(format!(
        "{subject} {verb} X damage to {} and X damage to itself, where X is its power",
        describe_choose_spec(&other_damage.target)
    ))
}

pub(crate) fn describe_reciprocal_power_damage(effects: &[Effect]) -> Option<String> {
    let [first, capture, declaration, second] = effects else {
        return None;
    };
    let (Some(first_source), first_damage) = damage_with_source_view(first)? else {
        return None;
    };
    let (Some(second_source), second_damage) = damage_with_source_view(second)? else {
        return None;
    };
    let declared_tag = wrapped_effect_tag(declaration)?;
    let declaration = structural_unwrap_render_wrappers(declaration)
        .downcast_ref::<crate::effects::TargetOnlyEffect>()?;
    let capture = structural_unwrap_render_wrappers(capture)
        .downcast_ref::<crate::effects::TagMatchingObjectsEffect>()?;
    if !matches!(declaration.target.base(), ChooseSpec::Object(filter) if filter.card_types == [CardType::Creature])
        || capture.filter != ObjectFilter::source()
        || declaration.target != first_damage.target
        || !matches!(second_source.base(), ChooseSpec::Tagged(tag) if tag == declared_tag)
        || !matches!(second_damage.target.base(), ChooseSpec::Tagged(tag) if tag == &capture.tag)
        || first_damage.unpreventable
        || second_damage.unpreventable
        || first_damage.source_is_combat
        || second_damage.source_is_combat
    {
        return None;
    }
    fn own_power(value: &Value, source: &ChooseSpec) -> bool {
        matches!(value.unhinted(), Value::PowerOf(spec) if spec.base() == source.base() || matches!(spec.base(), ChooseSpec::Source))
    }
    if !own_power(&first_damage.amount, first_source)
        || !own_power(&second_damage.amount, second_source)
    {
        return None;
    }
    let subject = match first_source.base() {
        ChooseSpec::Source => "This permanent".to_string(),
        ChooseSpec::Tagged(tag) if tag.as_str() == "triggering" => "It".to_string(),
        _ => return None,
    };
    Some(format!(
        "{subject} deals damage equal to its power to {} and that creature deals damage equal to its power to this permanent",
        describe_choose_spec(&first_damage.target)
    ))
}

pub(crate) fn cleanup_decompiled_text(text: &str) -> String {
    let mut out = text.to_string();
    fn combine_until_end_choice_grant(text: &str, marker: &str) -> Option<String> {
        let (head, tail) = text.split_once(marker)?;
        if !head.contains(" gets ") {
            return None;
        }
        let choice = tail.strip_suffix(" until end of turn")?;
        Some(format!(
            "{head} and gains your choice of {choice} until end of turn"
        ))
    }

    for marker in [
        " until end of turn. it gains your choice of ",
        " until end of turn. this creature gains your choice of ",
        " until end of turn. This creature gains your choice of ",
    ] {
        if let Some(combined) = combine_until_end_choice_grant(&out, marker) {
            out = combined;
        }
    }

    for (from, to) in [
        (
            "votes are revealed, for each vote",
            "votes are revealed. For each vote",
        ),
        (", then for each vote", ". For each vote"),
        ("you gets", "you get"),
        ("you puts", "you put"),
        ("same name as that cards", "same name as that card"),
        ("a artifact", "an artifact"),
        ("a Assassin", "an Assassin"),
        ("a another", "another"),
        ("a enchantment", "an enchantment"),
        ("a untapped", "an untapped"),
        ("a opponent", "an opponent"),
        (" ors ", " or "),
        ("creature are", "creatures are"),
        ("creatures that shares ", "creatures that share "),
        ("Creatures that shares ", "Creatures that share "),
        ("Creatures token", "Creature tokens"),
        ("creatures token", "creature tokens"),
        ("that many color plus one", "that many colors plus one"),
        ("target any target", "any target"),
        (" to any while ", " to any target while "),
        (" to any until ", " to any target until "),
        (" to any.", " to any target."),
        (" to any,", " to any target,"),
    ] {
        if from.starts_with("a ") {
            out = crate::compiled_text::surface_helpers::replace_standalone_phrase(&out, from, to);
        } else {
            while out.contains(from) {
                out = out.replace(from, to);
            }
        }
    }
    out
}

pub(crate) fn describe_inline_ability(ability: &Ability) -> String {
    describe_inline_ability_with_self_subject(ability, "this creature")
}

pub(crate) fn describe_inline_ability_with_self_subject(
    ability: &Ability,
    self_subject: &str,
) -> String {
    // A granted ability's self-references name its recipient, never the
    // card granting it.
    let _granted_self = ironsmith_core::filter_model::SourceSelfReferenceScope::suspend_card_name();
    if let Some(keyword) = describe_keyword_ability(ability) {
        return keyword;
    }
    match &ability.kind {
        AbilityKind::Static(static_ability) => {
            describe_static_ability_with_subject(static_ability, self_subject)
        }
        AbilityKind::Triggered(triggered) => {
            describe_triggered_inline_ability(triggered, self_subject)
        }
        AbilityKind::Activated(activated) if activated.is_mana_ability() => {
            let mut line = String::new();
            let cost_text = describe_total_cost(&activated.mana_cost);
            if !cost_text.is_empty() {
                line.push_str(&cost_text);
            }
            let mut payload = String::new();
            let mana_symbols = activated.mana_symbols();
            if !mana_symbols.is_empty() {
                payload.push_str("Add ");
                payload.push_str(
                    &mana_symbols
                        .iter()
                        .copied()
                        .map(describe_mana_symbol)
                        .collect::<Vec<_>>()
                        .join(""),
                );
            } else if !activated.effects.is_empty() {
                let rendered =
                    super::ast_render::describe_mana_ability_resolution_program(&activated.effects)
                        .unwrap_or_else(|| {
                            super::ast_render::describe_resolution_program(&activated.effects)
                        });
                payload.push_str(&rendered);
            }
            if !payload.is_empty() {
                if !line.is_empty() {
                    line.push_str(": ");
                }
                line.push_str(&payload);
            }
            if let Some(prefix) = station_threshold_prefix(activated) {
                line = prefix_rendered_ability_body(line, &format!("{prefix} | "));
            } else if let Some(condition) =
                activation_condition_without_presentation_label(activated)
            {
                let clause = describe_mana_activation_condition(&condition);
                if !clause.is_empty() {
                    if !line.is_empty() {
                        line.push_str(". ");
                    }
                    line.push_str(&clause);
                }
            }
            for clause in describe_mana_usage_restriction_clauses_for_activated(activated) {
                if !line.is_empty() {
                    line.push_str(". ");
                }
                line.push_str(&clause);
            }
            if let Some(label) = activated_presentation_label(activated)
                && !line.starts_with(label)
            {
                line = format!("{label} — {line}");
            }
            if line.is_empty() {
                "a mana ability".to_string()
            } else {
                normalize_ability_self_reference_surface(&line, self_subject)
            }
        }
        AbilityKind::Activated(activated) => {
            if let Some(level_up) = describe_level_up_activation(activated) {
                return level_up;
            }
            if let Some(level) = activated
                .additional_restrictions
                .iter()
                .find_map(|restriction| restriction.strip_prefix("__ironsmith_class_level:"))
            {
                let effects = activated.effects.flattened_default_effects();
                if let [effect] = effects
                    && (effect
                        .downcast_ref::<crate::effects::SetClassLevelEffect>()
                        .is_some()
                        || effect
                            .downcast_ref::<crate::effects::PutCountersEffect>()
                            .is_some_and(|put| {
                                put.counter_type == crate::CounterType::Level
                                    && matches!(put.target, ChooseSpec::Source)
                            }))
                {
                    return format!(
                        "{}: Level {level}",
                        describe_total_cost(&activated.mana_cost)
                    );
                }
            }
            if let Some(prefix) = describe_loyalty_activation_prefix_for_activated(activated) {
                let effects = super::ast_render::describe_resolution_program(&activated.effects);
                let effects = normalize_ability_self_reference_surface(&effects, self_subject);
                return format!("[{prefix}]: {effects}");
            }
            let mut line = String::new();
            let mut pre = Vec::new();
            let mut trailing_x_definition = None;
                let cost_text = describe_total_cost(&activated.mana_cost);
                if !cost_text.is_empty() {
                    let (cost_text, x_definition) =
                        describe_total_cost_with_trailing_x_definition(&activated.mana_cost);
                    pre.push(cost_text);
                    trailing_x_definition = x_definition;
                }
            if !activated.choices.is_empty()
                && !(!activated.effects.is_empty()
                    && choices_are_simple_targets(&activated.choices))
            {
                pre.push(format!(
                    "choose {}",
                    activated
                        .choices
                        .iter()
                        .map(describe_choose_spec)
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            if !pre.is_empty() {
                line.push_str(&pre.join(", "));
            }
            if activated.effects.all_effects().is_empty() && !activated.mana_symbols().is_empty() {
                if !line.is_empty() {
                    line.push_str(": ");
                }
                line.push_str("Add ");
                line.push_str(&activated.mana_symbols().iter().copied()
                    .map(describe_mana_symbol).collect::<Vec<_>>().join(""));
            } else if !activated.effects.is_empty() {
                if !line.is_empty() {
                    line.push_str(": ");
                }
                let effects = {
                    let _damage_subject =
                        ironsmith_core::filter_model::SourceDamageSubjectScope::install(self_subject);
                    super::ast_render::describe_resolution_program(&activated.effects)
                };
                let effects = effects;
                let self_subject = if self_subject == "this spell" {
                    "this creature"
                } else {
                    self_subject
                };
                // The effect after the cost colon begins its own sentence.
                line.push_str(&capitalize_first(&normalize_ability_self_reference_surface(
                    &effects,
                    self_subject,
                )));
            }
            if let Some(x_definition) = trailing_x_definition {
                append_sentence_clause(&mut line, &x_definition);
            }
            // The activation's own typed discount ("This ability costs {X}
            // less to activate, where X is this creature's power"), read as
            // the printed-line cost-reduction static reads.
            if let Some(value) = &activated.effects.activation_self_cost_reduction {
                let mut reduction = crate::static_abilities::ActivatedAbilityCostReduction::new(
                    ObjectFilter::source(),
                    1,
                );
                reduction.multiplier = Some(value.clone());
                let clause = crate::static_abilities::StaticAbility::new(reduction).display();
                let clause = clause.trim().trim_end_matches('.');
                if !clause.is_empty() {
                    append_activation_clause(&mut line, clause);
                }
            }
            let mut restriction_clauses = collect_activation_restriction_clauses(
                &activated.timing,
                &activated.additional_restrictions,
                &activated.activation_restrictions,
            );
            if let Some(condition @ crate::ConditionExpr::AttachedToSourceMatches(_)) =
                activation_condition_without_presentation_label(activated)
                && !restriction_clauses
                    .iter()
                    .any(|clause| clause.to_ascii_lowercase().starts_with("activate only if "))
            {
                push_activation_restriction_clause(
                    &mut restriction_clauses,
                    describe_mana_activation_condition(&condition),
                );
            }
            // "Activate only during your turn and only if this card is
            // exiled" (Q, Stacking the Deck's granted ability): an exile-zone
            // activation gate with no authored clause reads from the typed
            // condition, joined to the timing clause.
            if let Some(condition @ crate::ConditionExpr::SourceIsInZone(Zone::Exile)) =
                activation_condition_without_presentation_label(activated)
                && !restriction_clauses
                    .iter()
                    .any(|clause| clause.to_ascii_lowercase().contains("only if "))
            {
                push_activation_restriction_clause(
                    &mut restriction_clauses,
                    describe_mana_activation_condition(&condition),
                );
            }
            // "{0}: Untap this creature. Activate only once." (Touch of
            // Vitae): a granted ability's lifetime limit is a typed condition
            // with no authored restriction string (CR 602.5b).
            if let Some(condition @ crate::ConditionExpr::MaxActivationsPerObject(_)) =
                activation_condition_without_presentation_label(activated)
                && !restriction_clauses.iter().any(|clause| {
                    let lower = clause.to_ascii_lowercase();
                    lower.contains("only once") || lower.contains("no more than")
                })
            {
                push_activation_restriction_clause(
                    &mut restriction_clauses,
                    describe_mana_activation_condition(&condition),
                );
            }
            if !restriction_clauses.is_empty() {
                append_activation_clause(
                    &mut line,
                    &join_activation_restriction_clauses(&restriction_clauses),
                );
            }
            for clause in describe_mana_usage_restriction_clauses_for_activated(activated) {
                append_activation_clause(&mut line, &clause);
            }
            for designation in &activated.effects.activation_designations {
                append_activation_clause(&mut line, &format!("This activated ability has designation {designation}"));
            }
            for action in &activated.effects.activation_sorcery_exceptions {
                append_activation_clause(&mut line, &format!("This ability's sorcery timing restriction does not apply during {action} actions"));
            }
            let line = if line.is_empty() {
                "an activated ability".to_string()
            } else if activated.is_exhaust_ability() {
                format!(
                    "Exhaust — {}",
                    normalize_ability_self_reference_surface(&line, self_subject)
                )
            } else {
                normalize_ability_self_reference_surface(&line, self_subject)
            };
            let line = if let Some(prefix) = level_range_activation_prefix(activated) {
                format!("{prefix}. {line}")
            } else {
                line
            };
            if let Some(label) = activated_presentation_label(activated)
                && !line.starts_with(label)
            {
                format!("{label} — {line}")
            } else {
                line
            }
        }
    }
}

pub(super) fn activated_presentation_label(
    activated: &crate::ability::ActivatedAbility,
) -> Option<&str> {
    activated
        .additional_restrictions
        .iter()
        .find_map(|restriction| restriction.strip_prefix("__ironsmith_activation_label:"))
        .or_else(|| inferred_throw_activation_label(activated))
}

pub(crate) fn activation_condition_without_presentation_label(
    activated: &crate::ability::ActivatedAbility,
) -> Option<crate::ConditionExpr> {
    let condition = activated.activation_condition.as_ref()?;
    if let Some(range) = activated
        .additional_restrictions
        .iter()
        .find_map(|restriction| restriction.strip_prefix("__ironsmith_level_range:"))
        && let Some((minimum, maximum)) = range.split_once(':')
        && let Ok(minimum) = minimum.parse::<u32>()
    {
        let lower = |condition: &crate::ConditionExpr| {
            matches!(condition,
            crate::ConditionExpr::SourceHasCounterAtLeast { counter_type: CounterType::Level, count, .. } if *count == minimum)
        };
        let upper = |condition: &crate::ConditionExpr| {
            matches!(condition,
            crate::ConditionExpr::ValueComparison { left: Value::CountersOnSource(CounterType::Level), operator: crate::effect::ValueComparisonOperator::LessThanOrEqual, right: Value::Fixed(count) }
                if maximum.parse::<i32>().ok() == Some(*count))
        };
        // The level heading already expresses these exact executable bounds.
        // Retain any condition that contains an additional restriction.
        if (maximum == "+" && lower(condition))
            || matches!(condition, crate::ConditionExpr::And(left, right) if lower(left) && upper(right))
        {
            return None;
        }
    }
    let Some(label) = activated_presentation_label(activated) else {
        return Some(condition.clone());
    };
    if !label.trim().eq_ignore_ascii_case("Max speed") {
        return Some(condition.clone());
    }

    fn remove_max_speed(condition: &crate::ConditionExpr) -> Option<crate::ConditionExpr> {
        match condition {
            crate::ConditionExpr::ValueComparison {
                left: crate::effect::Value::Speed(crate::target::PlayerFilter::You),
                operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                right: crate::effect::Value::Fixed(4),
            } => None,
            crate::ConditionExpr::And(left, right) => {
                match (remove_max_speed(left), remove_max_speed(right)) {
                    (Some(left), Some(right)) => {
                        Some(crate::ConditionExpr::And(Box::new(left), Box::new(right)))
                    }
                    (Some(only), None) | (None, Some(only)) => Some(only),
                    (None, None) => None,
                }
            }
            other => Some(other.clone()),
        }
    }

    remove_max_speed(condition)
}

pub(super) fn describe_ninjutsu_activation(
    ability: &Ability,
    activated: &crate::ability::ActivatedAbility,
) -> Option<String> {
    // CR 702.49d: commander ninjutsu also works from the command zone.
    let commander = matches!(
        ability.functional_zones.as_slice(),
        [Zone::Hand, Zone::Command] | [Zone::Command, Zone::Hand]
    );
    if activated.keyword != Some(ironsmith_core::ActivatedAbilityKeyword::Ninjutsu)
        || (ability.functional_zones != [Zone::Hand] && !commander)
        || !activated.choices.is_empty()
        || !matches!(activated.timing, ActivationTiming::DuringCombat)
        || !activated.additional_restrictions.is_empty()
        || !activated.activation_restrictions.is_empty()
        || activated.activation_condition.is_some()
        || !activated.mana_usage_restrictions.is_empty()
    {
        return None;
    }

    let mut mana_cost = None;
    let mut saw_ninjutsu_cost = false;
    for cost in activated.mana_cost.as_all()? {
        if let Some(cost) = cost.mana_cost_ref() {
            if mana_cost.is_some() {
                return None;
            }
            mana_cost = Some(cost);
            continue;
        }
        if cost.effect_ref().is_some_and(|effect| {
            effect
                .downcast_ref::<crate::effects::NinjutsuCostEffect>()
                .is_some()
        }) {
            saw_ninjutsu_cost = true;
            continue;
        }
        return None;
    }

    let effects = activated.effects.flattened_default_effects();
    if !saw_ninjutsu_cost
        || effects.len() != 1
        || effects[0]
            .downcast_ref::<crate::effects::NinjutsuEffect>()
            .is_none()
    {
        return None;
    }

    let keyword = if commander { "Commander ninjutsu" } else { "Ninjutsu" };
    Some(format!("{keyword} {}", mana_cost?.to_oracle()))
}

pub(crate) fn level_range_activation_prefix(
    activated: &crate::ability::ActivatedAbility,
) -> Option<String> {
    let range = activated
        .additional_restrictions
        .iter()
        .find_map(|restriction| restriction.strip_prefix("__ironsmith_level_range:"))?;
    let (min, max) = range.split_once(':')?;
    if max == "+" {
        Some(format!("Level {min}+"))
    } else if min == max {
        Some(format!("Level {min}"))
    } else {
        Some(format!("Level {min}-{max}"))
    }
}

pub(super) fn inferred_throw_activation_label(
    activated: &crate::ability::ActivatedAbility,
) -> Option<&'static str> {
    let unattach_tag = activated
        .mana_cost
        .as_all()?
        .iter()
        .filter_map(|cost| cost.effect_ref())
        .find_map(|effect| {
            effect
                .downcast_ref::<crate::effects::UnattachObjectsEffect>()
                .and_then(|unattach| match unattach.objects.base() {
                    ChooseSpec::Tagged(tag) => Some(tag.as_str()),
                    _ => None,
                })
        })?;

    activated
        .effects
        .flattened_default_effects()
        .iter()
        .any(|effect| effect_is_distributed_damage_from_tag(effect, unattach_tag))
        .then_some("Throw ...")
}

pub(super) fn effect_is_distributed_damage_from_tag(effect: &Effect, tag: &str) -> bool {
    if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
        return effect_is_distributed_damage_from_tag(tagged.effect.as_ref(), tag);
    }

    effect
        .downcast_ref::<crate::effects::DealDistributedDamageEffect>()
        .is_some_and(|damage| {
            matches!(
                &damage.amount,
                crate::effect::Value::ManaValueOf(spec)
                    if matches!(spec.as_ref(), ChooseSpec::Tagged(amount_tag) if amount_tag.as_str() == tag)
            )
        })
}

pub(super) fn describe_granted_ability_phrase(ability: &Ability, self_subject: &str) -> String {
    let text = normalize_granted_triggered_ability_surface(
        describe_inline_ability_with_self_subject(ability, self_subject),
    );
    strip_redundant_granted_subject(text, self_subject)
}

pub(super) fn strip_redundant_granted_subject(text: String, self_subject: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let subject_lower = self_subject.to_ascii_lowercase();
    let subject_prefix = format!("{subject_lower} ");
    if let Some(rest) = lower.strip_prefix(&subject_prefix)
        && (rest.starts_with("can't ") || rest.starts_with("cant "))
    {
        return text[subject_prefix.len()..].to_string();
    }
    text
}

pub(super) fn describe_add_mana_destination_suffix(player: &PlayerFilter) -> String {
    if matches!(player, PlayerFilter::You) {
        String::new()
    } else {
        format!(" to {}", describe_mana_pool_owner(player))
    }
}

/// When another player adds the mana, the runtime also gives THAT player the
/// color choice (`choose_mana_colors` is invoked for the resolved player), so
/// oracle idiom is subject-form: "That player adds one mana of any color they
/// choose" (Spectral Searchlight, Stadium Vendors).
pub(super) fn describe_other_player_adds_any_color(
    player: &PlayerFilter,
    amount: &Value,
    any_one_color: bool,
) -> Option<String> {
    if matches!(player, PlayerFilter::You) {
        return None;
    }
    let subject = match player {
        PlayerFilter::TaggedPlayer(_) | PlayerFilter::ChosenPlayer => "That player".to_string(),
        PlayerFilter::Target(inner) if matches!(**inner, PlayerFilter::Any) => {
            "Target player".to_string()
        }
        PlayerFilter::Target(inner) if matches!(**inner, PlayerFilter::Opponent) => {
            "Target opponent".to_string()
        }
        _ => return None,
    };
    // "Target player adds one mana of any color" (The Warring Triad): a
    // targeted adder prints no chooser.
    let targeted = matches!(player, PlayerFilter::Target(_));
    let color_phrase = match (any_one_color, targeted) {
        (true, false) => "mana of any one color they choose",
        (false, false) => "mana of any color they choose",
        (true, true) => "mana of any one color",
        (false, true) => "mana of any color",
    };
    Some(format!(
        "{subject} adds {} {color_phrase}",
        describe_mana_amount_for_add_effect(amount)
    ))
}

pub(super) fn describe_mana_amount_for_add_effect(value: &Value) -> String {
    if let Value::Fixed(amount) = value
        && *amount >= 0
        && let Some(word) = small_number_word(*amount as u32)
    {
        return word.to_string();
    }
    describe_value(value)
}

/// The entry program's first instruction is "you may tap <the entering
/// source>" (the lowered form of "You may have this land enter tapped").
fn program_opens_with_optional_self_tap(program: &crate::resolution::ResolutionProgram) -> bool {
    let Some(first) = program
        .segments
        .first()
        .and_then(|segment| segment.default_effects.first())
    else {
        return false;
    };
    let Some(may) =
        structural_unwrap_render_wrappers(first).downcast_ref::<crate::effects::MayEffect>()
    else {
        return false;
    };
    if may
        .decider
        .as_ref()
        .is_some_and(|decider| *decider != PlayerFilter::You)
    {
        return false;
    }
    let [tap] = may.effects.as_slice() else {
        return false;
    };
    structural_unwrap_render_wrappers(tap)
        .downcast_ref::<crate::effects::TapEffect>()
        .is_some_and(|tap| matches!(tap.target, ChooseSpec::Source))
}

pub(crate) fn describe_as_enters_counter_phrase_on_it(
    amount: &Value,
    counter_type: CounterType,
) -> String {
    if !amount.has_surface_hint(ValueSurfaceHint::WhereXIs)
        && !amount.has_surface_hint(ValueSurfaceHint::EqualTo)
        && !amount.has_surface_hint(ValueSurfaceHint::AdditionalEntryCounter)
        && let Value::Add(base, additional) = amount.unhinted()
        && let Value::Fixed(base_count) = base.unhinted()
        && *base_count > 0
        && let Some((multiplier, basis)) = describe_for_each_multiplier_and_basis(additional)
        && multiplier > 0
    {
        let base_phrase = describe_put_counter_phrase(base, counter_type);
        let counter_name = counter_type.description();
        let additional_phrase = if multiplier == 1 {
            format!("an additional {counter_name} counter")
        } else {
            let quantity = number_word(multiplier).unwrap_or_else(|| multiplier.to_string());
            format!("{quantity} additional {counter_name} counters")
        };
        return format!("{base_phrase} on it plus {additional_phrase} on it for each {basis}");
    }
    if amount.has_surface_hint(ValueSurfaceHint::AdditionalEntryCounter) {
        let amount = amount
            .clone()
            .without_surface_hint(ValueSurfaceHint::AdditionalEntryCounter);
        // A per-object basis stays a "for each" tail: the count belongs after
        // the counter noun ("an additional loyalty counter on it for each
        // instant and sorcery spell you've cast this turn"), never folded into
        // the quantity in front of it.
        if let Some((multiplier, basis)) = describe_for_each_multiplier_and_basis(&amount)
            && multiplier > 0
        {
            let counter_name = counter_type.description();
            let counter_phrase = if multiplier == 1 {
                format!("an additional {counter_name} counter")
            } else {
                let quantity = number_word(multiplier).unwrap_or_else(|| multiplier.to_string());
                format!("{quantity} additional {counter_name} counters")
            };
            return format!("{counter_phrase} on it for each {basis}");
        }
        let phrase = describe_put_counter_phrase(&amount, counter_type);
        if let Some(rest) = phrase.strip_prefix("a ") {
            return format!("an additional {rest} on it");
        }
        if let Some((quantity, counters)) = phrase.split_once(' ') {
            return format!("{quantity} additional {counters} on it");
        }
    }
    if amount.has_surface_hint(ValueSurfaceHint::WhereXIs) {
        return format!(
            "X {} counters on it, where X is {}",
            counter_type.description(),
            describe_value(amount)
        );
    }
    if let Some(count) = describe_effect_count_backref(amount) {
        return format!("{count} {} counters on it", counter_type.description());
    }
    if let Some((multiplier, basis)) = describe_for_each_multiplier_and_basis(amount)
        && multiplier > 0
    {
        let counter_name = counter_type.description();
        let counter_phrase = if multiplier == 1 {
            with_indefinite_article(&format!("{counter_name} counter"))
        } else {
            let amount = number_word(multiplier).unwrap_or_else(|| multiplier.to_string());
            format!("{amount} {counter_name} counters")
        };
        return format!("{counter_phrase} on it for each {basis}");
    }
    let phrase = describe_put_counter_phrase(amount, counter_type);
    let lower = phrase.to_ascii_lowercase();
    let qualifier = [" for each ", " equal to "]
        .into_iter()
        .filter_map(|marker| lower.find(marker))
        .min();
    if let Some(qualifier) = qualifier {
        format!("{} on it{}", &phrase[..qualifier], &phrase[qualifier..])
    } else {
        format!("{phrase} on it")
    }
}

fn restore_trailing_source_counter_as_enters_surface(
    program: &crate::resolution::ResolutionProgram,
    subject: &str,
) -> Option<String> {
    let trailing = program.segments.last()?.default_effects.last()?;
    let put =
        unwrap_basic_tag_wrappers(trailing).downcast_ref::<crate::effects::PutCountersEffect>()?;
    if !matches!(put.target.unhinted(), ChooseSpec::Source)
        || put.target_count.is_some()
        || put.distributed
    {
        return None;
    }

    let mut prefix_program = program.clone();
    prefix_program.pop()?;
    let prefix = lowercase_first(
        super::ast_render::describe_resolution_program(&prefix_program)
            .trim()
            .trim_end_matches('.'),
    );
    let enters_with = format!(
        "{} enters with {}",
        if prefix.is_empty() {
            subject.to_ascii_lowercase()
        } else {
            capitalize_first(&subject.to_ascii_lowercase())
        },
        describe_as_enters_counter_phrase_on_it(&put.amount, put.counter_type)
    );
    Some(if prefix.is_empty() {
        enters_with
    } else {
        format!("{prefix}. {enters_with}")
    })
}

fn restore_conditional_source_counter_grant_as_enters_surface(
    program: &crate::resolution::ResolutionProgram,
    subject: &str,
) -> Option<String> {
    fn contains_effect_id(effect: &Effect, id: crate::effect::EffectId) -> bool {
        if effect
            .downcast_ref::<crate::effects::WithIdEffect>()
            .is_some_and(|with_id| with_id.id == id)
        {
            return true;
        }
        let mut found = false;
        effect.visit_child_effects(&mut |child| {
            found |= contains_effect_id(child, id);
        });
        found
    }

    let conditional_segment = program.segments.last()?;
    let conditional_effect = conditional_segment.default_effects.last()?;
    if !conditional_segment.self_replacements.is_empty() {
        return None;
    }
    let mut prefix_program = program.clone();
    prefix_program.pop()?;
    let conditional =
        unwrap_basic_tag_wrappers(conditional_effect).downcast_ref::<crate::effects::IfEffect>()?;
    if !matches!(
        conditional.predicate,
        crate::effect::EffectPredicate::Happened | crate::effect::EffectPredicate::Chosen
    ) || !conditional.else_.is_empty()
        || conditional.then.len() != 1
        || !prefix_program
            .iter()
            .any(|effect| contains_effect_id(effect, conditional.condition))
    {
        return None;
    }
    let effect = unwrap_basic_tag_wrappers(&conditional.then[0]);
    let (counter, count) = if let Some(put) =
        effect.downcast_ref::<crate::effects::PutCountersEffect>()
    {
        if !matches!(put.target.unhinted(), ChooseSpec::Source)
            || put.target_count.is_some()
            || put.distributed
        {
            return None;
        }
        (put.counter_type, &put.amount)
    } else {
        let apply = effect.downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
        if apply.until != Until::Forever
            || !apply
                .target_spec
                .as_ref()
                .is_some_and(|spec| matches!(spec.unhinted(), ChooseSpec::Source))
            || !apply.additional_modifications.is_empty()
            || !apply.runtime_modifications.is_empty()
        {
            return None;
        }
        let crate::continuous::Modification::AddAbility(ability) = apply.modification.as_ref()?
        else {
            return None;
        };
        let ironsmith_core::StaticAbilityPayload::EntersWithCountersValue { counter, count } =
            &ability.compiled_model()?.payload
        else {
            return None;
        };
        (*counter, count)
    };

    let prefix_text = lowercase_first(
        super::ast_render::describe_resolution_program(&prefix_program)
            .trim()
            .trim_end_matches('.'),
    );
    let counter_phrase = describe_as_enters_counter_phrase_on_it(count, counter);
    Some(format!(
        "{prefix_text}. If you do, {} enters with {counter_phrase}",
        subject.to_ascii_lowercase()
    ))
}

/// "As this creature enters, exile X creature cards from your graveyard. If
/// you can't, put this creature into its owner's graveyard instead of onto
/// the battlefield. For each creature card exiled this way, this creature
/// enters with a +2/+0, +1/+1, or +0/+2 counter on it." (Frankenstein's
/// Monster): a dynamic-X exile whose exiled count is compared with X; the
/// shortfall branch redirects the entering source and the success branch
/// puts one chosen counter on it per exiled card.
fn describe_as_enters_exile_x_or_redirect_counter_program(
    program: &crate::resolution::ResolutionProgram,
    subject: &str,
) -> Option<String> {
    let [segment] = program.segments.as_slice() else {
        return None;
    };
    if !segment.self_replacements.is_empty() {
        return None;
    }
    let [exile_effect, conditional_effect] = segment.default_effects.as_slice() else {
        return None;
    };
    let tagged = exile_effect.downcast_ref::<crate::effects::TaggedEffect>()?;
    let exile = tagged.effect.downcast_ref::<crate::effects::ExileEffect>()?;
    if exile.face_down || !exile.spec.count().is_dynamic_x() {
        return None;
    }
    let ChooseSpec::Object(exiled_filter) = exile.spec.base() else {
        return None;
    };
    let [card_type] = exiled_filter.card_types.as_slice() else {
        return None;
    };
    if exiled_filter.zone != Some(Zone::Graveyard) || exiled_filter.owner != Some(PlayerFilter::You)
    {
        return None;
    }
    let conditional = conditional_effect.downcast_ref::<crate::effects::ConditionalEffect>()?;
    let Condition::ValueComparison {
        left,
        operator: crate::effect::ValueComparisonOperator::Equal,
        right,
    } = &conditional.condition
    else {
        return None;
    };
    if !matches!(left.unhinted(), Value::TaggedSnapshotCount { tag, .. } if *tag == tagged.tag)
        || !matches!(right.unhinted(), Value::X)
    {
        return None;
    }
    let [redirect_effect] = conditional.if_false.as_slice() else {
        return None;
    };
    let redirect =
        redirect_effect.downcast_ref::<crate::effects::RedirectEnteringSourceEffect>()?;
    if redirect.destination != Zone::Graveyard {
        return None;
    }
    let [for_each_effect] = conditional.if_true.as_slice() else {
        return None;
    };
    let for_each = for_each_effect.downcast_ref::<crate::effects::ForEachTaggedEffect>()?;
    let [mode_effect] = for_each.effects.as_slice() else {
        return None;
    };
    if for_each.tag != tagged.tag {
        return None;
    }
    let choice = mode_effect.downcast_ref::<crate::effects::ChooseModeEffect>()?;
    if choice.modes.len() < 2 {
        return None;
    }
    let mut counters = Vec::new();
    for mode in &choice.modes {
        let [put_effect] = mode.effects.as_slice() else {
            return None;
        };
        let put = put_effect.downcast_ref::<crate::effects::PutCountersEffect>()?;
        if !matches!(put.target, ChooseSpec::Source)
            || !matches!(put.amount, Value::Fixed(1))
            || put.target_count.is_some()
            || put.distributed
        {
            return None;
        }
        counters.push(put.counter_type.description().to_string());
    }
    let exile_text = describe_effect(exile_effect);
    let exile_text = exile_text.trim().trim_end_matches('.');
    if !exile_text.starts_with("Exile ") || exile_text.contains(". ") {
        return None;
    }
    let subject = lowercase_first(subject);
    let noun = card_type.name().to_ascii_lowercase();
    let counter_phrase = with_indefinite_article(&format!("{} counter", join_with_or(&counters)));
    Some(format!(
        "As {subject} enters, {}. If you can't, put {subject} into its owner's graveyard instead of onto the battlefield. For each {noun} card exiled this way, {subject} enters with {counter_phrase} on it",
        lowercase_first(exile_text)
    ))
}

fn restore_as_enters_with_counter_surface(
    program: &crate::resolution::ResolutionProgram,
    body: &str,
    subject: &str,
) -> String {
    // "As this creature enters, roll X d6. It enters with a number of +1/+1
    // counters on it equal to the total of those results." (Neverwinter
    // Hydra): the counted value is the summed roll. Recognized from the
    // program before any generic as-enters counter restoration.
    if let [roll_effect, put_effect] = program.flattened_default_effects()
        && let Some(with_id) = roll_effect.downcast_ref::<crate::effects::WithIdEffect>()
        && let Some(roll) = with_id
            .effect
            .downcast_ref::<crate::effects::RollDiceChooseResultEffect>()
        && roll.total
        && let Some(put) = put_effect.downcast_ref::<crate::effects::PutCountersEffect>()
        && matches!(put.target.base(), ChooseSpec::Source)
        && matches!(put.amount.unhinted(), Value::EffectValue(id) if *id == with_id.id)
        && let Some(sentence_end) = body.find(". ")
    {
        let counter_noun = format!("{} counters", describe_counter_type(put.counter_type));
        return format!(
            "{}It enters with a number of {counter_noun} on it equal to the total of those results",
            &body[..sentence_end + 2]
        );
    }
    if let Some(restored) =
        restore_conditional_source_counter_grant_as_enters_surface(program, subject)
    {
        return restored;
    }
    if let Some(restored) = restore_trailing_source_counter_as_enters_surface(program, subject) {
        return restored;
    }

    let lower = body.to_ascii_lowercase();
    // Several counter puts (one per keyword, Indominus Rex) are not one
    // entry counter.
    if lower.matches("put ").count() > 1 {
        return body.to_string();
    }
    let Some(put_idx) = lower.rfind("put ") else {
        return body.to_string();
    };
    let after_put_idx = put_idx + "put ".len();
    let after_put_lower = &lower[after_put_idx..];
    let subject_lower = subject.to_ascii_lowercase();
    let source_marker = format!(" on {subject_lower}");
    let (marker_idx, marker_len) = after_put_lower
        .find(&source_marker)
        .map(|idx| (idx, source_marker.len()))
        .or_else(|| {
            after_put_lower
                .find(" on it")
                .map(|idx| (idx, " on it".len()))
        })
        .unwrap_or((usize::MAX, 0));
    if marker_idx == usize::MAX {
        return body.to_string();
    }
    let counter_phrase = body[after_put_idx..after_put_idx + marker_idx].trim();
    if !counter_phrase.to_ascii_lowercase().contains("counter") {
        return body.to_string();
    }

    let prefix = &body[..put_idx];
    let suffix = &body[after_put_idx + marker_idx + marker_len..];
    // The marker must end the object phrase: " on this" is not " on this
    // source".
    if suffix.chars().next().is_some_and(char::is_alphanumeric)
        || suffix.starts_with(' ') && suffix[1..].chars().next().is_some_and(char::is_alphanumeric)
    {
        return body.to_string();
    }
    let rendered_subject = if matches!(prefix.trim_end().chars().last(), Some('.' | '!' | '?')) {
        capitalize_first(&subject_lower)
    } else {
        subject_lower
    };
    format!("{prefix}{rendered_subject} enters with {counter_phrase} on it{suffix}")
}

fn describe_exile_would_die_with_follow_up(
    static_ability: &crate::static_abilities::StaticAbility,
) -> Option<String> {
    let (_, _, _, _, follow_up_effects) = static_ability.exile_would_die_instead_spec()?;
    if follow_up_effects.is_empty() {
        return None;
    }

    let display = static_ability.display();
    let (condition, replacement) = display.trim().trim_end_matches('.').split_once(", ")?;
    // A reflexive follow-up ("When you do, create ...") is its own sentence
    // after the completed replacement.
    let follow_up_text = describe_effect_list(follow_up_effects);
    let follow_up_text = follow_up_text.trim().trim_end_matches('.');
    if matches!(follow_up_effects, [only] if
        structural_unwrap_render_wrappers(only)
            .downcast_ref::<crate::effects::ReflexiveTriggerEffect>().is_some())
        && follow_up_text.to_ascii_lowercase().starts_with("when you do, ")
    {
        return Some(format!(
            "{condition}, {replacement}. {}",
            capitalize_first(follow_up_text)
        ));
    }
    let exile = replacement.strip_suffix(" instead")?;
    let exile = exile
        .strip_prefix("exile it")
        .map(|suffix| format!("exile that card{suffix}"))?;
    let follow_up = describe_effect_list(follow_up_effects);
    let follow_up = follow_up.trim().trim_end_matches('.');
    if follow_up.is_empty() || follow_up.contains(". ") {
        return None;
    }

    Some(format!(
        "{condition}, instead {exile} and {}",
        lowercase_first(follow_up)
    ))
}

#[cfg(test)]
#[test]
fn exile_would_die_follow_up_renders_as_one_typed_replacement_clause() {
    let zombie =
        crate::cards::builders::CardDefinitionBuilder::new(crate::ids::CardId::new(), "Zombie")
            .token()
            .card_types(vec![CardType::Creature])
            .subtypes(vec![crate::types::Subtype::Zombie])
            .color_indicator(crate::color::ColorSet::BLACK)
            .power_toughness(crate::card::PowerToughness::fixed(2, 2))
            .build();
    let ability = crate::static_abilities::StaticAbility::exile_would_die_instead_with_damage_source_and_follow_up(
        ObjectFilter::creature()
            .nontoken()
            .controlled_by(PlayerFilter::Opponent)
            .in_zone(Zone::Battlefield),
        None,
        vec![Effect::create_tokens(zombie, 1)],
    );

    assert_eq!(
        describe_static_ability_with_subject(&ability, "this creature"),
        "If a nontoken creature an opponent controls would die, instead exile that card and create a 2/2 black Zombie creature token"
    );
}

fn characteristic_value_is_source_power(value: &Value) -> bool {
    match value.unhinted() {
        Value::SourcePower => true,
        Value::PowerOf(spec) => matches!(spec.unhinted(), ChooseSpec::Source),
        _ => false,
    }
}

fn characteristic_value_is_source_toughness(value: &Value) -> bool {
    match value.unhinted() {
        Value::SourceToughness => true,
        Value::ToughnessOf(spec) => matches!(spec.unhinted(), ChooseSpec::Source),
        _ => false,
    }
}

fn describe_loyalty_timing_permission(filter: &ObjectFilter, subject: &str) -> String {
    let mut scope = filter.clone();
    scope.source_surface = None;
    if scope == ObjectFilter::source() {
        return format!(
            "You may activate {} loyalty abilities any time you could cast an instant",
            possessive_subject(subject)
        );
    }
    if scope.source && scope.entered_battlefield_this_turn {
        scope.entered_battlefield_this_turn = false;
        if scope == ObjectFilter::source() {
            return format!(
                "As long as {subject} entered this turn, you may activate its loyalty abilities any time you could cast an instant"
            );
        }
    }
    format!(
        "You may activate loyalty abilities of {} any time you could cast an instant",
        describe_count_filter_value_subject(filter)
    )
}

pub(crate) fn describe_static_ability_with_subject(
    static_ability: &crate::static_abilities::StaticAbility,
    subject: &str,
) -> String {
    // "Prevent all damage that would be dealt to this token" (The Girl in
    // the Fireplace's Noble): the protected object is the ability's own
    // source, named by the caller's self subject.
    if static_ability.id() == crate::static_abilities::StaticAbilityId::PreventAllDamageToSelf {
        return format!("Prevent all damage that would be dealt to {subject}.");
    }
    if let Some(model) = static_ability.compiled_model() {
        match &model.payload {
            ironsmith_core::StaticAbilityPayload::SpellResolutionDestinationProgram { origin_zone, destination, follow_up, multiplicity } => {
                let occurrence=match multiplicity {
                    ironsmith_core::static_ability_model::SpellResolutionProgramMultiplicity::PerInstance=>String::new(),
                    ironsmith_core::static_ability_model::SpellResolutionProgramMultiplicity::OncePerDeclaredKey{key}=>format!(" once for the resolution recipe named {key:?}"),
                };
                let condition = origin_zone.map(|zone| format!("If this spell was cast from your {}, ", zone.name())).unwrap_or_default();
                let movement = if *destination == crate::zone::Zone::Exile { "exile it".to_string() }
                    else { format!("put it into your {}", destination.name()) };
                let body = super::ast_render::describe_resolution_program(follow_up);
                return capitalize_first(&format!("{condition}instead of putting it into your graveyard as it resolves, {movement}{occurrence} and {}", body.trim().trim_end_matches('.')));
            }
            ironsmith_core::StaticAbilityPayload::RuleRestriction {
                restriction: crate::effect::Restriction::BeBlocked(filter),
                additional_restrictions,
                ..
            } if filter.source && additional_restrictions.is_empty() => {
                return format!("{} can't be blocked", capitalize_first(subject));
            }
            ironsmith_core::StaticAbilityPayload::SetCardTypes { filter, card_types, .. }
                if filter.source && !card_types.is_empty() =>
            {
                let types = card_types
                    .iter()
                    .map(|ty| ty.to_string().to_ascii_lowercase())
                    .collect::<Vec<_>>()
                    .join(" ");
                return format!(
                    "{} is {}",
                    capitalize_first(subject),
                    with_indefinite_article(&types)
                );
            }

            ironsmith_core::StaticAbilityPayload::LoyaltyAbilitiesAnyTime { filter } => {
                return describe_loyalty_timing_permission(filter, subject);
            }
            ironsmith_core::StaticAbilityPayload::Conditional { ability, condition, .. } => {
                let inner = crate::static_abilities::StaticAbility::from_model((**ability).clone());
                // "During your main phase, each card in your graveyard has
                // beam me up. ..." (Scotty, Miracle Worker): the main-phase
                // gate leads the rule it scopes.
                if matches!(condition, Condition::SourceControllersMainPhase) {
                    return format!(
                        "During your main phase, {}",
                        lowercase_first(&describe_static_ability_with_subject(&inner, subject))
                    );
                }
                // "As long as this Equipment is attached to a creature, the
                // first time you would create one or more tokens each turn,
                // ..." (Mirrormind Crown): the first-time gate is the inner
                // replacement's own wording; the other conjunct is an
                // authored leading condition.
                if inner.id() == crate::static_abilities::StaticAbilityId::TokenCreationTemplates
                    && let Condition::And(left, right) = condition
                {
                    let is_first_time = |condition: &Condition| {
                        matches!(
                            condition,
                            Condition::ValueComparison {
                                left: Value::TurnHistoryCount(
                                    ironsmith_core::TurnHistoryCount::TokensCreated(_)
                                ),
                                operator: crate::effect::ValueComparisonOperator::Equal,
                                right: Value::Fixed(0),
                            }
                        )
                    };
                    let authored = if is_first_time(left) {
                        Some(right.as_ref())
                    } else if is_first_time(right) {
                        Some(left.as_ref())
                    } else {
                        None
                    };
                    if let Some(authored) = authored {
                        let display = inner.display();
                        let display = display.trim().trim_end_matches('.');
                        let attachment = if display.contains("equipped ") {
                            Some("this Equipment")
                        } else if display.contains("enchanted ") {
                            Some("this Aura")
                        } else {
                            None
                        };
                        let condition_text = match (authored, attachment) {
                            (Condition::AttachedToSourceMatches(filter), Some(attachment))
                                if filter.card_types == [CardType::Creature] =>
                            {
                                format!("{attachment} is attached to a creature")
                            }
                            _ => describe_condition(authored),
                        };
                        return format!(
                            "As long as {}, {}",
                            lowercase_first(&condition_text),
                            lowercase_first(display)
                        );
                    }
                }
                // "As long as equipped creature's toughness is greater than
                // its power, it assigns combat damage equal to its toughness
                // rather than its power." (Bark of Doran): an object rule on
                // the attached object, gated on that object's own
                // characteristics.
                if let ironsmith_core::StaticAbilityPayload::RuleRestriction {
                    restriction: crate::effect::Restriction::ObjectRule { objects, rule },
                    additional_restrictions,
                    ..
                } = &ability.payload
                    && additional_restrictions.is_empty()
                    && let Condition::AttachedToSourceMatches(attached) = condition
                    && let [constraint] = objects.tagged_constraints.as_slice()
                    && constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                    && let Some(noun) = match constraint.tag.as_str() {
                        "equipped" => Some("equipped creature".to_string()),
                        "enchanted" => Some(ironsmith_core::filter_model::enchanted_object_reference("creature")),
                        _ => None,
                    }
                    && (ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                        tagged_constraints: Vec::new(),
                        union_surface: Default::default(),
                        ..ironsmith_core::filter_model::ObjectFilterFields::from(objects.clone())
                    })) == ObjectFilter::default()
                    && attached.card_types.as_slice() == [CardType::Creature]
                    && let Some(relation) = attached.power_toughness_relation
                    && (ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                        card_types: Vec::new(),
                        zone: None,
                        power_toughness_relation: None,
                        union_surface: Default::default(),
                        ..ironsmith_core::filter_model::ObjectFilterFields::from(attached.clone())
                    })) == ObjectFilter::default()
                {
                    let condition_text = match relation {
                        ironsmith_core::PowerToughnessRelation::PowerGreaterThanToughness => {
                            format!("{noun}'s power is greater than its toughness")
                        }
                        ironsmith_core::PowerToughnessRelation::ToughnessGreaterThanPower => {
                            format!("{noun}'s toughness is greater than its power")
                        }
                        ironsmith_core::PowerToughnessRelation::NotEqual => {
                            format!("{noun}'s power and toughness aren't equal")
                        }
                    };
                    let body = rule.describe(objects);
                    let body = body.trim().trim_end_matches('.');
                    let lower = body.to_ascii_lowercase();
                    let body = ["equipped permanent ", "enchanted permanent ", "equipped creature ", "enchanted creature "]
                        .iter()
                        .find_map(|prefix| lower.starts_with(prefix).then(|| format!("it {}", &body[prefix.len()..])))
                        .unwrap_or_else(|| lowercase_first(body));
                    return format!("As long as {condition_text}, {body}");
                }
                // "As long as enchanted creature has vigilance, it assigns
                // combat damage equal to its toughness rather than its power"
                // (Solid Footing): an object rule on the attached object,
                // gated on that object having a keyword.
                if let ironsmith_core::StaticAbilityPayload::RuleRestriction {
                    restriction: crate::effect::Restriction::ObjectRule { objects, rule },
                    additional_restrictions,
                    ..
                } = &ability.payload
                    && additional_restrictions.is_empty()
                    && let Condition::CountComparison {
                        count: crate::static_abilities::AnthemCountExpression::MatchingFilter(gate),
                        comparison: crate::effect::Comparison::GreaterThanOrEqual(1),
                        ..
                    } = condition
                    && let [constraint] = objects.tagged_constraints.as_slice()
                    && constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                    && gate.tagged_constraints.as_slice() == objects.tagged_constraints.as_slice()
                    && let Some(noun) = match constraint.tag.as_str() {
                        "equipped" => Some("equipped creature".to_string()),
                        "enchanted" => Some(ironsmith_core::filter_model::enchanted_object_reference("creature")),
                        _ => None,
                    }
                    && let [keyword] = gate.static_abilities.as_slice()
                    && (ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                        static_abilities: Vec::new(),
                        ..ironsmith_core::filter_model::ObjectFilterFields::from(gate.clone())
                    })) == (ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                        zone: gate.zone,
                        ..ironsmith_core::filter_model::ObjectFilterFields::from(objects.clone())
                    }))
                    && let Some(keyword) = ironsmith_core::filter_model::describe_filter_static_ability(*keyword)
                {
                    let body = rule.describe(objects);
                    let body = body.trim().trim_end_matches('.');
                    let body = body
                        .strip_prefix(&format!("{noun} "))
                        .or_else(|| body.strip_prefix(&format!("{} ", capitalize_first(&noun))))
                        .map(|tail| format!("it {tail}"))
                        .unwrap_or_else(|| lowercase_first(body));
                    return format!("As long as {noun} has {keyword}, {body}");
                }
                // A gated activation-cost modifier reads as a trailing "if"
                // ("This ability costs {3} less to activate if you attacked
                // with a Spacecraft this turn").
                if matches!(
                    inner.id(),
                    crate::static_abilities::StaticAbilityId::ActivatedAbilityCostReduction
                        | crate::static_abilities::StaticAbilityId::ActivatedAbilityCostIncrease
                ) {
                    let display = inner.display();
                    let display = display.trim().trim_end_matches('.');
                    // A modifier of other objects' abilities is a leading
                    // "As long as" static ("As long as you control your
                    // commander, activated abilities of cards in your
                    // graveyard cost {2} less to activate").
                    // A rule with its own floor sentence (Convergence of Dominion)
                    // can't carry a trailing "if" either.
                    if !display.starts_with("This ability ") || display.contains(". ") {
                        return format!(
                            "As long as {}, {}",
                            lowercase_first(&describe_condition(condition)),
                            lowercase_first(display)
                        );
                    }
                    return format!(
                        "{display} if {}",
                        lowercase_first(&describe_condition(condition))
                    );
                }
                if matches!(
                    condition,
                    Condition::ActivationTiming(crate::ability::ActivationTiming::DuringYourTurn)
                ) {
                    return format!(
                        "During your turn, {}",
                        lowercase_first(&describe_static_ability_with_subject(&inner, subject))
                    );
                }
                // "Players can't cast spells during combat" (Basandra).
                if matches!(
                    condition,
                    Condition::ActivationTiming(crate::ability::ActivationTiming::DuringCombat)
                ) {
                    let rule = describe_static_ability_with_subject(&inner, subject);
                    return format!(
                        "{} during combat",
                        capitalize_first(rule.trim().trim_end_matches('.'))
                    );
                }
                // "This creature can't attack if it attacked during your last
                // turn" (Giant Turtle): the source's own attack history.
                if let Condition::TurnHistory(
                    ironsmith_core::TurnHistoryCondition::ObjectAttackedDuringControllersLastTurn(
                        filter,
                    ),
                ) = condition
                    && filter.source
                {
                    let rule = describe_static_ability_with_subject(&inner, subject);
                    let rule = rule.trim().trim_end_matches('.');
                    // A keyword-style rule ("Doesn't untap during your untap
                    // step") has no subject of its own; the source is it.
                    let rule = if rule.starts_with("Doesn't ") || rule.starts_with("Can't ") {
                        let subject = if subject.trim().is_empty() { "this creature" } else { subject };
                        format!("{subject} {}", lowercase_first(rule))
                    } else {
                        rule.to_string()
                    };
                    return format!(
                        "{} if it attacked during your last turn",
                        capitalize_first(&rule)
                    );
                }
                if matches!(&ability.payload,
                    ironsmith_core::StaticAbilityPayload::SetCardTypes { filter, card_types, .. }
                        if filter.source && !card_types.is_empty())
                {
                    // Turn-gated animation reads with a "During ..." lead-in
                    // ("During turns other than yours, this Vehicle is an
                    // artifact creature").
                    let lead_in = match condition {
                        crate::ConditionExpr::YourTurn => Some("During your turn"),
                        crate::ConditionExpr::Not(inner)
                            if matches!(inner.as_ref(), crate::ConditionExpr::YourTurn) =>
                        {
                            Some("During turns other than yours")
                        }
                        _ => None,
                    };
                    if let Some(lead_in) = lead_in {
                        return format!(
                            "{lead_in}, {}",
                            lowercase_first(&describe_static_ability_with_subject(&inner, subject))
                        );
                    }
                    return format!(
                        "As long as {}, {}",
                        lowercase_first(&describe_condition(condition)),
                        lowercase_first(&describe_static_ability_with_subject(&inner, subject))
                    );
                }
                // "As long as it's your turn and you control an Army, Grond is
                // an artifact creature": a gated self type addition.
                if let ironsmith_core::StaticAbilityPayload::AddCardTypes { filter, card_types } =
                    &ability.payload
                    && filter.source
                    && !card_types.is_empty()
                    && !matches!(condition, crate::ConditionExpr::YourTurn)
                {
                    let types = card_types
                        .iter()
                        .map(|ty| ty.to_string().to_ascii_lowercase())
                        .collect::<Vec<_>>()
                        .join(" ");
                    // Only an artifact-creature addition reads without the
                    // explicit retention clause (CR 205.1b); any other added
                    // card type keeps "in addition to its other types".
                    let retention = if card_types.contains(&CardType::Creature) {
                        ""
                    } else {
                        " in addition to its other types"
                    };
                    return format!(
                        "As long as {}, {} is {}{retention}",
                        lowercase_first(&describe_condition(condition)),
                        subject,
                        with_indefinite_article(&types)
                    );
                }
                // "You may cast this card from your graveyard if <condition>.
                // If you do, it enters with ..." (Undead Sprinter): the gate
                // belongs to the permission, not to its cast-this-way rider.
                // "As long as this Equipment is attached to a creature, you
                // may cast creature spells from the top of your library"
                // (Summoning Materia): the gate is the Equipment's own
                // attachment, not an "enchanted creature" property.
                if matches!(&ability.payload, ironsmith_core::StaticAbilityPayload::Grants(_))
                    && subject == "this Equipment"
                    && let Condition::AttachedToSourceMatches(filter) = condition
                {
                    let display = describe_static_ability_with_subject(&inner, subject);
                    let display = display.trim().trim_end_matches('.');
                    let mut attached = filter.clone();
                    attached.zone = None;
                    return format!(
                        "As long as this Equipment is attached to {}, {}",
                        with_indefinite_article(strip_indefinite_article(&attached.description())),
                        lowercase_first(display)
                    );
                }
                if matches!(&ability.payload, ironsmith_core::StaticAbilityPayload::Grants(_)) {
                    let display = describe_static_ability_with_subject(&inner, subject);
                    let display = display.trim().trim_end_matches('.');
                    if let Some((head, tail)) = display.split_once(". If you do, ")
                        && head.starts_with("You may cast ")
                        && !head.contains(" as long as ")
                        && !head.contains(" if ")
                    {
                        return format!(
                            "{head} if {}. If you do, {tail}",
                            lowercase_first(&describe_condition(condition))
                        );
                    }
                }
                if inner.enter_as_copy_as_enters().is_some() {
                    return format!(
                        "If {}, {}",
                        lowercase_first(&describe_condition(condition)),
                        lowercase_first(&describe_static_ability_with_subject(&inner, subject))
                    );
                }

                if let (
                    ironsmith_core::StaticAbilityPayload::RuleRestriction {
                        restriction,
                        additional_restrictions,
                        ..
                    },
                    Condition::AttachedToSourceMatches(property),
                ) = (&ability.payload, condition)
                    && additional_restrictions.is_empty()
                {
                    use crate::effect::Restriction;
                    let affected = match restriction {
                        Restriction::TurnFaceUp(filter)
                        | Restriction::Transform(filter)
                        | Restriction::AttackOrBlock(filter) => Some(filter),
                        _ => None,
                    };
                    if let Some(affected) = affected
                        && let [attachment] = affected.tagged_constraints.as_slice()
                        && matches!(attachment.tag.as_str(), "enchanted" | "equipped")
                        && attachment.relation
                            == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                    {
                        let mut domain = affected.clone();
                        domain.tagged_constraints.clear();
                        domain.zone = None;
                        let mut state = property.clone();
                        let orientation = state.face_down.take();
                        if orientation.is_some() && state == domain {
                            let subject = affected.description();
                            let clause = describe_restriction(restriction);
                            if let Some(tail) = clause.strip_prefix(&subject) {
                                let orientation = if orientation == Some(true) {
                                    "face down"
                                } else {
                                    "face up"
                                };
                                return format!("As long as {subject} is {orientation}, it{tail}");
                            }
                        }
                    }
                }
                if matches!(&ability.payload, ironsmith_core::StaticAbilityPayload::RuleRestriction { .. }) {
                    let restriction_text = describe_static_ability_with_subject(&inner, subject);
                    if matches!(condition, Condition::Not(_)) && restriction_text.contains(" unless ") {
                        return restriction_text;
                    }
                    // "Enchanted creature doesn't untap during its
                    // controller's untap step if this Aura has a net counter
                    // on it" (Merseine): the rule already states its gate.
                    if matches!(
                        &ability.payload,
                        ironsmith_core::StaticAbilityPayload::RuleRestriction {
                            restriction: crate::effect::Restriction::Untap(_),
                            ..
                        }
                    ) && restriction_text.contains(" untap step if ")
                    {
                        return restriction_text;
                    }
                    // "You can't play lands if this creature was cast this
                    // turn" (Rock Jockey): the source was cast and entered
                    // this turn, and the authored rule already states it.
                    if let Condition::And(left, right) = condition
                        && let (
                            Condition::TurnHistory(
                                ironsmith_core::TurnHistoryCondition::SourceWasCast { surface },
                            ),
                            Condition::TurnHistory(
                                ironsmith_core::TurnHistoryCondition::SourceEnteredBattlefieldThisTurn { .. },
                            ),
                        ) = (left.as_ref(), right.as_ref())
                        && restriction_text
                            .trim()
                            .trim_end_matches('.')
                            .to_ascii_lowercase()
                            .ends_with(&format!(
                                " if {} was cast this turn",
                                match surface {
                                    crate::target::SourceReferenceSurface::ThisPermanentType(noun)
                                        if !noun.starts_with("this ") =>
                                    {
                                        format!("this {noun}")
                                    }
                                    other => other.display_text(),
                                }
                                .to_ascii_lowercase()
                            ))
                    {
                        return restriction_text;
                    }
                    if let Condition::Not(positive) = condition
                        && matches!(positive.as_ref(), Condition::SourceAttackedOrBlockedThisTurn)
                    {
                        let condition = describe_condition(positive);
                        let condition = condition.strip_prefix(&format!("{subject} "))
                            .map(|tail| format!("it {tail}")).unwrap_or(condition);
                        return format!("{} unless {}",
                            describe_static_ability_with_subject(&inner, subject),
                            lowercase_first(&condition));
                    }
                    // "Players can't play lands as long as ten or more lands
                    // are on the battlefield" (Limited Resources): a global
                    // battlefield count trails a players' rule restriction.
                    let condition_text = lowercase_first(&describe_condition(condition));
                    let rule_text = capitalize_first(restriction_text.trim().trim_end_matches('.'));
                    if rule_text.starts_with("Players can't ")
                        && let Some(counted) = condition_text
                            .strip_prefix("there are ")
                            .and_then(|rest| rest.strip_suffix(" on the battlefield"))
                    {
                        return format!(
                            "{rule_text} as long as {counted} are on the battlefield"
                        );
                    }
                    // The condition's generic self-reference ("this source
                    // is attacking", Siege Behemoth) names this object.
                    let condition_text = normalize_ability_self_reference_surface(
                        &lowercase_first(&describe_condition(condition)),
                        subject,
                    );
                    return format!(
                        "As long as {}, {}",
                        condition_text,
                        lowercase_first(&describe_static_ability_with_subject(&inner, subject))
                    );
                }
                if let ironsmith_core::StaticAbilityPayload::LoyaltyAbilitiesAnyTime { filter } =
                    &ability.payload
                {
                    let condition_text = if let Condition::CountComparison {
                        count:
                            crate::static_abilities::AnthemCountExpression::MatchingFilter(
                                condition_filter,
                            ),
                        comparison: crate::effect::Comparison::GreaterThanOrEqual(1),
                        ..
                    } = condition
                    {
                        let mut scope = condition_filter.clone();
                        scope.source_surface = None;
                        if scope.zone == Some(Zone::Battlefield) {
                            scope.zone = None;
                        }
                        scope.entered_battlefield_this_turn = false;
                        if condition_filter.entered_battlefield_this_turn
                            && scope == ObjectFilter::source()
                        {
                            format!("{subject} entered this turn")
                        } else {
                            describe_condition(condition)
                        }
                    } else {
                        describe_condition(condition)
                    };
                    return format!(
                        "As long as {}, {}",
                        lowercase_first(&condition_text),
                        lowercase_first(&describe_loyalty_timing_permission(filter, subject))
                    );
                }
            }
            _ => {}
        }
    }
    if let Some(tax) = static_ability.block_cost_model()
        && !tax.is_attached_to_source()
        && tax.blockers() == &ObjectFilter::creature()
    {
        let mut attached = ObjectFilter::creature();
        attached.with_attached_object = Some(Box::new(ObjectFilter::source()));
        let attacker = if tax.attackers() == &attached {
            Some("Enchanted creature")
        } else if tax.attackers() == &ObjectFilter::source() {
            Some(subject)
        } else {
            None
        };
        if let Some(attacker) = attacker {
            return format!(
                "{attacker} can't be blocked unless defending player pays {} for each creature they control that's blocking it",
                describe_total_cost(tax.cost())
            );
        }
    }
    if let Some(ironsmith_core::StaticAbilityPayload::EntersWithCountersIfCondition {
        counter,
        count,
        condition: Condition::Not(condition),
        added_abilities,
        display,
        ..
    }) = static_ability.compiled_model().map(|model| &model.payload)
        && added_abilities.is_empty()
    {
        // An authored negative clause ("if you didn't cast it from your
        // hand") is the same negated condition in its printed polarity.
        if matches!(
            condition.as_ref(),
            Condition::TurnHistory(_)
        ) && display.contains("n't ")
        {
            return format!(
                "{subject} enters with {} on it if {}",
                describe_put_counter_phrase(count, *counter),
                display.trim().trim_end_matches('.')
            );
        }
        return format!(
            "{subject} enters with {} on it unless {}",
            describe_put_counter_phrase(count, *counter),
            lowercase_first(&describe_condition(condition))
        );
    }
    if let Some(ironsmith_core::StaticAbilityPayload::ConditionalAttackRequirement {
        trigger,
        required,
    }) = static_ability.compiled_model().map(|model| &model.payload)
    {
        let trigger_text = if trigger.source {
            "this creature".to_string()
        } else {
            with_indefinite_article(&trigger.description())
        };
        if required.source {
            return format!("If {trigger_text} attacks, this creature also attacks if able");
        }
        // "If a creature an opponent controls attacks, all creatures that
        // opponent controls attack if able" (War's Toll): the active player
        // is the controller named by the trigger.
        if required.controller == Some(PlayerFilter::Active) {
            let mut bare = required.clone();
            bare.controller = None;
            bare.zone = None;
            let owner = if trigger.controller == Some(PlayerFilter::Opponent) {
                "that opponent"
            } else {
                "that player"
            };
            return format!(
                "If {trigger_text} attacks, all {} {owner} controls attack if able",
                pluralize_noun_phrase(strip_leading_article(&bare.description()))
            );
        }
        return format!(
            "If {trigger_text} attacks, all {} attack if able",
            required.description()
        );
    }
    if let Some(ironsmith_core::StaticAbilityPayload::GoadMatching { filter }) =
        static_ability.compiled_model().map(|model| &model.payload)
    {
        let mut filter = filter.clone();
        let attached_surface = filter.tagged_constraints.iter().any(|constraint| {
            matches!(constraint.tag.as_str(), "enchanted" | "equipped")
                && matches!(
                    constraint.relation,
                    crate::filter::TaggedOpbjectRelation::IsTaggedObject
                )
        });
        if attached_surface
            && filter
                .with_attached_object
                .as_ref()
                .is_some_and(|inner| **inner == crate::target::ObjectFilter::source())
        {
            // Redundant runtime proof of this exact attachment must not print
            // as a second unrelated attachment condition.
            filter.with_attached_object = None;
        }
        let singular = filter.source || attached_surface;
        let relation = filter.power_relative_to_source.take();
        let mut affected = if attached_surface {
            // "Enchanted creature is goaded": the one attached object, never
            // a battlefield-wide count subject.
            filter.zone = None;
            capitalize_first(strip_leading_article(&filter.description()))
        } else {
            capitalize_first(&describe_count_filter_value_subject(&filter))
        };
        if relation == Some(ironsmith_core::SourcePowerRelation::LessThanSource) {
            affected.push_str(&format!(" with power less than {subject}'s power"));
        }
        return format!("{affected} {} goaded", if singular { "is" } else { "are" });
    }
    if let Some(tax) = static_ability.attack_cost_model() {
        let mut attackers = tax.attackers().clone();
        if attackers.zone == Some(crate::zone::Zone::Battlefield) {
            attackers.zone = None;
        }
        let attackers = capitalize_first(&describe_count_filter_value_subject(&attackers));
        let (cost, definition) = describe_total_cost_with_trailing_x_definition(tax.cost());
        let (target, per) = if tax.covers_planeswalkers() {
            (
                "you or planeswalkers you control",
                "for each of those creatures",
            )
        } else {
            ("you", "for each creature they control that's attacking you")
        };
        let mut text =
            format!("{attackers} can't attack {target} unless their controller pays {cost} {per}");
        if let Some(definition) = definition {
            text.push_str(&format!(", where {definition}"));
        }
        return text;
    }
    if let Some(ironsmith_core::StaticAbilityPayload::Conditional { ability, condition, .. }) =
        static_ability.compiled_model().map(|model| &model.payload)
        && let ironsmith_core::StaticAbilityPayload::DoubleDamageAmountReplacement {
            source_filter,
            target_player_filter,
            target_object_filter,
            factor,
            combat_only,
            noncombat_only,
            ..
        } = &ability.payload
        && *source_filter == ObjectFilter::default().you_control()
        && *target_player_filter == Some(PlayerFilter::Any)
        && *target_object_filter == Some(ObjectFilter::permanent())
        && matches!(factor, 2 | 3)
    {
        let multiplier = if *factor == 2 { "double" } else { "triple" };
        let damage = if *combat_only {
            "combat damage"
        } else if *noncombat_only {
            "noncombat damage"
        } else {
            "damage"
        };
        return format!(
            "As long as {}, if a source you control would deal {damage} to a permanent or player, it deals {multiplier} that damage to that permanent or player instead",
            lowercase_first(&describe_condition(condition))
        );
    }
    if let Some(ironsmith_core::StaticAbilityPayload::EntersWithCountersIfCondition {
        counter,
        count,
        condition: Condition::ThisSpellPaidLabel(label),
        added_abilities,
        ..
    }) = static_ability.compiled_model().map(|model| &model.payload)
        && label.kind == crate::cost::OptionalCostKind::Kicker
        && let Some(cost) = &label.discriminator
        && !added_abilities.is_empty()
    {
        let grants = added_abilities
            .iter()
            .map(|model| {
                let ability =
                    crate::static_abilities::StaticAbilityModelInterpreter::ability_from_model(
                        model,
                    );
                if let AbilityKind::Static(keyword) = &ability.kind
                    && keyword.is_keyword()
                {
                    keyword.display().to_ascii_lowercase()
                } else if let Some(keyword) = describe_keyword_ability(&ability) {
                    keyword.to_ascii_lowercase()
                } else {
                    format!(
                        "\"{}\"",
                        ironsmith_core::sentence_punctuation::close_sentence(
                            &describe_inline_ability(&ability)
                        )
                    )
                }
            })
            .collect::<Vec<_>>()
            .join(" and ");
        return format!(
            "If {} was kicked with its {cost} kicker, it enters with {} on it and with {grants}",
            lowercase_first(subject),
            describe_put_counter_phrase(count, *counter)
        );
    }
    if let Some(ironsmith_core::StaticAbilityPayload::AttachedAbilityGrant(grant)) =
        static_ability.compiled_model().map(|model| &model.payload)
        && grant.additional_abilities.is_empty()
        && let ironsmith_core::AbilityKind::Static(granted) = &grant.ability.kind
        && granted.id == Some(crate::static_abilities::StaticAbilityId::DoesntUntap)
        // These two print the grant's retained prose; an audit reads the
        // payload instead.
        && !ironsmith_core::semantic_audit::semantic_audit_active()
        && let Some(crate::effect::Condition::TurnHistory(
            ironsmith_core::TurnHistoryCondition::ObjectAttackedDuringControllersLastTurn(filter),
        )) = &grant.condition
        && ["enchanted", "equipped"]
            .iter()
            .any(|tag| *filter == ObjectFilter::tagged(*tag))
    {
        return format!(
            "{} if it attacked during its controller's last turn",
            grant.display.trim().trim_end_matches('.')
        );
    }
    if let Some(ironsmith_core::StaticAbilityPayload::AttachedAbilityGrant(grant)) =
        static_ability.compiled_model().map(|model| &model.payload)
        && grant.additional_abilities.is_empty()
        && let ironsmith_core::AbilityKind::Static(granted) = &grant.ability.kind
        && granted.id == Some(crate::static_abilities::StaticAbilityId::DoesntUntap)
        && !ironsmith_core::semantic_audit::semantic_audit_active()
        && let Some(crate::effect::Condition::ValueComparison {
            left,
            operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
            right,
        }) = &grant.condition
        && let (Value::CountersOn(spec, Some(counter)), Value::Fixed(1)) =
            (left.unhinted(), right.unhinted())
        && matches!(spec.base(), ChooseSpec::Tagged(tag) if tag.as_str() == "enchanted" || tag.as_str() == "equipped")
    {
        return format!(
            "{} if it has {} on it",
            grant.display.trim().trim_end_matches('.'),
            with_indefinite_article(&format!("{} counter", counter.description()))
        );
    }
    if let Some(ironsmith_core::StaticAbilityPayload::CharacteristicDefiningPt {
        power,
        toughness,
    }) = static_ability.compiled_model().map(|model| &model.payload)
    {
        let capitalized_subject = capitalize_first(subject);
        // Card names always form the Oracle possessive with "'s", including
        // names that already end in s ("Plague Rats's"). Ordinary nouns keep
        // the grammatical plural possessive supplied by `possessive_subject`.
        let uses_named_source_subject = power
            .has_surface_hint(ironsmith_core::ValueSurfaceHint::SourceNameSubject)
            || toughness.has_surface_hint(ironsmith_core::ValueSurfaceHint::SourceNameSubject);
        let possessive = if uses_named_source_subject {
            format!("{capitalized_subject}'s")
        } else {
            possessive_subject(&capitalized_subject)
        };
        let power_text = describe_value(power);
        if power.unhinted() == toughness.unhinted() {
            return format!("{possessive} power and toughness are each equal to {power_text}");
        }
        let offset = match toughness.unhinted() {
            Value::Add(left, right) if left.unhinted() == power.unhinted() => {
                match right.unhinted() {
                    Value::Fixed(offset) if *offset > 0 => Some(*offset),
                    _ => None,
                }
            }
            Value::Add(left, right) if right.unhinted() == power.unhinted() => {
                match left.unhinted() {
                    Value::Fixed(offset) if *offset > 0 => Some(*offset),
                    _ => None,
                }
            }
            _ => None,
        };
        if let Some(offset) = offset {
            return format!(
                "{possessive} power is equal to {power_text} and its toughness is equal to that number plus {offset}"
            );
        }
        if characteristic_value_is_source_power(power) {
            return format!(
                "{possessive} toughness is equal to {}",
                describe_value(toughness)
            );
        }
        if characteristic_value_is_source_toughness(toughness) {
            return format!("{possessive} power is equal to {power_text}");
        }
        let toughness_text = describe_value(toughness);
        // "its toughness is equal to their total toughness" (Sutured Ghoul)
        // / "7 minus that number" (Shapeshifter): the second clause refers
        // back to the first's set or number.
        let toughness_text = if let (Some(set), Some(toughness_set)) = (
            power_text.strip_prefix("the total power of "),
            toughness_text.strip_prefix("the total toughness of "),
        ) && set == toughness_set
        {
            "their total toughness".to_string()
        } else if toughness_text.contains(power_text.as_str()) && !power_text.is_empty() {
            toughness_text.replacen(power_text.as_str(), "that number", 1)
        } else {
            toughness_text
        };
        return format!(
            "{possessive} power is equal to {power_text} and its toughness is equal to {toughness_text}"
        );
    }
    if matches!(
        static_ability.compiled_model().map(|model| &model.payload),
        Some(ironsmith_core::StaticAbilityPayload::Companion(_))
    ) {
        if static_ability.id() != crate::static_abilities::StaticAbilityId::Companion {
            return static_ability.display();
        }
        return format!(
            "Companion — {}",
            capitalize_first(static_ability.display().trim())
        );
    }
    let authored_subject = static_ability.compiled_model().and_then(|model| {
        let ironsmith_core::StaticAbilityPayload::SelfSubjectSurface { surface } = &model.payload
        else {
            return None;
        };
        Some(surface.display_text())
    });
    // A bare "this" surface is the lowering's placeholder for a self-name
    // subject ("Etrata can't be blocked."), never an authored noun phrase.
    let authored_subject =
        authored_subject.filter(|surface| !surface.trim().eq_ignore_ascii_case("this"));
    let subject = authored_subject.as_deref().unwrap_or(subject);
    if let Some(ironsmith_core::StaticAbilityPayload::EntersWithCountersValue { counter, count }) =
        static_ability.compiled_model().map(|model| &model.payload)
    {
        return format!(
            "{} enters with {}",
            capitalize_first(subject),
            describe_as_enters_counter_phrase_on_it(count, *counter)
        );
    }
    // "Devour Food 3" (Feasting Hobbit): the source's own devour keyword is
    // printed as the bare keyword line, not "This creature has Devour ...".
    if let Some(model) = static_ability.compiled_model()
        && let ironsmith_core::StaticAbilityPayload::GrantObjectAbilityForFilter(grant) =
            &model.payload
        && grant.condition.is_none()
        && grant.additional_abilities.is_empty()
        && grant.filter == ObjectFilter::source()
        && grant.display.starts_with("Devour ")
        && !grant.display.contains(',')
        && !ironsmith_core::semantic_audit::semantic_audit_active()
    {
        return grant.display.clone();
    }
    // "Tapped creatures you control can block as though they were untapped"
    // (Masako the Humorless): a blocking permission reads as the recipients'
    // own predicate, not a quoted ability.
    if let Some(model) = static_ability.compiled_model()
        && let ironsmith_core::StaticAbilityPayload::GrantObjectAbilityForFilter(grant) =
            &model.payload
        && grant.condition.is_none()
        && grant.additional_abilities.is_empty()
        && crate::compiled_text::ast_render::granted_functions_on_battlefield(&grant.ability)
        && let ironsmith_core::AbilityKind::Static(granted) = &grant.ability.kind
        && granted.id == Some(crate::static_abilities::StaticAbilityId::CanBlockAsThoughUntapped)
    {
        let (grant_subject, singular) = crate::static_abilities::grant_subject_with_set_quantifier(
            &grant.filter,
            grant.set_quantifier_surface,
        );
        return if singular {
            format!(
                "{} can block as though it were untapped",
                capitalize_first(&grant_subject)
            )
        } else {
            format!(
                "{} can block as though they were untapped",
                capitalize_first(&grant_subject)
            )
        };
    }
    if let Some(model) = static_ability.compiled_model()
        && let ironsmith_core::StaticAbilityPayload::GrantObjectAbilityForFilter(grant) =
            &model.payload
        && grant.condition.is_none()
        && grant.additional_abilities.is_empty()
        && grant.set_quantifier_surface.is_none()
        && crate::compiled_text::ast_render::granted_functions_on_battlefield(&grant.ability)
        && matches!(
            &grant.ability.kind,
            ironsmith_core::AbilityKind::Triggered(_)
        )
    {
        let granted = crate::static_abilities::StaticAbilityModelInterpreter::ability_from_model(
            &grant.ability,
        );
        if model.label.eq_ignore_ascii_case("prowess")
            || match &granted.kind {
                AbilityKind::Triggered(triggered) => {
                    describe_structural_prowess_keyword(triggered).is_some()
                }
                AbilityKind::Static(static_ability) => {
                    static_ability.id() == crate::static_abilities::StaticAbilityId::Prowess
                }
                _ => false,
            }
        {
            let (grant_subject, _) =
                crate::static_abilities::grant_subject_with_set_quantifier(&grant.filter, None);
            return format!("{} have prowess", capitalize_first(&grant_subject));
        }
    }
    if let Some(ironsmith_core::StaticAbilityPayload::AsEntersEffectProgram {
        program,
        subject: authored_subject,
        also_turns_face_up,
        turns_face_up_only,
        uses_enters_with_counter_surface,
        transforms_into,
        transform_characteristics,
        presentation_label,
        entry_instead_surface,
    }) = static_ability.compiled_model().map(|model| &model.payload)
    {
        if let (Some(destination), Some(adjustment)) = (transforms_into, transform_characteristics) {
            use ironsmith_core::static_ability_model::TransformCharacteristicAdjustment as Adjustment;
            let body = match adjustment {
                Adjustment::CounterKind(kind) => format!("counters on it become {} counters instead", kind.description()),
                Adjustment::ColorsFromNamedActivationPayment(label) => format!("for each color of mana spent to {label} it, it becomes that color"),
            };
            return format!("As {authored_subject} transforms into {destination}, {body}");
        }
        if !also_turns_face_up
            && !turns_face_up_only
            && transforms_into.is_none()
            && matches!(presentation_label, Some(crate::ability::PresentationLabel::Keyword(crate::ability::PresentationKeyword::Riot)))
            && let Some(riot) = describe_structural_riot_program(program)
        {
            return riot;
        }
        if !also_turns_face_up
            && !turns_face_up_only
            && transforms_into.is_none()
            && let Some(keyword) =
                describe_structural_as_enters_keyword_program(program, presentation_label.as_ref())
        {
            return keyword;
        }
        if !also_turns_face_up
            && !turns_face_up_only
            && transforms_into.is_none()
            && !entry_instead_surface
            && presentation_label.is_none()
            && let Some(rendered) =
                describe_as_enters_exile_x_or_redirect_counter_program(program, authored_subject)
        {
            return rendered;
        }
        // "You may have this land enter tapped. If you do, you get two rad
        // counters." (Mariposa Military Base): the program opens with an
        // optional tap of the entering source, which makes it enter tapped.
        if !also_turns_face_up
            && !turns_face_up_only
            && transforms_into.is_none()
            && !entry_instead_surface
            && presentation_label.is_none()
            && program_opens_with_optional_self_tap(program)
        {
            let body = super::ast_render::describe_resolution_program(program);
            let body = body.trim().trim_end_matches('.');
            let rest = body.split_once(". ").map(|(_, rest)| rest);
            let head = format!("You may have {authored_subject} enter tapped");
            return match rest {
                Some(rest) if !rest.trim().is_empty() => format!("{head}. {rest}"),
                _ => head,
            };
        }
        if !also_turns_face_up
            && !turns_face_up_only
            && transforms_into.is_none()
            && !entry_instead_surface
            && presentation_label.is_none()
            && *uses_enters_with_counter_surface
            && let Some(rendered) = describe_discarded_keyword_entry_counters(
                program,
                &format!("As {authored_subject} enters"),
            )
        {
            return rendered;
        }
        let timing = if let Some(destination) = transforms_into {
            format!("As {authored_subject} transforms into {destination}")
        } else if *turns_face_up_only {
            format!("As {authored_subject} is turned face up")
        } else if *also_turns_face_up {
            format!("As {authored_subject} enters or is turned face up")
        } else {
            format!("As {authored_subject} enters")
        };
        // "As this creature transforms into Olag, ... cards exiled with it":
        // the transforming permanent is the antecedent "it".
        let render_body = || {
            with_entering_source_as_it(|| super::ast_render::describe_resolution_program(program))
        };
        let mut body = lowercase_first(
            if transforms_into.is_some() {
                crate::compiled_text::with_linked_exile_source_as_it(render_body)
            } else {
                render_body()
            }
            .trim()
            .trim_end_matches('.'),
        );
        if let Some(choice) = body.strip_prefix("you choose ") {
            body = format!("choose {choice}");
        }
        if *uses_enters_with_counter_surface {
            body = restore_as_enters_with_counter_surface(program, &body, authored_subject);
        }
        let line = if *entry_instead_surface && !body.is_empty() {
            // CR 614.1c: "If this land would enter, instead <program>, then
            // put this land onto the battlefield" (Sheltered Valley).
            format!(
                "If {authored_subject} would enter, instead {body}, then put {authored_subject} onto the battlefield"
            )
        } else if body.is_empty() {
            timing
        } else {
            format!("{timing}, {body}")
        };
        return presentation_label
            .as_ref()
            .and_then(crate::ability::PresentationLabel::display_prefix)
            .map(|label| format!("{label} — {line}"))
            .unwrap_or(line);
    }
    if let Some(rendered) = describe_exile_would_die_with_follow_up(static_ability) {
        return rendered;
    }
    if let Some(spec) = static_ability.conditional_spell_keyword_spec() {
        return describe_conditional_spell_keyword_spec(spec);
    }
    if static_ability.id() == crate::static_abilities::StaticAbilityId::ChooseColorAsEnters {
        let count = static_ability
            .color_choice_as_enters()
            .map_or(1, |choice| choice.count);
        let mut line = if count > 1 {
            let number = ironsmith_core::cardinal_word(count).unwrap_or_else(|| count.to_string());
            format!("As {subject} enters, choose {number} colors")
        } else {
            format!("As {subject} enters, choose a color")
        };
        if let Some(excluded) = static_ability
            .color_choice_as_enters()
            .and_then(|choice| choice.excluded)
        {
            line.push_str(" other than ");
            line.push_str(excluded.name());
        }
        return line;
    }
    if static_ability.id() == crate::static_abilities::StaticAbilityId::AttachedAbilityGrant
        && let Some(attached_subject) = match subject {
            "this Aura" => Some(capitalize_first(
                &ironsmith_core::filter_model::enchanted_object_reference("permanent"),
            )),
            "this Equipment" => Some("Equipped creature".to_string()),
            "this Fortification" => Some("Fortified land".to_string()),
            _ => None,
        }
        && let Some(Ability {
            kind: AbilityKind::Static(granted),
            ..
        }) = static_ability.granted_inline_ability()
    {
        if granted.id() == crate::static_abilities::StaticAbilityId::Unblockable {
            // A wrapped attached condition ("As long as enchanted creature is
            // attacking alone, it can't be blocked" — Security Bypass) must
            // keep its condition.
            if let Some(ironsmith_core::StaticAbilityPayload::Conditional { condition, .. }) =
                static_ability.compiled_model().map(|model| &model.payload)
            {
                let condition_text = match condition {
                    Condition::AttachedToSourceMatches(filter) => {
                        let tag = if attached_subject.starts_with("Equipped") {
                            crate::TagKey::from("equipped")
                        } else {
                            crate::TagKey::from("enchanted")
                        };
                        super::normalize_common::describe_attached_object_type_condition(
                            &tag, filter,
                        )
                        .unwrap_or_else(|| describe_condition(condition))
                    }
                    _ => describe_condition(condition),
                };
                return format!(
                    "As long as {}, it can't be blocked",
                    lowercase_first(&condition_text)
                );
            }
            return format!("{attached_subject} can't be blocked");
        }
        let grant_display = static_ability
            .display()
            .trim()
            .trim_end_matches('.')
            .to_string();
        let keyword = granted
            .display()
            .trim()
            .trim_end_matches('.')
            .to_ascii_lowercase();
        if granted.is_keyword() && grant_display.eq_ignore_ascii_case(&keyword) {
            return format!("{attached_subject} has {keyword}");
        }
    }

    // Rules text granted by an Aura, Equipment, or Fortification is quoted in
    // Oracle text. Keep keyword grants unquoted above, but restore the quotes
    // for an exact executable activated or triggered ability even when it is
    // the only granted ability on the line.
    if static_ability.id() == crate::static_abilities::StaticAbilityId::AttachedAbilityGrant
        && let Some(granted) = static_ability.granted_inline_ability()
        && matches!(
            &granted.kind,
            AbilityKind::Activated(_) | AbilityKind::Triggered(_)
        )
    {
        let display = static_ability.display();
        let trimmed = display.trim().trim_end_matches('.');
        if !trimmed.contains('"') {
            for delimiter in [" has ", " have "] {
                if let Some((grant_subject, _body)) = trimmed.split_once(delimiter) {
                    let typed_body = describe_inline_ability(granted);
                    let body = typed_body.trim().trim_end_matches('.');
                    if !grant_subject.is_empty() && !body.is_empty() {
                        // An emblem's quoted rule already closes the sentence
                        // with its own period (Teferi's Talent).
                        let terminal = if body.ends_with('?')
                            || body.ends_with('!')
                            || crate::static_abilities::ability_reading_ends_with_quotation(granted)
                        {
                            ""
                        } else {
                            "."
                        };
                        let grant_text = format!(
                            "{}{}\"{body}{terminal}\"",
                            capitalize_first(grant_subject),
                            delimiter
                        );
                        if let Some(ironsmith_core::StaticAbilityPayload::AttachedAbilityGrant(model)) =
                            static_ability.compiled_model().map(|model| &model.payload)
                            && let Some(condition) = &model.condition
                        {
                            let condition_text =
                                if let Condition::AttachedToSourceMatches(filter) = condition {
                                    let tag = if grant_subject.to_ascii_lowercase().starts_with("enchanted") {
                                        Some(crate::TagKey::from("enchanted"))
                                    } else if grant_subject.to_ascii_lowercase().starts_with("equipped") {
                                        Some(crate::TagKey::from("equipped"))
                                    } else {
                                        None
                                    };
                                    tag.as_ref()
                                        .and_then(|tag| super::normalize_common::describe_attached_object_type_condition(tag, filter))
                                        .unwrap_or_else(|| describe_condition(condition))
                                } else {
                                    describe_condition(condition)
                                };
                            return format!(
                                "As long as {}, {}",
                                lowercase_first(&condition_text),
                                lowercase_first(&grant_text)
                            );
                        }
                        return grant_text;
                    }
                }
            }
        }
    }

    if static_ability.id() == crate::static_abilities::StaticAbilityId::CantHaveCountersPlaced {
        return format!(
            "{} can't have counters put on it",
            capitalize_first(subject)
        );
    }

    let rendered = restore_modeled_value_surface(static_ability, static_ability.display());
    let trimmed = rendered.trim();
    if trimmed.is_empty() {
        return rendered;
    }
    let static_display = trimmed.trim_end_matches('.').to_ascii_lowercase();
    if static_ability.id() == crate::static_abilities::StaticAbilityId::GrantAbility
        && matches!(
            static_display.as_str(),
            "creatures have blocks each combat if able"
                | "all creatures have blocks each combat if able"
        )
    {
        return format!("All creatures able to block {subject} do so");
    }
    if trimmed.starts_with("This spell ") || trimmed.starts_with("this spell ") {
        return trimmed.to_string();
    }
    if trimmed.starts_with("This card ") || trimmed.starts_with("this card ") {
        return capitalize_first(trimmed);
    }
    if !subject.starts_with("this ") {
        if let Some(rest) = trimmed.strip_prefix("As this enters") {
            return format!("As {subject} enters{rest}");
        }
        if let Some(rest) = trimmed.strip_prefix("as this enters") {
            return format!("As {subject} enters{rest}");
        }
    }
    if trimmed.starts_with("Cards in ")
        || trimmed.starts_with("Each ")
        || ((trimmed.contains(" cards in your graveyard") || trimmed.contains(" cards in your hand"))
            && trimmed.contains(" have ")
            && !trimmed.contains(" can't ")
            && !trimmed.contains(" cost "))
    {
        if let Some(body) = trimmed.strip_suffix(" as long as it's your turn") {
            return format!("During your turn, {}", lowercase_first(body));
        }
        return trimmed.to_string();
    }

    let capitalized_subject = capitalize_first(subject);
    let typed_self_subject = matches!(
        subject,
        "this Aura"
            | "this Class"
            | "this Equipment"
            | "this Fortification"
            | "this Saga"
            | "this Siege"
            | "this Vehicle"
    );
    let names_own_ability = static_ability.compiled_model().is_some_and(|model| {
        matches!(
            &model.payload,
            ironsmith_core::StaticAbilityPayload::ActivatedAbilityCostReduction { filter, .. }
                | ironsmith_core::StaticAbilityPayload::ActivatedAbilityCostIncrease { filter, .. }
                if filter.source
        )
    });
    let mut line = if let Some(rest) = trimmed.strip_prefix("This ") {
        // "This ability costs {1} less to activate": a cost change bound to
        // its own ability names that ability, not the card's object subject.
        if names_own_ability {
            trimmed.to_string()
        } else if typed_self_subject
            && let Some(tail) = ["creature", "permanent", "artifact", "enchantment", "land"]
                .into_iter()
                .find_map(|generic| {
                    rest.strip_prefix(generic)
                        .filter(|tail| tail.starts_with(' ') || tail.starts_with("'s"))
                })
        {
            format!("{capitalized_subject}{tail}")
        } else if let Some(subject_kind) = subject.strip_prefix("this ")
            && let Some(tail) = rest.strip_prefix(subject_kind)
            && tail.starts_with(' ')
        {
            format!("{capitalized_subject}{tail}")
        } else if !subject.starts_with("this ")
            && let Some(tail) = [
                "artifact",
                "battle",
                "card",
                "creature",
                "enchantment",
                "land",
                "permanent",
                "planeswalker",
                "source",
                "spell",
            ]
            .into_iter()
            .find_map(|generic| {
                rest.strip_prefix(generic)
                    .filter(|tail| tail.starts_with(' ') || tail.starts_with("'s"))
            })
        {
            format!("{capitalized_subject}{tail}")
        } else {
            format!("{capitalized_subject} {rest}")
        }
    } else if names_own_ability && trimmed.starts_with("this ") {
        capitalize_first(trimmed)
    } else if let Some(rest) = trimmed.strip_prefix("this ") {
        // A generic self-reference noun ("this source is ...") names the
        // same object as the card's own subject; don't stack both nouns.
        // "This token can't be enchanted." (Tetravus's token) is the same
        // self-reference as the token's own subject.
        if let Some(tail) = ["creature", "permanent", "source", "token"]
            .into_iter()
            .find_map(|generic| {
                rest.strip_prefix(generic)
                    .filter(|tail| tail.starts_with(' ') || tail.starts_with("'s"))
            })
        {
            format!("{subject}{tail}")
        } else {
            format!("{subject} {rest}")
        }
    } else if let Some(rest) = trimmed.strip_prefix("Attacks ") {
        format!("{capitalized_subject} attacks {rest}")
    } else if let Some(rest) = trimmed.strip_prefix("attacks ") {
        format!("{subject} attacks {rest}")
    } else if let Some(rest) = trimmed.strip_prefix("Enters ") {
        format!("{capitalized_subject} enters {rest}")
    } else if let Some(rest) = trimmed.strip_prefix("enters ") {
        format!("{subject} enters {rest}")
    } else if let Some(rest) = trimmed.strip_prefix("Escapes ") {
        format!("{capitalized_subject} escapes {rest}")
    } else if let Some(rest) = trimmed.strip_prefix("escapes ") {
        format!("{subject} escapes {rest}")
    } else if let Some(rest) = trimmed.strip_prefix("Can't ") {
        format!("{capitalized_subject} can't {rest}")
    } else if let Some(rest) = trimmed.strip_prefix("can't ") {
        format!("{subject} can't {rest}")
    } else {
        normalize_ability_self_reference_surface(trimmed, subject)
    };

    if let Some((ability_subject, predicate)) = line.rsplit_once(" has ") {
        // Keyword case applies to the granted predicate only, not to a
        // following rules sentence ("... protection from the chosen color.
        // This effect doesn't remove Auras and Equipment ...", Benevolent
        // Blessing).
        let predicate_body = predicate.trim_end_matches('.');
        let normalized = match predicate_body.split_once(". ") {
            Some((granted, rider)) => {
                format!("{}. {rider}", normalize_keyword_predicate_case(granted))
            }
            None => normalize_keyword_predicate_case(predicate_body),
        };
        let verb = if subject_text_uses_have(ability_subject) {
            "have"
        } else {
            "has"
        };
        if let Some(keyword) = normalized.strip_suffix(" as long as it's your turn") {
            return format!(
                "During your turn, {} {verb} {keyword}",
                lowercase_first(ability_subject)
            );
        }
        if normalized != predicate || verb != "has" {
            line = format!("{ability_subject} {verb} {normalized}");
        }
    }

    if let Some(rest) = line.strip_prefix("This creature has ")
        && let Some(keyword) = rest.strip_suffix(" as long as it's your turn")
    {
        return format!(
            "During your turn, this creature has {}",
            lowercase_first(keyword)
        );
    }
    if let Some(rest) = line.strip_prefix("During your turn, this creature has ")
        && rest.to_ascii_lowercase().starts_with("prevent ")
    {
        return format!("During your turn, {}", lowercase_first(rest));
    }
    if let Some(rest) = line.strip_prefix("This creature gets ")
        && let Some(pump) = rest.strip_suffix(" as long as it's your turn")
    {
        return format!("During your turn, this creature gets {pump}");
    }

    line
}

#[cfg(test)]
#[test]
fn characteristic_defining_single_axis_omits_the_unchanged_axis() {
    let power_only = crate::static_abilities::StaticAbility::from_model(
        crate::static_abilities::CompiledStaticAbility::characteristic_defining_pt(
            Value::PartySize(PlayerFilter::You),
            Value::SourceToughness,
        ),
    );
    assert_eq!(
        describe_static_ability_with_subject(&power_only, "this creature"),
        "This creature's power is equal to the number of creatures in your party"
    );

    let toughness_only = crate::static_abilities::StaticAbility::from_model(
        crate::static_abilities::CompiledStaticAbility::characteristic_defining_pt(
            Value::PowerOf(Box::new(ChooseSpec::Source)),
            Value::Fixed(5),
        ),
    );
    assert_eq!(
        describe_static_ability_with_subject(&toughness_only, "this creature"),
        "This creature's toughness is equal to 5"
    );
}

#[cfg(test)]
#[test]
fn named_battlefield_count_characteristic_uses_the_typed_value_on_the_public_route() {
    let oracle = "Plague Rats's power and toughness are each equal to the number of creatures named Plague Rats on the battlefield.";
    let definition = crate::compiler_test_support::CardDefinitionBuilder::new(
        crate::ids::CardId::new(),
        "Plague Rats",
    )
    .card_types(vec![CardType::Creature])
    .subtypes(vec![crate::types::Subtype::Rat])
    .power_toughness(crate::card::PowerToughness::new(
        crate::card::PtValue::Star,
        crate::card::PtValue::Star,
    ))
    .parse_text(oracle)
    .expect("named characteristic count should compile");

    let [ability] = definition.abilities.as_slice() else {
        panic!(
            "expected one characteristic ability: {:#?}",
            definition.abilities
        )
    };
    let AbilityKind::Static(static_ability) = &ability.kind else {
        panic!("expected a static characteristic ability: {ability:#?}")
    };
    let model = static_ability
        .compiled_model()
        .unwrap_or_else(|| panic!("characteristic ability lost its compiled model: {ability:#?}"));
    assert!(
        matches!(
            model.payload,
            ironsmith_core::StaticAbilityPayload::CharacteristicDefiningPt { .. }
        ),
        "unexpected characteristic payload: {:#?}",
        model.payload
    );
    assert!(
        static_ability.prefers_card_name_subject(),
        "named-source surface hint was lost: {model:#?}"
    );
    assert_eq!(
        describe_static_ability_with_subject(static_ability, "Plague Rats"),
        oracle.trim_end_matches('.')
    );
    assert_eq!(
        super::abilities_and_costs::describe_ability(1, ability, "Plague Rats", true),
        vec![format!(
            "Static ability 1: {}",
            oracle.trim_end_matches('.')
        )]
    );
    assert_eq!(
        crate::compiled_text::debug_compiled_lines(&definition),
        vec![oracle.to_string()]
    );

    assert_eq!(
        crate::compiled_text::compiled_text_lines(&definition).join("\n"),
        oracle
    );
}

/// Replace value debug placeholders emitted by runtime-owned ability labels
/// with the canonical compiled-text description of the same typed value.
///
/// Dynamic entry-counter and anthem abilities still execute in the engine,
/// but their rich surface vocabulary belongs to this crate. After the parser
/// migration the lightweight runtime display deliberately renders a `Value`
/// with its compact debug shape; allowing that placeholder to escape here
/// produced text such as `where X is SurfaceHinted { value: Count, hints: }`.
/// Match only payload fields whose identity is proven by the compiled model,
/// leaving unrelated authored text and nested quoted abilities untouched.
pub(crate) fn restore_modeled_value_surface(
    static_ability: &crate::static_abilities::StaticAbility,
    mut rendered: String,
) -> String {
    fn replace_value(rendered: &mut String, value: &Value) {
        let debug = format!("{value:?}");
        if rendered.contains(&debug) {
            *rendered = rendered.replace(&debug, &describe_value(value));
            return;
        }

        // Signed anthem labels render the sign in the P/T pair and only
        // the inner basis in the where-X clause.
        if let Value::Scaled(inner, _) | Value::SurfaceHinted { value: inner, .. } = value {
            replace_value(rendered, inner);
        }

        // Runtime-owned labels intentionally use a compact debug formatter
        // for dynamic values. Match the variant as well as the wrapper so a
        // model-proven Count cannot replace an unrelated Add placeholder in
        // a multi-value ability.
        let unhinted_debug = format!("{:?}", value.unhinted());
        let variant = unhinted_debug
            .split(['(', ' ', '{'])
            .next()
            .unwrap_or(unhinted_debug.as_str());
        let compact_prefix = format!("SurfaceHinted {{ value: {variant}");
        let compact_suffix = ", hints: }";
        while let Some(start) = rendered.find(&compact_prefix) {
            let Some(relative_end) = rendered[start..].find(compact_suffix) else {
                break;
            };
            let end = start + relative_end + compact_suffix.len();
            rendered.replace_range(start..end, &describe_value(value));
        }
    }

    fn replace_condition(rendered: &mut String, condition: &Condition) {
        let debug = format!("{condition:?}");
        if rendered.contains(&debug) {
            *rendered = rendered.replace(&debug, &describe_condition(condition));
        }
    }

    fn restore_for_each_cost_modifier(
        rendered: &mut String,
        value: &Value,
        unit: &str,
        direction: &str,
    ) {
        fn singularize_first_word(phrase: &str) -> String {
            let Some((first, rest)) = phrase.split_once(' ') else {
                return phrase.strip_suffix('s').unwrap_or(phrase).to_string();
            };
            let singular = first
                .strip_suffix("ies")
                .map(|stem| format!("{stem}y"))
                .or_else(|| first.strip_suffix('s').map(str::to_string))
                .unwrap_or_else(|| first.to_string());
            format!("{singular} {rest}")
        }
        fn legacy_for_each_surface(value: &Value) -> Option<(i32, String)> {
            fn factor(value: &Value) -> Option<(i32, &Value)> {
                match value {
                    Value::SurfaceHinted { value, hints }
                        if hints.contains(&ironsmith_core::ValueSurfaceHint::ForEach) =>
                    {
                        Some((1, value.unhinted()))
                    }
                    Value::Scaled(inner, multiplier) if *multiplier > 0 => {
                        let (inner_multiplier, basis) = factor(inner)?;
                        Some((inner_multiplier.checked_mul(*multiplier)?, basis))
                    }
                    Value::Add(left, right) if left == right => {
                        let (multiplier, basis) = factor(left)?;
                        Some((multiplier.checked_mul(2)?, basis))
                    }
                    _ => None,
                }
            }
            // A life total delta is counted one life at a time: "{1} less to
            // cast for each 1 life your opponents have lost this turn".
            if let Value::LifeLostThisTurn(player) = value.unhinted() {
                let basis = match player {
                    PlayerFilter::You => "1 life you've lost this turn".to_string(),
                    PlayerFilter::Opponent => {
                        "1 life your opponents have lost this turn".to_string()
                    }
                    other => format!(
                        "1 life {} has lost this turn",
                        describe_player_filter(other)
                    ),
                };
                return Some((1, basis));
            }
            let (multiplier, basis) = factor(value)?;
            let described = describe_value(basis);
            let basis = if let Some(counted) = described.strip_prefix("the number of ") {
                singularize_first_word(counted)
            } else if let Some(history) = described.strip_prefix("the amount of life ") {
                format!("1 life {history}")
            } else {
                return None;
            };
            Some((multiplier, basis))
        }
        fn collect_clauses(value: &Value, clauses: &mut Vec<(i32, String)>) -> Option<()> {
            if let Some(clause) = describe_for_each_multiplier_and_basis(value)
                .or_else(|| legacy_for_each_surface(value))
            {
                clauses.push(clause);
                return Some(());
            }
            let Value::Add(left, right) = value else {
                return None;
            };
            collect_clauses(left, clauses)?;
            collect_clauses(right, clauses)
        }
        let marker = format!("{unit} {direction} to cast");
        if !rendered.contains(&marker) || rendered.contains(" for each ") {
            return;
        }
        if let Some((multiplier, basis)) =
            describe_for_each_multiplier_and_basis(value).or_else(|| legacy_for_each_surface(value))
        {
            let repeated_unit = if unit == "{X}" {
                format!("{{{multiplier}}}")
            } else {
                unit.repeat(multiplier.max(1) as usize)
            };
            *rendered = rendered.replace(
                &marker,
                &format!("{repeated_unit} {direction} to cast for each {basis}"),
            );
            return;
        }
        let mut clauses = Vec::new();
        if collect_clauses(value, &mut clauses).is_none() || clauses.len() < 2 {
            return;
        }
        let replacement = clauses
            .into_iter()
            .map(|(multiplier, basis)| {
                let repeated_unit = if unit == "{X}" {
                    format!("{{{multiplier}}}")
                } else {
                    unit.repeat(multiplier.max(1) as usize)
                };
                format!("{repeated_unit} {direction} to cast for each {basis}")
            })
            .collect::<Vec<_>>()
            .join(" and ");
        *rendered = rendered.replace(&marker, &replacement);
    }

    /// "+2/+0 for every seven cards in your graveyard": a positive multiple of
    /// a counted set divided by a fixed group size, rounded down.
    fn describe_for_every_multiplier_and_basis(value: &Value) -> Option<(i32, String)> {
        let (multiplier, divided) = match value.unhinted() {
            Value::Scaled(inner, factor) if *factor > 0 => (*factor, inner.unhinted()),
            other => (1, other),
        };
        let Value::DividedRoundedDown(counted, divisor) = divided else {
            return None;
        };
        if !matches!(counted.unhinted(), Value::Count(_)) || *divisor < 2 {
            return None;
        }
        let counted = describe_value(counted);
        let objects = counted.strip_prefix("the number of ")?;
        let group = small_number_word(*divisor as u32)?;
        Some((multiplier, format!("{group} {objects}")))
    }

    fn restore_for_each_anthem(rendered: &mut String, anthem: &ironsmith_core::Anthem) {
        fn signed(value: i32) -> String {
            if value >= 0 {
                format!("+{value}")
            } else {
                value.to_string()
            }
        }

        fn replace_where_x_tail(rendered: &mut String, old_pt: &str, new_pt: String) {
            let Some(where_x) = rendered.rfind(", where X is ") else {
                return;
            };
            let head = &rendered[..where_x];
            if !head.ends_with(old_pt) {
                return;
            }
            let start = where_x - old_pt.len();
            rendered.replace_range(start.., &new_pt);
        }

        match (&anthem.power, &anthem.toughness) {
            (
                ironsmith_core::AnthemValue::Dynamic(power),
                ironsmith_core::AnthemValue::Dynamic(toughness),
            ) if power == toughness => {
                if let Some((multiplier, basis)) = describe_for_each_multiplier_and_basis(power) {
                    replace_where_x_tail(
                        rendered,
                        "+X/+X",
                        format!("+{multiplier}/+{multiplier} for each {basis}"),
                    );
                }
            }
            (
                ironsmith_core::AnthemValue::Dynamic(power),
                ironsmith_core::AnthemValue::Fixed(toughness),
            ) => {
                if let Some((multiplier, basis)) = describe_for_each_multiplier_and_basis(power) {
                    replace_where_x_tail(
                        rendered,
                        &format!("+X/{}", signed(*toughness)),
                        format!("+{multiplier}/{} for each {basis}", signed(*toughness)),
                    );
                } else if let Some((multiplier, basis)) = describe_for_every_multiplier_and_basis(power)
                {
                    replace_where_x_tail(
                        rendered,
                        &format!("+X/{}", signed(*toughness)),
                        format!("+{multiplier}/{} for every {basis}", signed(*toughness)),
                    );
                }
            }
            (
                ironsmith_core::AnthemValue::Fixed(power),
                ironsmith_core::AnthemValue::Dynamic(toughness),
            ) => {
                if let Some((multiplier, basis)) = describe_for_each_multiplier_and_basis(toughness)
                {
                    replace_where_x_tail(
                        rendered,
                        &format!("{}/+X", signed(*power)),
                        format!("{}/+{multiplier} for each {basis}", signed(*power)),
                    );
                }
            }
            _ => {}
        }
    }

    let Some(model) = static_ability.compiled_model() else {
        return rendered;
    };
    match &model.payload {
        ironsmith_core::StaticAbilityPayload::EntersWithCountersValue { count, .. }
        | ironsmith_core::StaticAbilityPayload::EntersWithCountersIfCondition { count, .. } => {
            replace_value(&mut rendered, count)
        }
        ironsmith_core::StaticAbilityPayload::EntersWithCountersAndSubtypesForFilter {
            count,
            count_condition,
            otherwise_count,
            ..
        } => {
            replace_value(&mut rendered, count);
            if let Some(condition) = count_condition {
                replace_condition(&mut rendered, condition);
            }
            if let Some(otherwise_count) = otherwise_count {
                replace_value(&mut rendered, otherwise_count);
            }
        }
        ironsmith_core::StaticAbilityPayload::Anthem(anthem) => {
            restore_for_each_anthem(&mut rendered, anthem);
            if let ironsmith_core::AnthemValue::Dynamic(value) = &anthem.power {
                replace_value(&mut rendered, value);
            }
            if let ironsmith_core::AnthemValue::Dynamic(value) = &anthem.toughness {
                replace_value(&mut rendered, value);
            }
            if let Some(condition) = &anthem.condition {
                replace_condition(&mut rendered, condition);
            }
        }
        ironsmith_core::StaticAbilityPayload::CostReduction(reduction) => {
            restore_for_each_cost_modifier(&mut rendered, &reduction.amount, "{X}", "less");
        }
        ironsmith_core::StaticAbilityPayload::ThisSpellCostReduction(reduction) => {
            restore_for_each_cost_modifier(&mut rendered, &reduction.amount, "{X}", "less");
        }
        ironsmith_core::StaticAbilityPayload::ThisSpellCostReductionManaCost(reduction) => {
            if let Some(repetitions) = &reduction.repetitions {
                restore_for_each_cost_modifier(
                    &mut rendered,
                    repetitions,
                    &reduction.cost.to_oracle(),
                    "less",
                );
            }
        }
        ironsmith_core::StaticAbilityPayload::CostReductionManaCost(reduction) => {
            if let Some(repetitions) = &reduction.repetitions {
                restore_for_each_cost_modifier(
                    &mut rendered,
                    repetitions,
                    &reduction.cost.to_oracle(),
                    "less",
                );
            }
        }
        ironsmith_core::StaticAbilityPayload::CostIncrease(increase) => {
            restore_for_each_cost_modifier(&mut rendered, &increase.amount, "{X}", "more");
        }
        ironsmith_core::StaticAbilityPayload::ActivatedAbilityCostIncrease { increase, .. } => {
            let cost = describe_total_cost(increase);
            if !cost.is_empty() && !cost.contains("Effect") {
                let prefix = "cost an additional \"";
                let suffix = "\" to activate";
                if let Some(start) = rendered.find(prefix)
                    && let Some(relative_end) = rendered[start + prefix.len()..].find(suffix)
                {
                    let value_start = start + prefix.len();
                    let value_end = value_start + relative_end;
                    rendered.replace_range(value_start..value_end, &cost);
                }
            }
        }
        ironsmith_core::StaticAbilityPayload::GrantObjectAbilityForFilter(grant)
            if grant.derived_ability_display =>
        {
            let granted =
                crate::static_abilities::StaticAbilityModelInterpreter::ability_from_model(
                    &grant.ability,
                );
            // "For each creature you control with no abilities, you may have
            // that creature assign its combat damage as though it weren't
            // blocked" (Ruxa, Patient Professor): a per-creature damage
            // option, printed as its own rule rather than a quoted grant.
            if grant.condition.is_none()
                && let AbilityKind::Static(granted_static) = &granted.kind
                && granted_static.id()
                    == crate::static_abilities::StaticAbilityId::MayAssignDamageAsUnblocked
            {
                let description = grant.filter.description();
                let noun = strip_leading_article(&description);
                if noun.starts_with("creature") {
                    rendered = format!(
                        "For each {noun}, you may have that creature assign its combat damage as though it weren't blocked"
                    );
                }
            }
            if let Some(keyword) = describe_keyword_ability(&granted)
                && keyword.starts_with("Ward—")
                && !keyword.contains("Effect")
            {
                let (grant_subject, singular) =
                    crate::static_abilities::grant_subject_with_set_quantifier(
                        &grant.filter,
                        grant.set_quantifier_surface,
                    );
                let verb = if singular { "has" } else { "have" };
                rendered = format!("{} {verb} \"{keyword}.\"", capitalize_first(&grant_subject));
            }
        }
        ironsmith_core::StaticAbilityPayload::Grants(spec) => {
            if let ironsmith_core::Grantable::DerivedAlternativeCast(
                ironsmith_core::DerivedAlternativeCast::GraveyardCastFromCardManaCost {
                    additional_costs,
                    ..
                },
            ) = &spec.grantable
                && !additional_costs.is_empty()
            {
                let additional = describe_additional_costs(additional_costs);
                let additional = [
                    ("sacrifice ", "sacrificing "),
                    ("exile ", "exiling "),
                    ("discard ", "discarding "),
                    ("pay ", "paying "),
                    ("reveal ", "revealing "),
                    ("return ", "returning "),
                    ("tap ", "tapping "),
                    ("remove ", "removing "),
                    ("put ", "putting "),
                ]
                .into_iter()
                .find_map(|(verb, gerund)| {
                    additional
                        .strip_prefix(verb)
                        .map(|rest| format!("{gerund}{rest}"))
                })
                .unwrap_or(additional);
                let is_placeholder_cost = |text: &str| {
                    text.contains("Effect") || text.contains("Perform the stated effect")
                };
                // The structural stand-in for a cost without its own wording
                // is not a stable string, so anchor on the `plus` join and
                // rewrite whatever follows it to the end of the sentence.
                const MANA_COST_JOIN: &str = "by paying its mana cost plus ";
                if !additional.is_empty()
                    && !is_placeholder_cost(&additional)
                    && let Some(index) = rendered.find(MANA_COST_JOIN)
                {
                    let tail = rendered[index + MANA_COST_JOIN.len()..].trim_end_matches('.');
                    if !tail.contains(". ") {
                        let terminal = if rendered.ends_with('.') { "." } else { "" };
                        rendered = format!(
                            "{}by {additional} in addition to paying its other costs{terminal}",
                            &rendered[..index]
                        );
                    }
                }
            }
        }
        ironsmith_core::StaticAbilityPayload::Conditional { condition, .. } => {
            replace_condition(&mut rendered, condition);
        }
        ironsmith_core::StaticAbilityPayload::GrantObjectAbilityForFilter(grant) => {
            if let Some(condition) = &grant.condition {
                replace_condition(&mut rendered, condition);
            }
        }
        _ => {}
    }
    rendered
}

#[cfg(test)]
#[test]
fn dynamic_entry_counter_value_uses_typed_text_instead_of_runtime_debug() {
    let count = Value::LifeTotal(PlayerFilter::You)
        .with_surface_hint(ironsmith_core::ValueSurfaceHint::WhereXIs);
    let model = crate::static_abilities::CompiledStaticAbility::enters_with_counters_value(
        CounterType::Charge,
        count,
    );
    let ability = crate::static_abilities::StaticAbility::from_model(model);

    assert_eq!(
        describe_static_ability_with_subject(&ability, "this artifact"),
        "This artifact enters with X charge counters on it, where X is your life total"
    );
}

#[cfg(test)]
#[test]
fn dynamic_entry_counter_value_preserves_for_each_surface() {
    let count = Value::SpellsCastThisTurnMatching {
        player: PlayerFilter::Any,
        filter: ObjectFilter::spell(),
        exclude_source: true,
    }
    .with_surface_hint(ValueSurfaceHint::ForEach);
    let model = crate::static_abilities::CompiledStaticAbility::enters_with_counters_value(
        CounterType::PlusOnePlusOne,
        count,
    );
    let ability = crate::static_abilities::StaticAbility::from_model(model);

    assert_eq!(
        describe_static_ability_with_subject(&ability, "this creature"),
        "This creature enters with a +1/+1 counter on it for each other spell cast this turn"
    );
}

#[cfg(test)]
#[test]
fn compact_dynamic_entry_counter_debug_uses_the_typed_count() {
    let count = Value::Count(ObjectFilter::creature().you_control())
        .with_surface_hint(ironsmith_core::ValueSurfaceHint::WhereXIs);
    let model = crate::static_abilities::CompiledStaticAbility::enters_with_counters_value(
        CounterType::PlusOnePlusOne,
        count,
    );
    let ability = crate::static_abilities::StaticAbility::from_model(model);

    let rendered = describe_static_ability_with_subject(&ability, "this creature");
    assert!(!rendered.contains("SurfaceHinted"), "{rendered}");
    assert!(
        rendered.contains("the number of creatures you control"),
        "{rendered}"
    );
}

#[cfg(test)]
#[test]
fn parsed_dynamic_entry_counter_never_exposes_compact_value_debug() {
    let oracle = "Draft this card face up.\nAs you draft a card, you may remove it from the draft face down.\nThis creature enters with X +1/+1 counters on it, where X is the number of cards you removed from the draft with cards named Cogwork Grinder.";
    let definition = crate::compiler_test_support::CardDefinitionBuilder::new(
        crate::ids::CardId::new(),
        "Cogwork Grinder",
    )
    .card_types(vec![CardType::Artifact, CardType::Creature])
    .parse_text(oracle)
    .expect("dynamic draft counter card should compile");

    let ability = definition
        .abilities
        .last()
        .expect("entry-counter static ability");
    let AbilityKind::Static(static_ability) = &ability.kind else {
        panic!("entry-counter ability should be static");
    };
    let direct = describe_static_ability_with_subject(static_ability, "this creature");
    assert!(!direct.contains("SurfaceHinted"), "{direct}");
    assert!(describe_keyword_ability(ability).is_none());
    let ability_lines = super::abilities_and_costs::describe_ability(
        definition.abilities.len(),
        ability,
        "this creature",
        true,
    );
    assert!(
        ability_lines
            .iter()
            .all(|line| !line.contains("SurfaceHinted")),
        "{ability_lines:#?}"
    );

    let rendered = crate::compiled_text::compiled_text_lines(&definition).join("\n");
    assert!(!rendered.contains("SurfaceHinted"), "{rendered}");
    assert!(
        rendered.contains(
            "the number of cards you removed from the draft with cards named Cogwork Grinder"
        ),
        "{rendered}"
    );
}

#[cfg(test)]
#[test]
fn parsed_for_each_anthem_preserves_the_authored_unit_modifier() {
    let oracle = "Equipped creature gets +1/+1 for each color among permanents you control.\nAs long as this Equipment is attached to a creature, your opponents can't cast spells during your turn.\nEquip {2}";
    let definition = crate::compiler_test_support::CardDefinitionBuilder::new(
        crate::ids::CardId::new(),
        "Conqueror's Flail",
    )
    .card_types(vec![CardType::Artifact])
    .subtypes(vec![crate::types::Subtype::Equipment])
    .parse_text(oracle)
    .expect("for-each anthem should compile");

    assert_eq!(
        crate::compiled_text::compiled_text_lines(&definition).join("\n"),
        oracle
    );
}

#[cfg(test)]
#[test]
fn self_cost_reduction_uses_typed_for_each_multiplier_and_basis() {
    let amount = Value::MaxCardsDrawnThisTurn(PlayerFilter::You)
        .with_surface_hint(ironsmith_core::ValueSurfaceHint::ForEach);
    let model = crate::static_abilities::CompiledStaticAbility {
        id: Some(crate::static_abilities::StaticAbilityId::ThisSpellCostReduction),
        label: "this spell cost reduction".to_string(),
        payload: ironsmith_core::StaticAbilityPayload::ThisSpellCostReduction(
            ironsmith_core::ThisSpellCostReduction::new(
                amount,
                crate::static_abilities::ThisSpellCostCondition::Always,
            ),
        ),
    };
    let ability = crate::static_abilities::StaticAbility::from_model(model);

    assert_eq!(
        describe_static_ability_with_subject(&ability, "this spell"),
        "This spell costs {1} less to cast for each card you've drawn this turn"
    );
}

pub(super) fn describe_conditional_spell_keyword_spec(
    spec: crate::static_abilities::ConditionalSpellKeywordSpec,
) -> String {
    let keyword = match spec.keyword {
        crate::static_abilities::ConditionalSpellKeywordKind::Flash => "flash",
        crate::static_abilities::ConditionalSpellKeywordKind::Cascade => "cascade",
    };
    let metric = match spec.metric {
        crate::static_abilities::GraveyardCountMetric::CardTypes => "card types",
        crate::static_abilities::GraveyardCountMetric::ManaValues => "mana values",
    };
    let threshold =
        number_word(spec.threshold as i32).unwrap_or_else(|| spec.threshold.to_string());
    format!(
        "This spell has {keyword} as long as there are {threshold} or more {metric} among cards in your graveyard."
    )
}

pub(crate) fn subject_text_uses_have(subject: &str) -> bool {
    let lower = subject.to_ascii_lowercase();
    lower.contains("creatures")
        || lower.contains("permanents")
        || lower.contains("artifacts")
        || lower.contains("enchantments")
        || lower.contains("lands")
}

pub(super) fn rewrite_capped_trigger_surface(
    triggered: &crate::ability::TriggeredAbility,
    trigger_frequency: Option<TriggerFrequencySurface>,
) -> Option<String> {
    let capped_once = matches!(
        trigger_frequency,
        Some(TriggerFrequencySurface::AbilityMaxTimesEachTurn(1))
            | Some(TriggerFrequencySurface::DoThisMaxTimesEachTurn(1))
    );
    if !capped_once {
        return None;
    }

    if let Some(zone_change) = triggered
        .trigger
        .downcast_ref::<crate::triggers::zone_changes::ZoneChangeTrigger>()
        && zone_change.player == crate::triggers::zone_changes::PlayerRelation::Any
        && zone_change.count_mode == crate::triggers::zone_changes::CountMode::Each
        && zone_change.from
            == crate::triggers::zone_changes::ZonePattern::Specific(Zone::Battlefield)
        && zone_change.to == crate::triggers::zone_changes::ZonePattern::Specific(Zone::Graveyard)
        && zone_change
            .object_filter
            .card_types
            .contains(&CardType::Creature)
        && zone_change.object_filter.union_is_one_or_more()
    {
        let subject = pluralize_noun_phrase(strip_leading_article(
            &zone_change.object_filter.description(),
        ));
        return Some(format!("Whenever one or more {subject} die"));
    }

    if let Some(sacrifice) = triggered
        .trigger
        .downcast_ref::<crate::triggers::other::PlayerSacrificesTrigger>()
    {
        if !sacrifice.one_or_more_surface {
            return None;
        }
        let subject = pluralize_noun_phrase(strip_leading_article(&sacrifice.filter.description()));
        return match sacrifice.player {
            PlayerFilter::You => Some(format!("Whenever you sacrifice one or more {subject}")),
            PlayerFilter::Opponent => Some(format!(
                "Whenever one or more opponents sacrifice one or more {subject}"
            )),
            PlayerFilter::Any => Some(format!(
                "Whenever one or more players sacrifice one or more {subject}"
            )),
            _ => None,
        };
    }

    None
}

pub(super) fn describe_trigger_surface_with_frequency(
    triggered: &crate::ability::TriggeredAbility,
    trigger_frequency: Option<TriggerFrequencySurface>,
    self_subject: &str,
) -> String {
    if let Some(rewritten) = rewrite_capped_trigger_surface(triggered, trigger_frequency) {
        return rewrite_source_bound_trigger_subject(triggered, rewritten, self_subject);
    }

    // An each-combat trigger whose effects act on the iterated player names
    // that player's turn: "At the beginning of combat on each player's turn,
    // that player may draw a card" (Peace in Our Time).
    if triggered
        .trigger
        .downcast_ref::<crate::triggers::BeginningOfCombatTrigger>()
        .is_some_and(|combat| combat.player == PlayerFilter::Any)
        && triggered
            .effects
            .all_effects()
            .into_iter()
            .any(|effect| {
                // A per-player loop ("any opponent may ...") iterates its own
                // players, not the turn's.
                let debug = format!("{effect:?}");
                debug.contains("IteratedPlayer") && !debug.contains("ForPlayersEffect")
            })
    {
        return "At the beginning of combat on each player's turn".to_string();
    }

    // "At the beginning of each upkeep, if no spells were cast last turn,
    // transform this creature" (the daybound werewolves, Pestilence's kin):
    // an intervening-if upkeep trigger that never refers back to the
    // upkeep's player names no player.
    if triggered
        .trigger
        .downcast_ref::<crate::triggers::BeginningOfUpkeepTrigger>()
        .is_some_and(|upkeep| upkeep.player == PlayerFilter::Any)
        && let Some(condition) = triggered.intervening_if.as_ref()
        && ![format!("{condition:?}"), format!("{:?}", triggered.effects)]
            .iter()
            .any(|debug| debug.contains("IteratedPlayer") || debug.contains("Active"))
    {
        return "At the beginning of each upkeep".to_string();
    }

    if let Some(chapters) = triggered.trigger.saga_chapters() {
        let chapter_text = chapters
            .iter()
            .filter_map(|chapter| chapter_number_to_roman(*chapter))
            .collect::<Vec<_>>();
        if !chapter_text.is_empty() && chapter_text.len() == chapters.len() {
            return chapter_text.join(", ");
        }
    }

    // An object identified by its unique history with the source is definite,
    // even though the ordinary object-filter surface is intentionally
    // indefinite. For example: "the creature put onto the battlefield with
    // this enchantment", not "a creature ...".
    if let Some(zone_change) = triggered
        .trigger
        .downcast_ref::<crate::triggers::zone_changes::ZoneChangeTrigger>()
        && zone_change.count_mode == crate::triggers::zone_changes::CountMode::Each
        && !zone_change.this_object
        && zone_change.object_filter.put_onto_battlefield_with_source
    {
        let displayed = triggered.trigger.display();
        for (indefinite, definite) in [
            ("When a ", "When the "),
            ("When an ", "When the "),
            ("Whenever a ", "Whenever the "),
            ("Whenever an ", "Whenever the "),
        ] {
            if let Some(rest) = displayed.strip_prefix(indefinite) {
                return format!("{definite}{rest}");
            }
        }
    }

    if let Some(zone_change) = triggered
        .trigger
        .downcast_ref::<crate::triggers::zone_changes::ZoneChangeTrigger>()
        && zone_change.player == crate::triggers::zone_changes::PlayerRelation::Any
        && zone_change.count_mode == crate::triggers::zone_changes::CountMode::Each
        && zone_change.from
            == crate::triggers::zone_changes::ZonePattern::Specific(Zone::Battlefield)
        && zone_change.to == crate::triggers::zone_changes::ZonePattern::Specific(Zone::Graveyard)
        && zone_change.object_filter.owner == Some(PlayerFilter::You)
        && zone_change.cause_filter.is_none()
    {
        let mut filter = zone_change.object_filter.clone();
        filter.owner = None;
        let subject = with_indefinite_article(&filter.description());
        return format!("Whenever {subject} is put into your graveyard from the battlefield");
    }

    if let Some(zone_change) = triggered
        .trigger
        .downcast_ref::<crate::triggers::zone_changes::ZoneChangeTrigger>()
        && zone_change.player == crate::triggers::zone_changes::PlayerRelation::Any
        && zone_change.count_mode == crate::triggers::zone_changes::CountMode::Each
        && zone_change.from == crate::triggers::zone_changes::ZonePattern::Any
        && zone_change.to == crate::triggers::zone_changes::ZonePattern::Specific(Zone::Graveyard)
        && zone_change.object_filter.owner == Some(PlayerFilter::Opponent)
        && zone_change.object_filter.card_types == [CardType::Creature]
    {
        return "Whenever a creature card is put into an opponent's graveyard from anywhere"
            .to_string();
    }

    if triggered
        .trigger
        .downcast_ref::<crate::triggers::phase_step::BeginningOfEndStepTrigger>()
        .is_some_and(|trigger| trigger.player == PlayerFilter::Any)
        && triggered.intervening_if.as_ref().is_some_and(|condition| {
            matches!(
                condition,
                Condition::ValueComparison {
                    left: Value::Count(filter),
                    operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                    ..
                } if is_source_exiled_cards_filter(filter)
            )
        })
    {
        return "At the beginning of the end step".to_string();
    }

    if triggered_unblocked_attacker_untap_remove_from_combat(triggered) {
        if let Some(trigger) = triggered
            .trigger
            .downcast_ref::<crate::triggers::combat::AttacksAndIsntBlockedTrigger>(
        ) {
            return format!(
                "Whenever {} attacks and isn't blocked this combat",
                with_indefinite_article(&trigger.filter.description())
            );
        }
        if triggered
            .trigger
            .downcast_ref::<crate::triggers::combat::ThisAttacksAndIsntBlockedTrigger>()
            .is_some()
        {
            return rewrite_source_bound_trigger_subject(
                triggered,
                "Whenever this creature attacks and isn't blocked this combat".to_string(),
                self_subject,
            );
        }
    }

    let mut trigger_surface =
        describe_upkeep_and_attached_land_becomes_tapped_trigger(&triggered.trigger)
            .or_else(|| {
                describe_this_enters_and_your_upkeep_trigger(&triggered.trigger, self_subject)
            })
            .or_else(|| describe_this_attacks_or_dies_trigger(&triggered.trigger))
            .or_else(|| describe_this_blocks_or_becomes_blocked_by_trigger(&triggered.trigger))
            .or_else(|| describe_becomes_blocked_trigger(&triggered.trigger))
            .or_else(|| describe_attack_with_serial_keyword_filter(&triggered.trigger))
            .unwrap_or_else(|| triggered.trigger.display());
    if triggered
        .trigger
        .downcast_ref::<crate::triggers::combat::AttacksTrigger>()
        .is_some_and(|attacks| {
            !attacks.one_or_more
                && !attacks.filter.source
                && !attacks.filter.tagged_constraints.iter().any(|constraint| {
                    constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                        && matches!(constraint.tag.as_str(), "enchanted" | "equipped")
                })
        })
        && let Some(rest) = trigger_surface.strip_prefix("Whenever ")
        && let Some((subject, tail)) = rest.split_once(" attacks")
        // A possessive or demonstrative subject ("your commander", We Ride
        // at Dawn) already determines the noun phrase.
        && !matches!(
            subject.split_whitespace().next(),
            Some("a" | "an" | "the" | "this" | "your" | "that")
        )
    {
        trigger_surface = format!(
            "Whenever {} attacks{tail}",
            with_indefinite_article(subject)
        );
    }
    if matches!(
        trigger_frequency,
        Some(TriggerFrequencySurface::FirstTimeThisTurn)
    ) {
        if triggered
            .trigger
            .downcast_ref::<crate::triggers::YouGainLifeTrigger>()
            .is_some_and(|trigger| trigger.during_turn == Some(PlayerFilter::You))
            && let Some(base) = trigger_surface.strip_suffix(" during your turn")
        {
            trigger_surface = format!("{base} for the first time during each of your turns");
        } else {
            trigger_surface.push_str(" for the first time each turn");
        }
    }
    // "When this Aura enters attached to a creature" (Infinite Reflection):
    // the resolution's attachment capture carries the authored host noun.
    if let Some(zone_change) = triggered
        .trigger
        .downcast_ref::<crate::triggers::zone_changes::ZoneChangeTrigger>()
        && zone_change.this_object
        && zone_change.to == crate::triggers::zone_changes::ZonePattern::Specific(Zone::Battlefield)
        && let Some(host) = triggered
            .effects
            .segments
            .first()
            .and_then(|segment| segment.default_effects.first())
            .and_then(|effect| effect.downcast_ref::<crate::effects::TagAttachedToSourceEffect>())
            .and_then(|tag_attached| tag_attached.entered_attached_host_surface)
    {
        let base = trigger_surface
            .strip_suffix(" the battlefield")
            .unwrap_or(trigger_surface.as_str());
        if base.ends_with(" enters") {
            trigger_surface =
                format!("{base} attached to {}", with_indefinite_article(host.name()));
        }
    }
    rewrite_source_bound_trigger_subject(triggered, trigger_surface, self_subject)
}

/// Render a thresholded attack group whose object predicate is an inclusive
/// serial keyword list. The typed `any_of` branches prove both the inclusive
/// predicate and each keyword arm, so Oracle's relative-clause surface is
/// unambiguous: "at least N creatures that have A, B, and/or C."
fn describe_attack_with_serial_keyword_filter(
    trigger: &crate::triggers::Trigger,
) -> Option<String> {
    let attacks = trigger.downcast_ref::<crate::triggers::combat::AttacksTrigger>()?;
    if !attacks.one_or_more
        || attacks.min_total_attackers < 2
        || attacks.max_total_attackers.is_some()
        || !attacks.filter.union_is_one_or_more()
        || attacks.filter.controller != Some(PlayerFilter::You)
        || attacks
            .filter
            .attacking_player_or_planeswalker_controlled_by
            .is_some()
        || attacks.filter.targets_only_player.is_some()
        || attacks.filter.any_of.len() < 2
        || !attacks.filter.any_of.iter().all(is_positive_keyword_branch)
    {
        return None;
    }

    let minimum = ironsmith_core::cardinal_word(attacks.min_total_attackers as u32)
        .unwrap_or_else(|| attacks.min_total_attackers.to_string());
    let displayed = trigger.display();
    let canonical_prefix = format!("Whenever you attack with {minimum} or more ");
    let subject = displayed.strip_prefix(&canonical_prefix)?;
    let (object_subject, keyword_list) = subject.rsplit_once(" with ")?;
    Some(format!(
        "Whenever you attack with at least {minimum} {object_subject} that have {keyword_list}"
    ))
}

fn is_positive_keyword_branch(filter: &ObjectFilter) -> bool {
    if filter.static_abilities.len() + filter.ability_markers.len() != 1
        || !filter.excluded_static_abilities.is_empty()
        || !filter.excluded_ability_markers.is_empty()
    {
        return false;
    }
    let mut semantic_remainder = filter.clone();
    semantic_remainder.static_abilities.clear();
    semantic_remainder.ability_markers.clear();
    semantic_remainder == ObjectFilter::default()
}

#[cfg(test)]
mod serial_keyword_attack_surface_tests {
    use super::*;

    #[test]
    fn renders_thresholded_attack_keyword_union_as_relative_clause() {
        use crate::static_abilities::StaticAbilityId::{
            DoubleStrike, FirstStrike, Haste, Vigilance,
        };

        let mut filter = ObjectFilter::creature().controlled_by(PlayerFilter::You);
        filter.any_of = [FirstStrike, DoubleStrike, Vigilance, Haste]
            .into_iter()
            .map(|ability| {
                let mut branch = ObjectFilter::default();
                branch.static_abilities.push(ability);
                branch
            })
            .collect();
        filter.set_union_connective(crate::filter::ObjectFilterUnionConnective::AndOr);
        filter.set_union_one_or_more(true);
        let trigger = crate::triggers::Trigger::attacks_one_or_more_with_min_total(filter, 2);

        assert_eq!(
            describe_attack_with_serial_keyword_filter(&trigger).as_deref(),
            Some(
                "Whenever you attack with at least two creatures that have first strike, double strike, vigilance, and/or haste"
            )
        );
    }
}

pub(super) fn describe_this_enters_and_your_upkeep_trigger(
    trigger: &crate::triggers::Trigger,
    self_subject: &str,
) -> Option<String> {
    let or_trigger = trigger.downcast_ref::<crate::triggers::OrTrigger>()?;
    let [first, second] = or_trigger.triggers.as_slice() else {
        return None;
    };
    let enters = first
        .downcast_ref::<crate::triggers::zone_changes::ZoneChangeTrigger>()
        .or_else(|| second.downcast_ref::<crate::triggers::zone_changes::ZoneChangeTrigger>())?;
    let upkeep = first
        .downcast_ref::<crate::triggers::BeginningOfUpkeepTrigger>()
        .or_else(|| second.downcast_ref::<crate::triggers::BeginningOfUpkeepTrigger>());
    // "When Võx enters and at the beginning of your first main phase":
    // the same self-entry pairing with a main-phase step trigger.
    let main_phase = first
        .downcast_ref::<crate::triggers::BeginningOfMainPhaseTrigger>()
        .map(|_| first)
        .or_else(|| {
            second
                .downcast_ref::<crate::triggers::BeginningOfMainPhaseTrigger>()
                .map(|_| second)
        });
    let step_surface = match (upkeep, main_phase) {
        (Some(upkeep), _) if upkeep.player == PlayerFilter::You => {
            "at the beginning of your upkeep".to_string()
        }
        (None, Some(main_phase)) => {
            let display = main_phase.display();
            let rest = display.strip_prefix("At the beginning of ")?;
            format!("at the beginning of {rest}")
        }
        _ => return None,
    };
    if enters.from != crate::triggers::zone_changes::ZonePattern::Any
        || enters.to != crate::triggers::zone_changes::ZonePattern::Specific(Zone::Battlefield)
        || !enters.this_object
        || enters.player != crate::triggers::zone_changes::PlayerRelation::Any
        || enters.count_mode != crate::triggers::zone_changes::CountMode::Each
        || enters.cause_filter.is_some()
        || enters.during_turn.is_some()
    {
        return None;
    }

    Some(format!("When {self_subject} enters and {step_surface}"))
}

fn describe_upkeep_and_attached_land_becomes_tapped_trigger(
    trigger: &crate::triggers::Trigger,
) -> Option<String> {
    let or_trigger = trigger.downcast_ref::<crate::triggers::OrTrigger>()?;
    let [first, second] = or_trigger.triggers.as_slice() else {
        return None;
    };
    let (upkeep, tapped) = if let (Some(upkeep), Some(tapped)) = (
        first.downcast_ref::<crate::triggers::BeginningOfUpkeepTrigger>(),
        second.downcast_ref::<crate::triggers::PermanentBecomesTappedTrigger>(),
    ) {
        (upkeep, tapped)
    } else if let (Some(tapped), Some(upkeep)) = (
        first.downcast_ref::<crate::triggers::PermanentBecomesTappedTrigger>(),
        second.downcast_ref::<crate::triggers::BeginningOfUpkeepTrigger>(),
    ) {
        (upkeep, tapped)
    } else {
        return None;
    };
    if upkeep.player != PlayerFilter::You {
        return None;
    }

    let mut actual = tapped.filter.clone();
    actual.zone = None;
    let mut expected = ObjectFilter::default();
    expected.card_types.push(CardType::Land);
    expected = expected.match_tagged(
        TagKey::from("enchanted"),
        crate::filter::TaggedOpbjectRelation::IsTaggedObject,
    );
    if actual != expected {
        return None;
    }

    Some("At the beginning of your upkeep and whenever enchanted land becomes tapped".to_string())
}

#[cfg(test)]
mod enters_and_upkeep_surface_tests {
    use super::*;

    #[test]
    fn joins_source_entry_and_your_upkeep_with_oracle_conjunction() {
        let mut enters = crate::triggers::zone_changes::ZoneChangeTrigger::default();
        enters.to = crate::triggers::zone_changes::ZonePattern::Specific(Zone::Battlefield);
        enters.this_object = true;
        let trigger = crate::triggers::Trigger::new(crate::triggers::OrTrigger::two(
            crate::triggers::Trigger::new(enters),
            crate::triggers::Trigger::beginning_of_upkeep(PlayerFilter::You),
        ));

        assert_eq!(
            describe_this_enters_and_your_upkeep_trigger(&trigger, "this Aura").as_deref(),
            Some("When this Aura enters and at the beginning of your upkeep")
        );
    }

    #[test]
    fn joins_upkeep_and_attached_land_tap_with_authored_introductions() {
        let mut attached_land = ObjectFilter::default();
        attached_land.card_types.push(CardType::Land);
        attached_land = attached_land.match_tagged(
            TagKey::from("enchanted"),
            crate::filter::TaggedOpbjectRelation::IsTaggedObject,
        );
        let trigger = crate::triggers::Trigger::new(crate::triggers::OrTrigger::two(
            crate::triggers::Trigger::beginning_of_upkeep(PlayerFilter::You),
            crate::triggers::Trigger::new(crate::triggers::PermanentBecomesTappedTrigger::new(
                attached_land,
            )),
        ));

        assert_eq!(
            describe_upkeep_and_attached_land_becomes_tapped_trigger(&trigger).as_deref(),
            Some("At the beginning of your upkeep and whenever enchanted land becomes tapped")
        );
    }
}

/// A combat trigger whose subject is the source itself ("Whenever this
/// creature attacks", "... blocks a creature", "... attacks or blocks").
fn is_source_bound_combat_trigger(trigger: &crate::triggers::Trigger) -> bool {
    if let Some(or_trigger) = trigger.downcast_ref::<crate::triggers::OrTrigger>() {
        return !or_trigger.triggers.is_empty()
            && or_trigger.triggers.iter().all(is_source_bound_combat_trigger);
    }
    trigger
        .downcast_ref::<crate::triggers::combat::ThisAttacksTrigger>()
        .is_some()
        || trigger
            .downcast_ref::<crate::triggers::combat::ThisAttacksPlayerWhoControlsAtLeastTrigger>()
            .is_some()
        || trigger
            .downcast_ref::<crate::triggers::combat::ThisAttacksAndIsntBlockedTrigger>()
            .is_some()
        || trigger
            .downcast_ref::<crate::triggers::combat::ThisAttacksWhileSaddledTrigger>()
            .is_some()
        || trigger
            .downcast_ref::<crate::triggers::combat::ThisAttacksPlayerWithMostLifeTrigger>()
            .is_some()
        || trigger
            .downcast_ref::<crate::triggers::combat::ThisAttacksWithGreaterPowerTrigger>()
            .is_some()
        || trigger
            .downcast_ref::<crate::triggers::combat::ThisAttacksWithNOthersTrigger>()
            .is_some()
        || trigger
            .downcast_ref::<crate::triggers::combat::ThisDealsCombatDamageToPlayerTrigger>()
            .is_some()
        || trigger
            .downcast_ref::<crate::triggers::combat::ThisBlocksTrigger>()
            .is_some()
        || trigger
            .downcast_ref::<crate::triggers::combat::ThisBlocksObjectTrigger>()
            .is_some()
}

fn rewrite_source_bound_trigger_subject(
    triggered: &crate::ability::TriggeredAbility,
    surface: String,
    self_subject: &str,
) -> String {
    if self_subject.eq_ignore_ascii_case("this creature") {
        return surface;
    }

    let trigger = &triggered.trigger;
    let source_bound_combat = is_source_bound_combat_trigger(trigger);
    let implicit_source_zone_change = trigger
        .downcast_ref::<crate::triggers::zone_changes::ZoneChangeTrigger>()
        .is_some_and(|zone_change| {
            zone_change.this_object && zone_change.this_object_surface.is_none()
        });
    if !source_bound_combat && !implicit_source_zone_change {
        return surface;
    }

    // A granted ability whose recipient is the card itself names it as the
    // card names itself ("it gains haste and "When this creature dies, ..."",
    // Flame-Wreathed Phoenix): the installed self-reference wins over the
    // grant's generic subject.
    let self_subject = match ironsmith_core::filter_model::source_self_reference("") {
        "" => self_subject,
        installed => installed,
    };
    for source_surface in ["this creature", "this permanent", "this card"] {
        for frequency in ["Whenever ", "When "] {
            if surface.starts_with(&format!("{frequency}{source_surface}")) {
                return surface.replacen(source_surface, self_subject, 1);
            }
        }
    }
    surface
}

pub(super) fn triggered_unblocked_attacker_untap_remove_from_combat(
    triggered: &crate::ability::TriggeredAbility,
) -> bool {
    let [segment] = triggered.effects.segments.as_slice() else {
        return false;
    };
    segment.self_replacements.is_empty()
        && describe_untap_triggering_then_remove_from_combat(&segment.default_effects).is_some()
}

/// "Whenever this creature blocks or becomes blocked by a creature" — an
/// OrTrigger pairing this-blocks-object with this-becomes-blocked-by-object
/// over the same filter compacts to the oracle's joint surface.
pub(super) fn describe_this_blocks_or_becomes_blocked_by_trigger(
    trigger: &crate::triggers::Trigger,
) -> Option<String> {
    let or_trigger = trigger.downcast_ref::<crate::triggers::OrTrigger>()?;
    let [first, second] = or_trigger.triggers.as_slice() else {
        return None;
    };
    let blocks = first
        .downcast_ref::<crate::triggers::ThisBlocksObjectTrigger>()
        .or_else(|| second.downcast_ref::<crate::triggers::ThisBlocksObjectTrigger>())?;
    let blocked_by = first
        .downcast_ref::<crate::triggers::ThisBecomesBlockedByObjectTrigger>()
        .or_else(|| second.downcast_ref::<crate::triggers::ThisBecomesBlockedByObjectTrigger>())?;
    if blocks.blocked_filter != blocked_by.blocker_filter {
        return None;
    }
    let filter_text = if blocks.blocked_filter.union_is_one_or_more() {
        let description = blocks.blocked_filter.description();
        let plural = if blocks.blocked_filter.card_types.len() <= 1 {
            blocks
                .blocked_filter
                .card_types
                .iter()
                .chain(blocks.blocked_filter.all_card_types.iter())
                .find_map(|card_type| {
                    description
                        .strip_suffix(card_type.name())
                        .map(|prefix| format!("{prefix}{}", card_type.plural_name()))
                })
                .unwrap_or_else(|| pluralize_noun_phrase(&description))
        } else {
            pluralize_noun_phrase(&description)
        };
        format!("one or more {plural}")
    } else {
        with_indefinite_article(&blocks.blocked_filter.description())
    };
    Some(format!(
        "Whenever this creature blocks or becomes blocked by {filter_text}"
    ))
}

pub(super) fn describe_becomes_blocked_trigger(
    trigger: &crate::triggers::Trigger,
) -> Option<String> {
    let trigger = trigger.downcast_ref::<crate::triggers::BecomesBlockedTrigger>()?;
    if trigger.one_or_more {
        // The batch form triggers once per blocking declaration (CR 509.1i).
        return Some(crate::triggers::TriggerMatcher::display(trigger));
    }
    let description = trigger.filter.description();
    if trigger.filter.has_relative_attachment_state_surface()
        && let Some(attachment) = trigger
            .filter
            .tagged_constraints
            .iter()
            .find_map(|constraint| {
                (constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject)
                    .then_some(constraint.tag.as_str())
                    .filter(|tag| matches!(*tag, "enchanted" | "equipped"))
            })
    {
        let without_article = description
            .strip_prefix("a ")
            .or_else(|| description.strip_prefix("an "))
            .unwrap_or(&description);
        if let Some(base) = without_article.strip_prefix(&format!("{attachment} ")) {
            return Some(format!(
                "Whenever {} that's {attachment} becomes blocked",
                with_indefinite_article(base)
            ));
        }
    }
    let subject = if description.starts_with("enchanted ")
        || description.starts_with("equipped ")
        || description.starts_with("fortified ")
    {
        description
    } else {
        with_indefinite_article(&description)
    };
    Some(format!("Whenever {subject} becomes blocked"))
}

pub(super) fn describe_this_attacks_or_dies_trigger(
    trigger: &crate::triggers::Trigger,
) -> Option<String> {
    let or_trigger = trigger.downcast_ref::<crate::triggers::OrTrigger>()?;
    if or_trigger.triggers.len() != 2 {
        return None;
    }
    let has_attacks = or_trigger.triggers.iter().any(trigger_is_this_attacks);
    let has_dies = or_trigger.triggers.iter().any(|trigger| {
        trigger
            .downcast_ref::<crate::triggers::zone_changes::ZoneChangeTrigger>()
            .is_some_and(|zone_change| {
                zone_change.this_object
                    && zone_change.from
                        == crate::triggers::zone_changes::ZonePattern::Specific(Zone::Battlefield)
                    && zone_change.to
                        == crate::triggers::zone_changes::ZonePattern::Specific(Zone::Graveyard)
                    && zone_change.player == crate::triggers::zone_changes::PlayerRelation::Any
            })
    });

    (has_attacks && has_dies).then(|| "Whenever this creature attacks or dies".to_string())
}

fn blocks_or_becomes_blocked_by_creature(triggered: &crate::ability::TriggeredAbility) -> bool {
    let or_trigger = triggered
        .trigger
        .downcast_ref::<crate::triggers::OrTrigger>();
    let Some(or_trigger) = or_trigger else {
        return false;
    };
    let [first, second] = or_trigger.triggers.as_slice() else {
        return false;
    };
    let blocks = first
        .downcast_ref::<crate::triggers::ThisBlocksObjectTrigger>()
        .or_else(|| second.downcast_ref::<crate::triggers::ThisBlocksObjectTrigger>());
    let blocked_by = first
        .downcast_ref::<crate::triggers::ThisBecomesBlockedByObjectTrigger>()
        .or_else(|| second.downcast_ref::<crate::triggers::ThisBecomesBlockedByObjectTrigger>());
    let (Some(blocks), Some(blocked_by)) = (blocks, blocked_by) else {
        return false;
    };
    blocks.blocked_filter == blocked_by.blocker_filter
        && blocks
            .blocked_filter
            .card_types
            .contains(&CardType::Creature)
}

fn describe_destroy_attached_to_tagged_creature(
    destroy_effect: &Effect,
    tag: &TagKey,
) -> Option<String> {
    let destroy = unwrap_basic_tag_wrappers(destroy_effect)
        .downcast_ref::<crate::effects::DestroyEffect>()?;
    let ChooseSpec::All(attached_filter) = destroy.spec.base() else {
        return None;
    };
    let matching_anchors = attached_filter
        .tagged_constraints
        .iter()
        .filter(|constraint| {
            constraint.tag == *tag
                && constraint.relation
                    == crate::filter::TaggedOpbjectRelation::AttachedToTaggedObject
        })
        .count();
    if matching_anchors != 1
        || attached_filter.tagged_constraints.iter().any(|constraint| {
            constraint.tag != *tag
                || constraint.relation
                    != crate::filter::TaggedOpbjectRelation::AttachedToTaggedObject
        })
    {
        return None;
    }

    let mut attachment_kind = attached_filter.clone();
    attachment_kind.tagged_constraints.clear();
    attachment_kind.zone = None;
    let attachment_description = attachment_kind.description();
    let attachment = strip_indefinite_article(&attachment_description).trim();
    if attachment.is_empty() || attachment == "permanent" {
        return None;
    }
    Some(format!(
        "destroy all {} attached to that creature",
        pluralize_noun_phrase(attachment)
    ))
}

/// A combat trigger can retain the other combatant under a tag. Keep that
/// attachment anchor explicit instead of emitting the ambiguous pronoun `it`.
fn describe_destroy_attached_to_triggering_creature(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    if !blocks_or_becomes_blocked_by_creature(triggered) {
        return None;
    }
    let [tag_effect, destroy_effect] = triggered.effects.flattened_default_effects() else {
        return None;
    };
    let tag = tag_effect.downcast_ref::<crate::effects::TagTriggeringObjectEffect>()?;
    describe_destroy_attached_to_tagged_creature(destroy_effect, &tag.tag)
}

/// The same combat relationship can schedule attachment destruction for end
/// of combat; preserve the typed anchor through the delayed wrapper as well.
fn describe_delayed_destroy_attached_to_triggering_creature(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    if !blocks_or_becomes_blocked_by_creature(triggered) {
        return None;
    }
    let [tag_effect, schedule_effect] = triggered.effects.flattened_default_effects() else {
        return None;
    };
    let tag = tag_effect.downcast_ref::<crate::effects::TagTriggeringObjectEffect>()?;
    let schedule =
        schedule_effect.downcast_ref::<crate::effects::ScheduleDelayedTriggerEffect>()?;
    if !schedule.one_shot
        || schedule.start_next_turn
        || schedule.until_end_of_turn
        || schedule
            .trigger
            .downcast_ref::<crate::triggers::EndOfCombatTrigger>()
            .is_none()
    {
        return None;
    }
    let [destroy_effect] = schedule.effects.flattened_default_effects() else {
        return None;
    };
    describe_destroy_attached_to_tagged_creature(destroy_effect, &tag.tag)
        .map(|text| format!("{text} at end of combat"))
}

fn describe_manifest_dread_graveyard_card_to_hand(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    let keyword = triggered
        .trigger
        .downcast_ref::<crate::triggers::KeywordActionTrigger>()?;
    if keyword.action != crate::events::KeywordActionKind::ManifestDread
        || keyword.player != PlayerFilter::You
    {
        return None;
    }

    let [segment] = triggered.effects.segments.as_slice() else {
        return None;
    };
    if !segment.self_replacements.is_empty() {
        return None;
    }
    let [tag_effect, move_effect] = segment.default_effects.as_slice() else {
        return None;
    };
    let tag = tag_effect.downcast_ref::<crate::effects::TagTriggeringObjectEffect>()?;
    if tag.tag.as_str() != crate::tag::MANIFEST_DREAD_GRAVEYARD_TAG {
        return None;
    }
    let move_to_hand = move_effect.downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)?;
    if move_to_hand.zone != Zone::Hand || move_to_hand.to_top {
        return None;
    }
    let moves_manifest_dread_card = match move_to_hand.target.base() {
        ChooseSpec::Tagged(move_tag) => move_tag == &tag.tag,
        ChooseSpec::Object(filter) => {
            filter.zone == Some(Zone::Graveyard)
                && filter.tagged_constraints.len() == 1
                && filter.tagged_constraints[0].tag == tag.tag
                && filter.tagged_constraints[0].relation
                    == crate::filter::TaggedOpbjectRelation::IsTaggedObject
        }
        _ => false,
    };
    if !moves_manifest_dread_card {
        return None;
    }

    Some("put a card you put into your graveyard this way into your hand".to_string())
}

fn describe_draw_step_player_life_loss_then_search(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    let draw_step = triggered
        .trigger
        .downcast_ref::<crate::triggers::phase_step::BeginningOfDrawStepTrigger>()?;
    if draw_step.player != PlayerFilter::Any {
        return None;
    }
    let [segment] = triggered.effects.segments.as_slice() else {
        return None;
    };
    if !segment.self_replacements.is_empty() {
        return None;
    }
    let [sequence_effect] = segment.default_effects.as_slice() else {
        return None;
    };
    let sequence = sequence_effect.downcast_ref::<crate::effects::SequenceEffect>()?;
    if sequence.surface != ironsmith_core::SequenceSurface::CommaThen {
        return None;
    }
    let [life_effect, search_effect] = sequence.effects.as_slice() else {
        return None;
    };
    let life_loss = life_effect.downcast_ref::<crate::effects::LoseLifeEffect>()?;
    let search = search_effect.downcast_ref::<crate::effects::SearchLibraryEffect>()?;
    let ChooseSpec::Player(life_player) = life_loss.player.base() else {
        return None;
    };
    if life_player != &PlayerFilter::IteratedPlayer
        || &search.chooser != life_player
        || &search.player != life_player
        || search.filter.owner.as_ref() != Some(life_player)
        || search.destination != Zone::Hand
        || search.reveal
        || search.library_position_from_top.is_some()
    {
        return None;
    }

    let life_text = describe_effect(life_effect);
    let search_text = describe_effect(search_effect);
    let search_tail = search_text.strip_prefix("That player ")?;
    Some(format!(
        "{}, {}",
        life_text.trim_end_matches('.'),
        search_tail
    ))
}

fn describe_optional_source_cant_attack_then_vigilance_rule(
    triggered: &crate::ability::TriggeredAbility,
    subject: &str,
) -> Option<String> {
    if triggered
        .effects
        .segments
        .iter()
        .any(|segment| !segment.self_replacements.is_empty())
    {
        return None;
    }
    let effects = triggered.effects.flattened_default_effects();
    let [optional_effect, result_effect] = effects else {
        return None;
    };

    let optional = optional_effect.downcast_ref::<crate::effects::WithIdEffect>()?;
    let may = optional
        .effect
        .downcast_ref::<crate::effects::MayEffect>()?;
    let [restriction_effect] = may.effects.as_slice() else {
        return None;
    };
    // The source either takes the restriction directly or gains the quoted
    // "can't attack" ability until end of combat.
    let (attacker, duration, immediate) = if let Some(restriction) =
        restriction_effect.downcast_ref::<crate::effects::CantEffect>()
    {
        let crate::effect::Restriction::Attack(attacker) = &restriction.restriction else {
            return None;
        };
        (
            attacker.clone(),
            restriction.duration.clone(),
            restriction.start == crate::effect::RestrictionStart::Immediate,
        )
    } else {
        let grant = restriction_effect.downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
        if !matches!(grant.target, crate::continuous::EffectTarget::Source)
            || !grant.additional_modifications.is_empty()
            || !grant.runtime_modifications.is_empty()
            || grant.condition.is_some()
        {
            return None;
        }
        let Some(crate::continuous::Modification::AddAbility(granted)) = &grant.modification else {
            return None;
        };
        let ironsmith_core::StaticAbilityPayload::RuleRestriction {
            restriction: crate::effect::Restriction::Attack(attacker),
            additional_restrictions,
            ..
        } = &granted.compiled_model()?.payload
        else {
            return None;
        };
        if !additional_restrictions.is_empty() {
            return None;
        }
        (attacker.clone(), grant.until.clone(), true)
    };
    let mut normalized_attacker = attacker.clone();
    normalized_attacker.source_surface = None;
    normalized_attacker.union_surface = Default::default();
    normalized_attacker.set_explicit_card_type_noun(None);
    if normalized_attacker.source
        && normalized_attacker.zone == Some(Zone::Battlefield)
        && normalized_attacker.card_types.as_slice() == [CardType::Creature]
    {
        // The named-source parser retains the authored permanent domain on a
        // source identity filter. For this structural recognizer, that
        // redundant creature/battlefield scope is equivalent to `Source`.
        normalized_attacker.zone = None;
        normalized_attacker.card_types.clear();
    }
    if !may
        .decider
        .as_ref()
        .is_none_or(|decider| decider == &PlayerFilter::You)
        || may.fallback != crate::decision::FallbackStrategy::Decline
        || normalized_attacker != ObjectFilter::source()
        || duration != Until::EndOfCombat
        || !immediate
    {
        return None;
    }

    let result = result_effect.downcast_ref::<crate::effects::IfEffect>()?;
    if result.condition != optional.id
        || result.predicate != EffectPredicate::Happened
        || !result.else_.is_empty()
    {
        return None;
    }
    let [vigilance_effect] = result.then.as_slice() else {
        return None;
    };
    let vigilance = vigilance_effect.downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    let crate::continuous::EffectTarget::Filter(filter) = &vigilance.target else {
        return None;
    };
    let mut normalized_filter = filter.clone();
    normalized_filter.union_surface = Default::default();
    normalized_filter.set_explicit_card_type_noun(None);
    let expected_filter = ObjectFilter::creature().controlled_by(PlayerFilter::You);
    let Some(crate::continuous::Modification::AddAbility(ability)) = &vigilance.modification else {
        return None;
    };
    if normalized_filter != expected_filter
        || ability.id() != crate::static_abilities::StaticAbilityId::Vigilance
        || !vigilance.additional_modifications.is_empty()
        || !vigilance.runtime_modifications.is_empty()
        || vigilance.condition != Some(Condition::SourceIsUntapped)
        || vigilance.until != Until::EndOfCombat
        || vigilance.lock_filter_at_resolution
    {
        return None;
    }

    Some(format!(
        "you may have {subject} gain \"{subject} can't attack\" until end of combat. If you do, attacking doesn't cause creatures you control to tap this combat if {subject} is untapped"
    ))
}

#[cfg(test)]
mod optional_source_cant_attack_then_vigilance_rule_tests {
    #[test]
    fn legendary_source_round_trips_the_old_vigilance_surface() {
        let oracle = "At the beginning of combat on your turn, you may have Johan gain \"Johan can't attack\" until end of combat. If you do, attacking doesn't cause creatures you control to tap this combat if Johan is untapped.";
        let definition = crate::compiler_test_support::CardDefinitionBuilder::new(
            crate::ids::CardId::new(),
            "Johan",
        )
        .supertypes(vec![crate::types::Supertype::Legendary])
        .card_types(vec![crate::types::CardType::Creature])
        .parse_text(oracle)
        .expect("Johan-style combat choice should compile");

        assert_eq!(
            crate::compiled_text::compiled_text_lines(&definition),
            vec![oracle.to_string()],
            "{definition:#?}"
        );
    }
}

fn describe_destroy_source_and_triggering_attacker(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    let blocks = triggered
        .trigger
        .downcast_ref::<crate::triggers::ThisBlocksObjectTrigger>()?;
    if blocks.min_blocked_objects.is_some() {
        return None;
    }
    let [segment] = triggered.effects.segments.as_slice() else {
        return None;
    };
    if !segment.self_replacements.is_empty() {
        return None;
    }
    let (tag, destroy_source, destroy_attacker) = match segment.default_effects.as_slice() {
        [tag, destroy_source, destroy_attacker] => (tag, destroy_source, destroy_attacker),
        [tag, coordinated] => {
            let sequence = coordinated.downcast_ref::<crate::effects::SequenceEffect>()?;
            if sequence.surface != ironsmith_core::SequenceSurface::Coordinated {
                return None;
            }
            let [destroy_source, destroy_attacker] = sequence.effects.as_slice() else {
                return None;
            };
            (tag, destroy_source, destroy_attacker)
        }
        _ => return None,
    };
    let tag = tag.downcast_ref::<crate::effects::TagTriggeringAttackerEffect>()?;
    if tag.filter.as_ref() != Some(&blocks.blocked_filter) {
        return None;
    }
    let destroy_source = unwrap_basic_tag_wrappers(destroy_source)
        .downcast_ref::<crate::effects::DestroyEffect>()?;
    let destroy_attacker = unwrap_basic_tag_wrappers(destroy_attacker)
        .downcast_ref::<crate::effects::DestroyEffect>()?;
    if !matches!(destroy_source.spec.base(), ChooseSpec::Source)
        || !matches!(destroy_attacker.spec.base(), ChooseSpec::Tagged(candidate) if candidate == &tag.tag)
    {
        return None;
    }
    Some("Destroy both creatures".to_string())
}

/// Recombine an attack-triggered temporary quoted restriction with the
/// defending player's sacrifice payment. The compiler stores the sacrifice
/// as an executable `UnlessPays` cost and the quoted rule as a typed static
/// ability grant; this surface is valid only after proving both structures.
fn describe_attack_grant_unblockable_unless_defender_sacrifices(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    triggered
        .trigger
        .downcast_ref::<crate::triggers::ThisAttacksTrigger>()?;
    if triggered.intervening_if.is_some() || !triggered.choices.is_empty() {
        return None;
    }
    let [segment] = triggered.effects.segments.as_slice() else {
        return None;
    };
    if !segment.self_replacements.is_empty() {
        return None;
    }
    let [effect] = segment.default_effects.as_slice() else {
        return None;
    };
    let unless =
        unwrap_basic_tag_wrappers(effect).downcast_ref::<crate::effects::UnlessPaysEffect>()?;
    if unless.player != PlayerFilter::Defending
        || unless.leading_surface
        || unless.before_delayed_step
    {
        return None;
    }
    let [cost] = unless.cost.as_all()? else {
        return None;
    };
    let sacrifice = sacrifice_view(cost.effect_ref()?)?;
    if sacrifice.filter != &ObjectFilter::creature()
        || sacrifice.count.unhinted() != &Value::Fixed(1)
        || sacrifice.player != &PlayerFilter::You
    {
        return None;
    }

    let [grant_effect] = unless.effects.as_slice() else {
        return None;
    };
    let grant = unwrap_basic_tag_wrappers(grant_effect)
        .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    if grant.until != Until::EndOfTurn
        || grant.condition.is_some()
        || !grant.additional_modifications.is_empty()
        || !grant.runtime_modifications.is_empty()
        || !(matches!(grant.target, crate::continuous::EffectTarget::Source)
            || grant
                .target_spec
                .as_ref()
                .is_some_and(|target| matches!(target.unhinted(), ChooseSpec::Source)))
    {
        return None;
    }
    let crate::continuous::Modification::AddAbility(ability) = grant.modification.as_ref()? else {
        return None;
    };
    let (crate::effect::Restriction::BlockSpecificAttacker { blockers, attacker }, _, condition) =
        ability.rule_restriction_parts()?
    else {
        return None;
    };
    if condition.is_some()
        || blockers != &ObjectFilter::creature()
        || attacker != &ObjectFilter::source()
    {
        return None;
    }

    Some(
        "it gains \"this creature can't be blocked\" until end of turn unless defending player sacrifices a creature of their choice"
            .to_string(),
    )
}

/// Render an excess-damage trigger whose follow-up reuses both typed pieces
/// of the triggering event: its numeric excess and its damaged permanent.
fn describe_excess_noncombat_damage_to_other_target(
    triggered: &crate::ability::TriggeredAbility,
    fallback_subject: &str,
) -> Option<String> {
    let trigger = triggered
        .trigger
        .downcast_ref::<crate::triggers::IsDealtDamageTrigger>()?;
    if trigger.combat_only || !trigger.noncombat_only || !trigger.excess_only {
        return None;
    }
    let [segment] = triggered.effects.segments.as_slice() else {
        return None;
    };
    if !segment.self_replacements.is_empty() {
        return None;
    }
    let [tag_effect, damage_effect] = segment.default_effects.as_slice() else {
        return None;
    };
    let damaged = tag_effect.downcast_ref::<crate::effects::TagTriggeringDamageTargetEffect>()?;
    let unwrapped_damage = unwrap_basic_tag_wrappers(damage_effect);
    let (damage, source_subject) = if let Some(with_source) =
        unwrapped_damage.downcast_ref::<crate::effects::ExecuteWithSourceEffect>()
    {
        if !matches!(with_source.source.unhinted(), ChooseSpec::Source) {
            return None;
        }
        let damage = unwrap_basic_tag_wrappers(&with_source.effect)
            .downcast_ref::<crate::effects::DealDamageEffect>()?;
        let source_subject = with_source
            .source
            .source_reference_surface()
            .map(crate::target::SourceReferenceSurface::display_text)
            .unwrap_or_else(|| fallback_subject.to_string());
        (damage, source_subject)
    } else {
        (
            unwrapped_damage.downcast_ref::<crate::effects::DealDamageEffect>()?,
            fallback_subject.to_string(),
        )
    };
    if damage.source_is_combat
        || damage.unpreventable
        || !damage
            .amount
            .has_surface_hint(ironsmith_core::ValueSurfaceHint::EqualTo)
        || !matches!(
            damage.amount.unhinted(),
            Value::EventValue(EventValueSpec::Amount)
        )
    {
        return None;
    }
    let ChooseSpec::Target(target) = damage.target.unhinted() else {
        return None;
    };
    let ChooseSpec::ObjectOrPlayer(object_filter, PlayerFilter::Any) = target.unhinted() else {
        return None;
    };
    let expected_filter = ObjectFilter::permanent().not_tagged(damaged.tag.clone());
    if object_filter != &expected_filter {
        return None;
    }

    Some(format!(
        "{source_subject} deals damage equal to the excess to any target other than that permanent"
    ))
}

#[cfg(test)]
#[test]
fn attack_grant_unblockable_unless_defender_sacrifices_is_structural() {
    let grant = Effect::new(crate::effects::ApplyContinuousEffect::with_spec(
        ChooseSpec::Source,
        crate::continuous::Modification::AddAbility(
            crate::static_abilities::StaticAbility::restriction(
                crate::effect::Restriction::block_specific_attacker(
                    ObjectFilter::creature(),
                    ObjectFilter::source(),
                ),
                "This creature can't be blocked.".to_string(),
            ),
        ),
        Until::EndOfTurn,
    ));
    let unless = Effect::new(crate::effects::UnlessPaysEffect::new_total_cost(
        vec![grant],
        PlayerFilter::Defending,
        crate::cost::TotalCost::from_costs(vec![crate::costs::Cost::sacrifice(
            ObjectFilter::creature(),
        )]),
    ));
    let triggered = crate::ability::TriggeredAbility {
        trigger: crate::triggers::Trigger::this_attacks(),
        effects: crate::resolution::ResolutionProgram::from_effects(vec![unless]),
        choices: Vec::new(),
        intervening_if: None,
        presentation_label: None,
    };

    assert_eq!(
        describe_attack_grant_unblockable_unless_defender_sacrifices(&triggered).as_deref(),
        Some(
            "it gains \"this creature can't be blocked\" until end of turn unless defending player sacrifices a creature of their choice"
        )
    );
    assert_eq!(
        describe_triggered_resolution_text(&triggered, "this creature").as_deref(),
        Some(
            "it gains \"this creature can't be blocked\" until end of turn unless defending player sacrifices a creature of their choice"
        )
    );
}

#[cfg(test)]
#[test]
fn excess_noncombat_damage_followup_reuses_event_amount_and_permanent_identity() {
    let damaged = TagKey::from("damaged");
    let source = ChooseSpec::Source.with_surface_hint(
        crate::target::ChooseSpecSurfaceHint::SourceReference(
            crate::target::SourceReferenceSurface::FullName("Excess Herald".to_string()),
        ),
    );
    let target = ChooseSpec::target(ChooseSpec::ObjectOrPlayer(
        ObjectFilter::permanent().not_tagged(damaged.clone()),
        PlayerFilter::Any,
    ));
    let damage = Effect::new(crate::effects::ExecuteWithSourceEffect::new(
        source,
        Effect::deal_damage(
            Value::EventValue(EventValueSpec::Amount)
                .with_surface_hint(ironsmith_core::ValueSurfaceHint::EqualTo),
            target,
        ),
    ));
    let mut trigger_filter = ObjectFilter::default();
    trigger_filter.card_types = vec![CardType::Creature, CardType::Planeswalker];
    trigger_filter.controller = Some(PlayerFilter::Opponent);
    let triggered = crate::ability::TriggeredAbility {
        trigger: crate::triggers::Trigger::is_dealt_excess_noncombat_damage(ChooseSpec::Object(
            trigger_filter,
        )),
        effects: crate::resolution::ResolutionProgram::from_effects(vec![
            Effect::tag_triggering_damage_target(damaged),
            damage,
        ]),
        choices: Vec::new(),
        intervening_if: None,
        presentation_label: None,
    };

    let expected =
        "Excess Herald deals damage equal to the excess to any target other than that permanent";
    assert_eq!(
        describe_excess_noncombat_damage_to_other_target(&triggered, "this creature").as_deref(),
        Some(expected)
    );
    assert_eq!(
        describe_triggered_resolution_text(&triggered, "this creature").as_deref(),
        Some(expected)
    );

    let mut implicit_source = triggered.clone();
    implicit_source.effects.segments[0].default_effects[1] = Effect::deal_damage(
        Value::EventValue(EventValueSpec::Amount)
            .with_surface_hint(ironsmith_core::ValueSurfaceHint::EqualTo),
        ChooseSpec::target(ChooseSpec::ObjectOrPlayer(
            ObjectFilter::permanent().not_tagged(TagKey::from("damaged")),
            PlayerFilter::Any,
        )),
    );
    assert_eq!(
        describe_excess_noncombat_damage_to_other_target(&implicit_source, "Excess Herald")
            .as_deref(),
        Some(expected)
    );

    let mut changed_target = implicit_source;
    changed_target.effects.segments[0].default_effects[1] = Effect::deal_damage(
        Value::EventValue(EventValueSpec::Amount)
            .with_surface_hint(ironsmith_core::ValueSurfaceHint::EqualTo),
        ChooseSpec::target(ChooseSpec::ObjectOrPlayer(
            ObjectFilter::permanent(),
            PlayerFilter::Any,
        )),
    );
    assert_eq!(
        describe_excess_noncombat_damage_to_other_target(&changed_target, "Excess Herald"),
        None
    );
}

/// Render the linked optional-damage/no-combat-assignment program only after
/// proving the same unblocked attacker supplies the damage, its power basis,
/// the deciding controller, and the conditional followup.
fn describe_unblocked_attacker_controller_damage_offer(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    triggered
        .trigger
        .downcast_ref::<crate::triggers::combat::AttacksAndIsntBlockedTrigger>()?;
    if triggered.intervening_if.is_some() || triggered.presentation_label.is_some() {
        return None;
    }
    let [offer_segment, result_segment] = triggered.effects.segments.as_slice() else {
        return None;
    };
    if !offer_segment.self_replacements.is_empty()
        || !result_segment.self_replacements.is_empty()
        || offer_segment.starts_new_source_line
        || result_segment.starts_new_source_line
    {
        return None;
    }

    let [tag_effect, offer_effect] = offer_segment.default_effects.as_slice() else {
        return None;
    };
    let triggering = tag_effect.downcast_ref::<crate::effects::TagTriggeringObjectEffect>()?;
    let offer = offer_effect.downcast_ref::<crate::effects::WithIdEffect>()?;
    let may = offer.effect.downcast_ref::<crate::effects::MayEffect>()?;
    if may.fallback != crate::decision::FallbackStrategy::Decline
        || !matches!(
            may.decider.as_ref(),
            Some(PlayerFilter::ControllerOf(crate::filter::ObjectRef::Tagged(tag)))
                if tag.as_str() == triggering.tag.as_str()
        )
    {
        return None;
    }
    let [announced_target] = triggered.choices.as_slice() else {
        return None;
    };
    let damage_effect = match may.effects.as_slice() {
        [damage_effect] => damage_effect,
        [target_effect, damage_effect] => {
            let target_only = target_effect.downcast_ref::<crate::effects::TargetOnlyEffect>()?;
            if &target_only.target != announced_target
                || target_only.chooser.is_some()
                || target_only.explicit_declaration
            {
                return None;
            }
            damage_effect
        }
        _ => return None,
    };
    let with_source = unwrap_basic_tag_wrappers(damage_effect)
        .downcast_ref::<crate::effects::ExecuteWithSourceEffect>()?;
    if !matches!(
        with_source.source.unhinted(),
        ChooseSpec::Tagged(tag) if tag.as_str() == triggering.tag.as_str()
    ) {
        return None;
    }
    let damage = with_source
        .effect
        .downcast_ref::<crate::effects::DealDamageEffect>()?;
    if damage.source_is_combat || damage.unpreventable {
        return None;
    }
    let Value::Add(power, offset) = damage.amount.unhinted() else {
        return None;
    };
    if !matches!(
        power.unhinted(),
        Value::PowerOf(spec)
            if matches!(spec.unhinted(), ChooseSpec::Tagged(tag) if tag.as_str() == triggering.tag.as_str())
    ) || offset.unhinted() != &Value::Fixed(2)
    {
        return None;
    }
    let ChooseSpec::Target(target) = damage.target.unhinted() else {
        return None;
    };
    let ChooseSpec::Object(target_filter) = target.unhinted() else {
        return None;
    };
    if announced_target != &damage.target {
        return None;
    }
    let mut target_filter = target_filter.clone();
    let source_exclusions = target_filter
        .tagged_constraints
        .iter()
        .filter(|constraint| {
            constraint.relation == crate::filter::TaggedOpbjectRelation::IsNotTaggedObject
                && constraint.tag.as_str() == triggering.tag.as_str()
        })
        .count();
    if source_exclusions != 1 {
        return None;
    }
    target_filter.tagged_constraints.retain(|constraint| {
        !(constraint.relation == crate::filter::TaggedOpbjectRelation::IsNotTaggedObject
            && constraint.tag.as_str() == triggering.tag.as_str())
    });
    target_filter.union_surface = Default::default();
    target_filter.set_explicit_card_type_noun(None);
    target_filter.source_surface = None;
    if target_filter != ObjectFilter::creature().other() {
        return None;
    }

    let [result_effect] = result_segment.default_effects.as_slice() else {
        return None;
    };
    let result = result_effect.downcast_ref::<crate::effects::IfEffect>()?;
    if result.condition != offer.id
        || result.predicate != EffectPredicate::Happened
        || !result.else_.is_empty()
        || result.prior_result_replacement_surface
    {
        return None;
    }
    let [assignment_effect] = result.then.as_slice() else {
        return None;
    };
    let assignment =
        assignment_effect.downcast_ref::<crate::effects::AssignNoCombatDamageEffect>()?;
    if assignment.until != Until::EndOfTurn
        || !matches!(
            assignment.source.unhinted(),
            ChooseSpec::Tagged(tag) if tag.as_str() == triggering.tag.as_str()
        )
    {
        return None;
    }

    Some(
        "its controller may have it deal damage equal to its power plus 2 to another target creature. If that player does, the attacking creature assigns no combat damage this turn"
            .to_string(),
    )
}

#[cfg(test)]
mod unblocked_attacker_controller_damage_offer_tests {
    use super::*;

    fn fixture(offset: i32) -> crate::ability::TriggeredAbility {
        let tag = TagKey::from("triggering");
        let target = ChooseSpec::target(ChooseSpec::Object(
            ObjectFilter::creature().other().not_tagged(tag.clone()),
        ));
        let damage = Effect::new(crate::effects::ExecuteWithSourceEffect::new(
            ChooseSpec::Tagged(tag.clone()),
            Effect::deal_damage(
                Value::Add(
                    Box::new(Value::PowerOf(Box::new(ChooseSpec::Tagged(tag.clone())))),
                    Box::new(Value::Fixed(offset)),
                ),
                target.clone(),
            ),
        ));
        let offer_id = ironsmith_core::EffectId(17);
        let offer = Effect::with_id(
            offer_id.0,
            Effect::may_player(
                PlayerFilter::ControllerOf(crate::filter::ObjectRef::tagged(tag.clone())),
                vec![damage],
            ),
        );
        let result = Effect::if_then(
            offer_id,
            EffectPredicate::Happened,
            vec![Effect::assign_no_combat_damage(
                ChooseSpec::Tagged(tag.clone()),
                Until::EndOfTurn,
            )],
        );
        crate::ability::TriggeredAbility {
            trigger: crate::triggers::Trigger::attacks_and_isnt_blocked(
                ObjectFilter::creature().match_tagged(
                    "enchanted",
                    crate::filter::TaggedOpbjectRelation::IsTaggedObject,
                ),
            ),
            effects: crate::resolution::ResolutionProgram::new(vec![
                crate::resolution::ResolutionSegment::from_effects(vec![
                    Effect::tag_triggering_object(tag),
                    offer,
                ]),
                crate::resolution::ResolutionSegment::from_effects(vec![result]),
            ]),
            choices: vec![target],
            intervening_if: None,
            presentation_label: None,
        }
    }

    #[test]
    fn renders_linked_controller_choice_damage_and_combat_assignment() {
        let triggered = fixture(2);
        let expected = "its controller may have it deal damage equal to its power plus 2 to another target creature. If that player does, the attacking creature assigns no combat damage this turn";
        assert_eq!(
            describe_unblocked_attacker_controller_damage_offer(&triggered).as_deref(),
            Some(expected)
        );
        assert_eq!(
            describe_triggered_resolution_text(&triggered, "this Aura").as_deref(),
            Some(expected)
        );
    }

    #[test]
    fn does_not_invent_the_oracle_surface_for_a_different_offset() {
        assert!(describe_unblocked_attacker_controller_damage_offer(&fixture(3)).is_none());
    }
}

/// Render an exact singular creature choice followed by the complement of the
/// source and that choice. The source surface and the tagged exclusion are
/// independent identity proofs; neither may be inferred from a generic
/// `other` filter.
fn describe_choose_creature_then_debuff_source_and_chosen_complement(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    let [choice_segment, debuff_segment] = triggered.effects.segments.as_slice() else {
        return None;
    };
    if choice_segment.starts_new_source_line
        || !choice_segment.self_replacements.is_empty()
        || !debuff_segment.self_replacements.is_empty()
    {
        return None;
    }
    let [choice_effect] = choice_segment.default_effects.as_slice() else {
        return None;
    };
    let choice = unwrap_basic_tag_wrappers(choice_effect)
        .downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    if choice.count.min != 1
        || choice.count.max != Some(1)
        || choice.count.dynamic_x
        || choice.count.up_to_x
        || choice.count.random
        || choice.count.explicit_exactly
        || choice.count_value.is_some()
        || choice.aggregate_constraint.is_some()
        || choice.chooser != PlayerFilter::You
        || choice.zone != Some(Zone::Battlefield)
        || !choice.additional_zones.is_empty()
        || choice.description != "Choose"
        || choice.is_search
        || choice.reveal
        || choice.search_mode != crate::effect::SearchSelectionMode::Exact
        || choice.search_reveal_reference_surface.is_some()
        || choice.search_result_reference_surface.is_some()
        || choice.search_top_in_any_order_surface.is_some()
        || choice.top_only
        || choice.bottom_only
        || choice.replace_tagged_objects
        || !choice.remember_as_chosen_object
    {
        return None;
    }
    let mut choice_filter = choice.filter.clone();
    choice_filter.union_surface = Default::default();
    if choice_filter != ObjectFilter::creature().controlled_by(PlayerFilter::Opponent) {
        return None;
    }

    let [debuff_effect] = debuff_segment.default_effects.as_slice() else {
        return None;
    };
    let debuff_effect = if let Some(sequence) =
        unwrap_basic_tag_wrappers(debuff_effect).downcast_ref::<crate::effects::SequenceEffect>()
        && sequence.surface == ironsmith_core::SequenceSurface::CoordinatedLeadingDuration
        && sequence.result_label.is_none()
        && let [debuff] = sequence.effects.as_slice()
    {
        debuff
    } else {
        debuff_effect
    };
    let debuff = unwrap_basic_tag_wrappers(debuff_effect)
        .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    let crate::continuous::EffectTarget::Filter(filter) = &debuff.target else {
        return None;
    };
    let [chosen_exclusion] = filter.tagged_constraints.as_slice() else {
        return None;
    };
    if chosen_exclusion.relation != crate::filter::TaggedOpbjectRelation::IsNotTaggedObject
        || !(chosen_exclusion.tag == choice.tag
            || chosen_exclusion.tag.as_str() == ironsmith_core::CHOSEN_OBJECTS_TAG)
        || !filter.other
    {
        return None;
    }
    let source = filter
        .source_surface
        .as_ref()
        .map(crate::target::SourceReferenceSurface::display_text)?;
    let mut base_filter = filter.clone();
    base_filter.other = false;
    base_filter.source_surface = None;
    base_filter.tagged_constraints.clear();
    base_filter.union_surface = Default::default();
    if base_filter != ObjectFilter::creature() {
        return None;
    }
    let [
        crate::effects::continuous::RuntimeModification::ModifyPowerToughness { power, toughness },
    ] = debuff.runtime_modifications.as_slice()
    else {
        return None;
    };
    if power.unhinted() != &Value::Fixed(-2)
        || toughness.unhinted() != &Value::Fixed(-2)
        || debuff.until != crate::effect::Until::EndOfTurn
        || debuff.target_spec.is_some()
        || debuff.modification.is_some()
        || !debuff.additional_modifications.is_empty()
        || debuff.condition.is_some()
        || debuff.source_type.is_some()
        || debuff.source_reference_surface.is_some()
        || debuff.set_quantifier_surface.is_some()
        || debuff.type_retention_surface.is_some()
        || debuff.animation_pt_surface.is_some()
        || debuff.animation_duration_surface.is_some()
        || !debuff.lock_filter_at_resolution
        || debuff.resolve_set_pt_values_at_resolution
        || debuff.require_creature_target
    {
        return None;
    }

    let choice_text = describe_effect(choice_effect);
    let choice_text = choice_text
        .strip_prefix("You choose ")
        .map(|selection| format!("choose {selection}"))?;
    Some(format!(
        "{choice_text}. Until end of turn, creatures other than {source} and the chosen creature get -2/-2"
    ))
}

#[cfg(test)]
#[test]
fn chosen_creature_complement_renderer_requires_both_excluded_identities() {
    let chosen = TagKey::from(ironsmith_core::CHOSEN_OBJECTS_TAG);
    let choice = Effect::new(
        crate::effects::ChooseObjectsEffect::new(
            ObjectFilter::creature().controlled_by(PlayerFilter::Opponent),
            1,
            PlayerFilter::You,
            chosen.clone(),
        )
        .in_zone(Zone::Battlefield)
        .remember_as_chosen_object(),
    );
    let source_surface =
        crate::target::SourceReferenceSurface::FullName("Linked Rival".to_string());
    let mut filter = ObjectFilter::creature().not_tagged(chosen);
    filter.other = true;
    filter.source_surface = Some(source_surface);
    let mut debuff = crate::effects::ApplyContinuousEffect::new_runtime(
        crate::continuous::EffectTarget::Filter(filter),
        crate::effects::continuous::RuntimeModification::ModifyPowerToughness {
            power: Value::Fixed(-2),
            toughness: Value::Fixed(-2),
        },
        crate::effect::Until::EndOfTurn,
    );
    debuff.lock_filter_at_resolution = true;
    let triggered = crate::ability::TriggeredAbility {
        trigger: crate::triggers::Trigger::this_enters_battlefield(),
        effects: crate::resolution::ResolutionProgram::new(vec![
            crate::resolution::ResolutionSegment::from_effects(vec![choice]),
            crate::resolution::ResolutionSegment::from_effects(vec![Effect::new(debuff)]),
        ]),
        choices: Vec::new(),
        intervening_if: None,
        presentation_label: None,
    };

    assert_eq!(
        describe_choose_creature_then_debuff_source_and_chosen_complement(&triggered).as_deref(),
        Some(
            "choose a creature an opponent controls. Until end of turn, creatures other than Linked Rival and the chosen creature get -2/-2"
        )
    );

    let mut duration_wrapped = triggered.clone();
    let debuff = duration_wrapped.effects.segments[1].default_effects[0].clone();
    duration_wrapped.effects.segments[1].default_effects[0] = Effect::new(
        crate::effects::SequenceEffect::coordinated_with_leading_duration(vec![debuff]),
    );
    assert_eq!(
        describe_choose_creature_then_debuff_source_and_chosen_complement(&duration_wrapped)
            .as_deref(),
        Some(
            "choose a creature an opponent controls. Until end of turn, creatures other than Linked Rival and the chosen creature get -2/-2"
        )
    );

    let mut sentence_split = duration_wrapped.clone();
    sentence_split.effects.segments[1].starts_new_source_line = true;
    assert_eq!(
        describe_choose_creature_then_debuff_source_and_chosen_complement(&sentence_split)
            .as_deref(),
        Some(
            "choose a creature an opponent controls. Until end of turn, creatures other than Linked Rival and the chosen creature get -2/-2"
        )
    );

    let mut near_miss = triggered.clone();
    let debuff = near_miss.effects.segments[1].default_effects[0]
        .downcast_ref::<crate::effects::ApplyContinuousEffect>()
        .expect("fixture debuff")
        .clone();
    let crate::continuous::EffectTarget::Filter(mut filter) = debuff.target.clone() else {
        unreachable!();
    };
    filter.tagged_constraints.clear();
    let mut debuff = debuff;
    debuff.target = crate::continuous::EffectTarget::Filter(filter);
    near_miss.effects.segments[1].default_effects[0] = Effect::new(debuff);
    assert!(
        describe_choose_creature_then_debuff_source_and_chosen_complement(&near_miss).is_none(),
        "the source-only complement must not invent a chosen-object exclusion"
    );
}

/// Render the exact optional self-exile/collect-evidence procedure while
/// retaining both tagged sets: the source card returned by the reflexive
/// branch and the independent graveyard cards exiled as evidence.
fn describe_optional_self_exile_collect_evidence_then_return(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    let (tag_triggering, optional_with_id, if_effect) = match triggered.effects.segments.as_slice()
    {
        [segment] if segment.self_replacements.is_empty() => {
            let [tag_triggering, optional_with_id, if_effect] = segment.default_effects.as_slice()
            else {
                return None;
            };
            (tag_triggering, optional_with_id, if_effect)
        }
        [first_segment, second_segment]
            if first_segment.self_replacements.is_empty()
                && second_segment.self_replacements.is_empty() =>
        {
            let [tag_triggering, optional_with_id] = first_segment.default_effects.as_slice()
            else {
                return None;
            };
            let [if_effect] = second_segment.default_effects.as_slice() else {
                return None;
            };
            (tag_triggering, optional_with_id, if_effect)
        }
        _ => return None,
    };
    let Some(triggering) =
        tag_triggering.downcast_ref::<crate::effects::TagTriggeringObjectEffect>()
    else {
        return None;
    };
    let with_id = optional_with_id.downcast_ref::<crate::effects::WithIdEffect>()?;
    let optional = with_id.effect.downcast_ref::<crate::effects::MayEffect>()?;
    let (choose_effect, source_exile_effect, evidence_exile_effect, emission) =
        match optional.effects.as_slice() {
            [choose, source_exile, evidence_exile] => (choose, source_exile, evidence_exile, None),
            [choose, source_exile, evidence_exile, emission] => (
                choose,
                source_exile,
                evidence_exile,
                Some(emission.downcast_ref::<crate::effects::EmitKeywordActionEffect>()?),
            ),
            _ => return None,
        };
    let choose = choose_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    let source_exile = source_exile_effect.downcast_ref::<crate::effects::TaggedEffect>()?;
    let source_move = move_to_zone_surface_view(&source_exile.effect)?;
    let evidence_loop =
        evidence_exile_effect.downcast_ref::<crate::effects::ForEachTaggedEffect>()?;
    let [evidence_move_effect] = evidence_loop.effects.as_slice() else {
        return None;
    };
    let evidence_move = evidence_move_effect.downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)?;

    let expected_evidence_filter = ObjectFilter::default()
        .in_zone(Zone::Graveyard)
        .owned_by(PlayerFilter::You)
        .match_tagged(
            triggering.tag.clone(),
            crate::filter::TaggedOpbjectRelation::IsNotTaggedObject,
        );
    let minimum = choose
        .aggregate_constraint
        .as_ref()
        .and_then(|constraint| {
            (constraint.metric == crate::effect::ChoiceAggregateMetric::ManaValue
                && matches!(constraint.maximum.unhinted(), Value::Fixed(i32::MAX)))
            .then_some(constraint.minimum.as_ref())
            .flatten()
        })?;
    let Value::Fixed(minimum) = minimum.unhinted() else {
        return None;
    };
    if *minimum < 0
        || emission.is_some_and(|emit| {
            emit.action != crate::events::KeywordActionKind::CollectEvidence
                || emit.amount != *minimum as u32
                || !emit.object_tags.is_empty()
        })
        || choose.filter != expected_evidence_filter
        || !choose.count.is_any_number()
        || choose.count_value.is_some()
        || choose.chooser != PlayerFilter::You
        || choose.tag != evidence_loop.tag
        || choose.is_search
        || choose.reveal
        || source_exile.tag.as_str() == evidence_loop.tag.as_str()
        || source_move.target != ChooseSpec::Tagged(triggering.tag.clone())
        || source_move.zone != Zone::Exile
        || evidence_move.target != ChooseSpec::Iterated
        || evidence_move.zone != Zone::Exile
    {
        return None;
    }

    let conditional = if_effect.downcast_ref::<crate::effects::IfEffect>()?;
    let [return_effect] = conditional.then.as_slice() else {
        return None;
    };
    let returned = return_effect.downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)?;
    if conditional.condition != with_id.id
        || conditional.predicate != crate::effect::EffectPredicate::Happened
        || !conditional.else_.is_empty()
        || returned.target != ChooseSpec::Tagged(source_exile.tag.clone())
        || returned.zone != Zone::Battlefield
        || !returned.enters_tapped
    {
        return None;
    }

    Some(format!(
        "you may exile it and collect evidence {minimum}. If you do, return this card to the battlefield tapped"
    ))
}

/// Preserve the revealed set as the comparison domain for a per-card
/// same-mana-value test. The runtime loop binds each current card to `__it__`;
/// the condition must compare it with a *different* member of the original
/// revealed tag.
fn describe_reveal_hand_cards_then_create_for_duplicate_mana_values(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    if triggered.trigger.saga_chapters()? != [3] {
        return None;
    }
    let [segment] = triggered.effects.segments.as_slice() else {
        return None;
    };
    if !segment.self_replacements.is_empty() {
        return None;
    }
    let [choose_effect, reveal_effect, iterator_effect] = segment.default_effects.as_slice() else {
        return None;
    };
    let choose = choose_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    let reveal = reveal_effect
        .downcast_ref::<crate::effects::RevealTaggedEffect>()
        .or_else(|| {
            reveal_effect
                .downcast_ref::<crate::effects::WithIdEffect>()?
                .effect
                .downcast_ref::<crate::effects::RevealTaggedEffect>()
        })?;
    let iterator = iterator_effect.downcast_ref::<crate::effects::ForEachTaggedEffect>()?;
    let [conditional_effect] = iterator.effects.as_slice() else {
        return None;
    };
    let conditional = conditional_effect.downcast_ref::<crate::effects::ConditionalEffect>()?;
    let Condition::TaggedObjectMatches(iterated_tag, comparison_filter) = &conditional.condition
    else {
        return None;
    };
    let mut expected_comparison = ObjectFilter::default().match_tagged(
        choose.tag.clone(),
        crate::filter::TaggedOpbjectRelation::SameManaValueAsAnotherTagged,
    );
    expected_comparison.zone = None;

    let mut expected_choice = ObjectFilter::default()
        .in_zone(Zone::Hand)
        .owned_by(PlayerFilter::You);
    expected_choice.excluded_card_types = vec![CardType::Land];
    expected_choice.set_explicit_card_noun(true);
    if choose.filter != expected_choice
        || choose.count != crate::effect::ChoiceCount::up_to(5)
        || choose.count_value.is_some()
        || choose.chooser != PlayerFilter::You
        || choose.zone != Some(Zone::Hand)
        || choose.aggregate_constraint.is_some()
        || choose.is_search
        || choose.reveal
        || reveal.tag != choose.tag
        || iterator.tag != choose.tag
        || iterated_tag.as_str() != "__it__"
        || comparison_filter != &expected_comparison
        || conditional.surface != ironsmith_core::ConditionalSurface::TrailingIf
        || !conditional.if_false.is_empty()
    {
        return None;
    }
    let [create_effect] = conditional.if_true.as_slice() else {
        return None;
    };
    let create = create_effect.downcast_ref::<crate::effects::CreateTokenEffect>()?;
    if create.count != Value::Fixed(1)
        || create.controller != PlayerFilter::You
        || create.token.card.card_types.as_slice() != [CardType::Artifact]
        || create.token.card.subtypes.as_slice() != [Subtype::Treasure]
        || create.enters_tapped
        || create.enters_attacking
    {
        return None;
    }

    Some(
        "reveal up to five nonland cards from your hand. For each of those cards that has the same mana value as another card revealed this way, create a Treasure token"
            .to_string(),
    )
}

fn describe_last_counter_destroy_attached_land_and_damage_controller(
    triggered: &crate::ability::TriggeredAbility,
    subject: &str,
) -> Option<String> {
    let counter = triggered
        .trigger
        .downcast_ref::<crate::triggers::CounterRemovedFromTrigger>()?;
    if !counter.last
        || !counter.one_or_more
        || counter.caused_by_source
        || counter.counter_type.is_none()
        || !counter.filter.source
    {
        return None;
    }
    let [segment] = triggered.effects.segments.as_slice() else {
        return None;
    };
    if !segment.self_replacements.is_empty() {
        return None;
    }
    let effects = segment.default_effects.as_slice();
    let (destroy_effect, damage_effect) = if let [destroy_effect, damage_effect] = effects
        && unwrap_tag_wrapped_effect(destroy_effect)
            .downcast_ref::<crate::effects::DestroyEffect>()
            .is_some()
        && damage_with_source_view(damage_effect).is_some()
    {
        (destroy_effect, damage_effect)
    } else {
        let [tag_effect, sequence_effect] = effects else {
            return None;
        };
        let tag_attached =
            tag_effect.downcast_ref::<crate::effects::TagAttachedToSourceEffect>()?;
        let sequence = sequence_effect.downcast_ref::<crate::effects::SequenceEffect>()?;
        let [destroy_effect, damage_effect] = sequence.effects.as_slice() else {
            return None;
        };
        if tag_attached.tag.as_str() != "enchanted"
            || sequence.surface != ironsmith_core::SequenceSurface::Coordinated
            || sequence.result_label.is_some()
        {
            return None;
        }
        (destroy_effect, damage_effect)
    };
    let destroy_tag = coordinated_effect_tag(destroy_effect);
    let destroy = unwrap_tag_wrapped_effect(destroy_effect)
        .downcast_ref::<crate::effects::DestroyEffect>()?;
    let ChooseSpec::Object(attached_filter) = destroy.spec.base() else {
        return None;
    };
    let mut actual = attached_filter.clone();
    actual.zone = None;
    let mut expected = ObjectFilter::default();
    expected.card_types.push(CardType::Land);
    expected = expected.match_tagged(
        TagKey::from("enchanted"),
        crate::filter::TaggedOpbjectRelation::IsTaggedObject,
    );
    if actual != expected {
        return None;
    }

    let (damage_source, damage) = damage_with_source_view(damage_effect)?;
    if damage.source_is_combat || damage.unpreventable {
        return None;
    }
    if damage_source.is_some_and(|source| !matches!(source.unhinted(), ChooseSpec::Source)) {
        return None;
    }
    let controller_tag = match damage.target.base() {
        ChooseSpec::Player(
            PlayerFilter::ControllerOf(crate::target::ObjectRef::Tagged(tag))
            | PlayerFilter::AliasedControllerOf(crate::target::ObjectRef::Tagged(tag)),
        ) => tag,
        _ => return None,
    };
    if controller_tag.as_str() != "enchanted" && destroy_tag != Some(controller_tag) {
        return None;
    }

    Some(format!(
        "destroy enchanted land and {subject} deals {} damage to that land's controller",
        describe_value(&damage.amount)
    ))
}

#[cfg(test)]
mod last_counter_attached_land_resolution_tests {
    use super::*;

    fn ability(controller_tag: &str) -> crate::ability::TriggeredAbility {
        let mut attached_land = ObjectFilter::default();
        attached_land.card_types.push(CardType::Land);
        attached_land = attached_land.match_tagged(
            TagKey::from("enchanted"),
            crate::filter::TaggedOpbjectRelation::IsTaggedObject,
        );
        let destroy = Effect::new(crate::effects::DestroyEffect::with_spec(
            ChooseSpec::Object(attached_land),
        ))
        .tag("destroyed");
        let damage = Effect::deal_damage(
            Value::Fixed(2),
            ChooseSpec::Player(PlayerFilter::ControllerOf(
                crate::target::ObjectRef::Tagged(TagKey::from(controller_tag)),
            )),
        );
        crate::ability::TriggeredAbility {
            trigger: crate::triggers::Trigger::new(
                crate::triggers::CounterRemovedFromTrigger::new(ObjectFilter::source())
                    .counter_type(crate::object::CounterType::Named("ore".into()))
                    .one_or_more()
                    .last(),
            ),
            effects: crate::resolution::ResolutionProgram::from_effects(vec![destroy, damage]),
            choices: Vec::new(),
            intervening_if: None,
            presentation_label: None,
        }
    }

    fn attachment_setup_and_coordinated_ability() -> crate::ability::TriggeredAbility {
        let mut attached_land = ObjectFilter::default();
        attached_land.card_types.push(CardType::Land);
        attached_land = attached_land.match_tagged(
            TagKey::from("enchanted"),
            crate::filter::TaggedOpbjectRelation::IsTaggedObject,
        );
        let destroyed_tag = TagKey::from("destroyed_0");
        let destroy = Effect::new(crate::effects::DestroyEffect::with_spec(
            ChooseSpec::Object(attached_land),
        ))
        .tag(destroyed_tag.clone());
        let damage = Effect::new(crate::effects::ExecuteWithSourceEffect::new(
            ChooseSpec::Source,
            Effect::deal_damage(
                Value::Fixed(2),
                ChooseSpec::Player(PlayerFilter::ControllerOf(
                    crate::target::ObjectRef::Tagged(destroyed_tag),
                )),
            ),
        ));
        crate::ability::TriggeredAbility {
            trigger: crate::triggers::Trigger::new(
                crate::triggers::CounterRemovedFromTrigger::new(ObjectFilter::source())
                    .counter_type(crate::object::CounterType::Named("ore".into()))
                    .one_or_more()
                    .last(),
            ),
            effects: crate::resolution::ResolutionProgram::from_effects(vec![
                Effect::new(crate::effects::TagAttachedToSourceEffect::new(
                    TagKey::from("enchanted"),
                )),
                Effect::new(crate::effects::SequenceEffect::coordinated(vec![
                    destroy, damage,
                ])),
            ]),
            choices: Vec::new(),
            intervening_if: None,
            presentation_label: None,
        }
    }

    #[test]
    fn last_counter_payload_preserves_attached_land_and_source_subject() {
        assert_eq!(
            describe_last_counter_destroy_attached_land_and_damage_controller(
                &ability("enchanted"),
                "this Aura",
            )
            .as_deref(),
            Some("destroy enchanted land and this Aura deals 2 damage to that land's controller")
        );
        assert_eq!(
            describe_last_counter_destroy_attached_land_and_damage_controller(
                &attachment_setup_and_coordinated_ability(),
                "this Aura",
            )
            .as_deref(),
            Some("destroy enchanted land and this Aura deals 2 damage to that land's controller")
        );
    }

    #[test]
    fn last_counter_payload_rejects_an_unrelated_controller_tag() {
        assert!(
            describe_last_counter_destroy_attached_land_and_damage_controller(
                &ability("another"),
                "this Aura",
            )
            .is_none()
        );
    }
}

/// Rejoin an attack trigger's optional dynamic subtype sacrifice with its
/// reflexive same-set pump and keyword grant. Every relationship is carried
/// by typed effect IDs, tags, and target specs; the renderer only restores the
/// authored compact "When you do" and plural coordinated-verb surface.
fn describe_attack_optional_dynamic_sacrifice_then_group_grant(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    if !triggered.choices.is_empty()
        || triggered.intervening_if.is_some()
        || triggered.presentation_label.is_some()
    {
        return None;
    }
    let attacks = triggered
        .trigger
        .downcast_ref::<crate::triggers::AttacksTrigger>()?;
    if !attacks.one_or_more
        || attacks.min_total_attackers != 1
        || attacks.max_total_attackers.is_some()
        || attacks.filter != ObjectFilter::creature().controlled_by(PlayerFilter::You)
    {
        return None;
    }

    let [sacrifice_segment, reflexive_segment] = triggered.effects.segments.as_slice() else {
        return None;
    };
    if [sacrifice_segment, reflexive_segment]
        .iter()
        .any(|segment| !segment.self_replacements.is_empty() || segment.starts_new_source_line)
    {
        return None;
    }
    let [sacrifice_root] = sacrifice_segment.default_effects.as_slice() else {
        return None;
    };
    let with_id = sacrifice_root.downcast_ref::<crate::effects::WithIdEffect>()?;
    let may = with_id.effect.downcast_ref::<crate::effects::MayEffect>()?;
    if may.decider != Some(PlayerFilter::You)
        || may.fallback != crate::decision::FallbackStrategy::Decline
    {
        return None;
    }
    let [choose_effect, sacrifice_effect] = may.effects.as_slice() else {
        return None;
    };
    let choose = choose_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    let [_sacrificed_subtype] = choose.filter.subtypes.as_slice() else {
        return None;
    };
    let mut normalized_choose_filter = choose.filter.clone();
    normalized_choose_filter.subtypes.clear();
    if normalized_choose_filter != ObjectFilter::default()
        || choose.count.min != 0
        || choose.count.max.is_some()
        || !choose.count.dynamic_x
        || choose.count.up_to_x
        || choose.count.random
        || choose.count_value.is_some()
        || choose.aggregate_constraint.is_some()
        || choose.chooser != PlayerFilter::You
        || choose.zone != Some(Zone::Battlefield)
        || !choose.additional_zones.is_empty()
        || choose.is_search
        || choose.reveal
        || choose.top_only
        || choose.bottom_only
        || choose.replace_tagged_objects
        || choose.remember_as_chosen_object
    {
        return None;
    }
    let sacrifice =
        sacrifice_effect.downcast_ref::<crate::effects::zones::SacrificePlayerEffect>()?;
    let Value::Count(count_filter) = sacrifice.count.unhinted() else {
        return None;
    };
    if sacrifice.player != PlayerFilter::You
        || sacrifice.filter != ObjectFilter::tagged(choose.tag.clone())
        || *count_filter != ObjectFilter::tagged(choose.tag.clone())
    {
        return None;
    }

    let [reflexive_root] = reflexive_segment.default_effects.as_slice() else {
        return None;
    };
    let reflexive = reflexive_root.downcast_ref::<crate::effects::ReflexiveTriggerEffect>()?;
    if reflexive.condition != with_id.id
        || reflexive.predicate != crate::effect::EffectPredicate::Happened
    {
        return None;
    }
    let [sequence_effect] = reflexive.effects.as_slice() else {
        return None;
    };
    let sequence = sequence_effect.downcast_ref::<crate::effects::SequenceEffect>()?;
    if !matches!(
        sequence.surface,
        ironsmith_core::SequenceSurface::ResultConjunction {
            leading_duration: false
        }
    ) || sequence.result_label.is_some()
    {
        return None;
    }
    let [pump_effect, _] = sequence.effects.as_slice() else {
        return None;
    };
    let pump = unwrap_basic_tag_wrappers(pump_effect)
        .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    if reflexive.choices.as_slice() != [pump.target_spec.as_ref()?.clone()] {
        return None;
    }
    let result = describe_targeted_pump_then_grant_same_objects(&sequence.effects)?;
    let sacrifice_text = lowercase_first(describe_effect(sacrifice_root).trim_end_matches('.'));
    if sacrifice_text.contains(". ") {
        return None;
    }
    Some(format!(
        "{sacrifice_text}. When you do, {}",
        lowercase_first(&result)
    ))
}

/// Rejoin an intervening-if legal-target choice with the exact spell copy and
/// fixed retarget that consume it. Lowering keeps the three authored
/// instructions in separate source segments, so the ordinary per-segment
/// list renderer cannot see that "those creatures" is the same set proved by
/// the intervening condition or that the final assignment consumes the exact
/// chosen-object tag.
fn describe_intervening_legal_target_copy_assignment(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    let Condition::PlayerControls {
        player: PlayerFilter::You,
        filter: condition_filter,
    } = triggered.intervening_if.as_ref()?
    else {
        return None;
    };
    let [choice_segment, copy_segment, retarget_segment] = triggered.effects.segments.as_slice()
    else {
        return None;
    };
    // Sentence segments need not begin new source lines. The result tags
    // below establish the choice/copy/retarget dependency across either form.
    if [choice_segment, copy_segment, retarget_segment]
        .iter()
        .any(|segment| !segment.self_replacements.is_empty())
    {
        return None;
    }
    let [triggering_effect, choice_effect] = choice_segment.default_effects.as_slice() else {
        return None;
    };
    let [copy_effect] = copy_segment.default_effects.as_slice() else {
        return None;
    };
    let [retarget_effect] = retarget_segment.default_effects.as_slice() else {
        return None;
    };
    let triggering =
        triggering_effect.downcast_ref::<crate::effects::TagTriggeringObjectEffect>()?;
    let choice = choice_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    if &choice.filter != condition_filter
        || choice.filter.zone != Some(Zone::Battlefield)
        || choice.filter.controller != Some(PlayerFilter::You)
        || choice.filter.card_types.as_slice() != [CardType::Creature]
        || !choice.filter.other
        || !matches!(
            choice.filter.could_be_targeted_by.as_ref(),
            Some(constraint)
                if matches!(&constraint.stack_object, crate::filter::ObjectRef::Tagged(tag) if tag == &triggering.tag)
        )
        || choice.chooser != PlayerFilter::You
        || !choice.count.is_single()
        || choice.count_value.is_some()
        || choice.aggregate_constraint.is_some()
        || choice.zone != Some(Zone::Battlefield)
        || !choice.additional_zones.is_empty()
        || choice.is_search
    {
        return None;
    }
    let (copied_tag, copy) = tagged_copy_spell_from_effect(copy_effect)?;
    if copy.count != Value::Fixed(1)
        || copy.copier != PlayerFilter::You
        || copy.target_reference_kind != Some(crate::filter::StackObjectKind::Spell)
        || copy.target_reference_pronoun
        || !matches!(&copy.target, ChooseSpec::Tagged(tag) if tag == &triggering.tag)
        || !copy.removed_supertypes.is_empty()
        || copy.has_characteristic_modifiers()
    {
        return None;
    }
    let retarget = retarget_effect.downcast_ref::<crate::effects::RetargetStackObjectEffect>()?;
    if retarget.chooser != PlayerFilter::You
        || retarget.require_change
        || retarget.new_target_restriction.is_some()
        || !matches!(&retarget.target, ChooseSpec::Tagged(tag) if tag == copied_tag)
    {
        return None;
    }
    let Some(fixed) = retarget.mode.fixed_target() else {
        return None;
    };
    if !retarget_fixed_spec_uses_chosen_tag(fixed, &choice.tag) {
        return None;
    }

    Some(
        "Choose one of those creatures. Copy that spell. The copy targets the chosen creature"
            .to_string(),
    )
}

/// A comparison followed by counters equal to that same positive difference
/// can name the relationship instead of spelling out the subtraction again.
fn describe_triggered_power_difference_counters(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<(String, String)> {
    if triggered.effects.segments.len() != 1
        || !triggered.effects.segments[0].self_replacements.is_empty()
    {
        return None;
    }
    let Condition::TaggedObjectMatchedLastKnown(tag, filter) = triggered.intervening_if.as_ref()?
    else {
        return None;
    };
    if tag.as_str() != "triggering" || !triggered.choices.is_empty() {
        return None;
    }
    let Some(crate::filter::Comparison::GreaterThanExpr(threshold)) = &filter.power else {
        return None;
    };
    let mut remainder = filter.clone();
    remainder.power = None;
    if remainder != ObjectFilter::default() {
        return None;
    }
    let Value::PowerOf(reference) = threshold.as_ref() else {
        return None;
    };
    let [tag_effect, counter_effect] = triggered.effects.flattened_default_effects() else {
        return None;
    };
    let tagger = tag_effect.downcast_ref::<crate::effects::TagTriggeringObjectEffect>()?;
    let counters = counter_effect.downcast_ref::<crate::effects::PutCountersEffect>()?;
    if tagger.tag != *tag || counters.distributed || counters.target_count.is_some() {
        return None;
    }
    let dead_power = Value::PowerOf(Box::new(ChooseSpec::Tagged(tag.clone())));
    let difference = Value::Add(
        Box::new(dead_power.clone()),
        Box::new(Value::Scaled(threshold.clone(), -1)),
    );
    // Under the greater-than condition, the absolute difference and the
    // directed subtraction denote the same correlated counter amount.
    let absolute = Value::absolute_difference(dead_power, threshold.as_ref().clone());
    if counters.amount.unhinted() != &difference
        && counters.amount.unhinted() != absolute.unhinted()
    {
        return None;
    }
    // The counter recipient may carry a more precise authored source name.
    // Use it only when it denotes the same object as the compared reference.
    let power = if counters.target.base() == reference.base() {
        Value::PowerOf(Box::new(counters.target.clone()))
    } else {
        threshold.as_ref().clone()
    };
    Some((
        format!("it had power greater than {}", describe_value(&power)),
        format!(
            "Put a number of {} counters on {} equal to the difference",
            describe_counter_type(counters.counter_type),
            describe_choose_spec(&counters.target)
        ),
    ))
}

/// Whether the trigger itself names the player being attacked ("Whenever a
/// creature attacks one of your opponents", "Whenever this creature attacks
/// a player"), so its defending player reads "that player".
fn trigger_names_attacked_player(triggered: &crate::ability::TriggeredAbility) -> bool {
    if let Some(attacks) = triggered.trigger.downcast_ref::<crate::triggers::AttacksTrigger>() {
        return !attacks.one_or_more
            && (attacks.filter.attacking_player_only || attacks.filter.targets_only_player.is_some())
            && matches!(
                attacks.filter.attacking_player_or_planeswalker_controlled_by,
                Some(PlayerFilter::Opponent | PlayerFilter::Any)
            );
    }
    triggered
        .trigger
        .downcast_ref::<crate::triggers::PlayerAttacksOneOrMoreTrigger>()
        .is_some_and(|attacks| {
            matches!(
                attacks.target,
                ironsmith_core::AttackTargetRestriction::Player(PlayerFilter::Opponent)
            )
        })
}

pub(super) fn describe_triggered_resolution_text(
    triggered: &crate::ability::TriggeredAbility,
    subject: &str,
) -> Option<String> {
    ironsmith_core::filter_model::with_attacked_player_named(
        trigger_names_attacked_player(triggered),
        || describe_triggered_resolution_text_scoped(triggered, subject),
    )
}

fn describe_triggered_resolution_text_scoped(
    triggered: &crate::ability::TriggeredAbility,
    subject: &str,
) -> Option<String> {
    use super::single_effects_early::{DAMAGE_BATCH_PLAYER_NOUN, RENDERING_TRIGGERED_RESOLUTION};
    let previous = RENDERING_TRIGGERED_RESOLUTION.with(|flag| flag.replace(true));
    // "Whenever one or more Pirates you control deal damage to your
    // opponents, ... each of those opponents' libraries" (Breeches): the
    // batch's players are named by the trigger's damaged-player filter.
    let batch_noun = triggered
        .trigger
        .downcast_ref::<crate::triggers::combat::DealsDamageTrigger>()
        .filter(|trigger| trigger.damaged_player_one_or_more)
        .and_then(|trigger| match trigger.damaged_player.as_ref() {
            Some(PlayerFilter::Opponent) => Some("opponent"),
            _ => None,
        })
        .unwrap_or("player");
    let previous_noun = DAMAGE_BATCH_PLAYER_NOUN.with(|noun| noun.replace(batch_noun));
    // The triggering stack object, named by the kind its trigger fixes:
    // "counter that spell or ability unless its controller pays {2}"
    // (Diffusion Sliver), "counter that ability" (Strict Proctor).
    // The audit reads the reference by its kind; display text keeps the
    // compact "that source" wording it is scored on.
    let trigger = &triggered.trigger;
    let stack_object_noun = if !ironsmith_core::semantic_audit::semantic_audit_active() {
        None
    } else if trigger
        .downcast_ref::<crate::triggers::BecomesTargetedTrigger>()
        .is_some()
        || trigger
            .downcast_ref::<crate::triggers::BecomesTargetedObjectTrigger>()
            .is_some()
        || trigger
            .downcast_ref::<crate::triggers::BecomesTargetedBySourceControllerTrigger>()
            .is_some()
        || trigger
            .downcast_ref::<crate::triggers::PlayerOrObjectBecomesTargetedBySourceControllerTrigger>()
            .is_some()
    {
        Some("spell or ability")
    } else if trigger
        .downcast_ref::<crate::triggers::AbilityTriggeredTrigger>()
        .is_some()
    {
        Some("ability")
    } else if triggers_on_spell_cast_or_copy(trigger)
        || trigger
            .downcast_ref::<crate::triggers::combat::DealsDamageToTrigger>()
            .is_some_and(|damage| {
                damage.source_filter.stack_kind
                    == Some(ironsmith_core::filter_model::StackObjectKind::Spell)
            })
    {
        // "If that spell's mana value is 5 or greater" (Prismari Pianist),
        // "that spell's controller" (Tephraderm): a cast trigger's object,
        // or a damaging spell, is the spell.
        Some("spell")
    } else {
        None
    };
    let previous_stack_noun = crate::compiled_text::normalize_common::TRIGGERING_STACK_OBJECT_NOUN
        .with(|noun| noun.replace(stack_object_noun));
    // "Whenever a player attacks one of your opponents, that attacking
    // player ...": a trigger on one player's attack against a restricted
    // defender introduces that attacking player.
    let attacking_player_introduced = trigger_introduces_attacking_player(trigger);
    let text = crate::compiled_text::normalize_common::with_attacking_player_introduced(
        attacking_player_introduced,
        || ironsmith_core::filter_model::with_enchanted_player_introduced(
            trigger_introduces_enchanted_player_turn(trigger),
            || {
            ironsmith_core::filter_model::with_triggering_object_spell(
                stack_object_noun == Some("spell"),
                || describe_triggered_resolution_text_inner(triggered, subject),
            )
        }),
    );
    crate::compiled_text::normalize_common::TRIGGERING_STACK_OBJECT_NOUN
        .with(|noun| noun.set(previous_stack_noun));
    DAMAGE_BATCH_PLAYER_NOUN.with(|noun| noun.set(previous_noun));
    RENDERING_TRIGGERED_RESOLUTION.with(|flag| flag.set(previous));
    text
}

/// "At the beginning of combat on enchanted opponent's turn, that player may
/// pay ..." (Overencumbered): the trigger names the enchanted player's turn,
/// so its body reads the player back.
fn trigger_introduces_enchanted_player_turn(trigger: &crate::triggers::Trigger) -> bool {
    trigger
        .downcast_ref::<crate::triggers::BeginningOfCombatTrigger>()
        .is_some_and(|combat| {
            matches!(&combat.player, PlayerFilter::TaggedPlayer(tag) if tag.as_str() == "enchanted")
        })
}

/// "Whenever a player attacks one of your opponents, that attacking player
/// ...": a trigger on one player's attack against a restricted defender
/// introduces that attacking player.
fn trigger_introduces_attacking_player(trigger: &crate::triggers::Trigger) -> bool {
    trigger
        .downcast_ref::<crate::triggers::PlayerAttacksOneOrMoreTrigger>()
        .is_some_and(|attacks| {
            attacks.attacker != PlayerFilter::You
                && !matches!(
                    attacks.target,
                    ironsmith_core::AttackTargetRestriction::Player(PlayerFilter::Any)
                )
        })
        // "Whenever a player attacks one or more of your opponents, that
        // attacking player creates a Treasure token" (Jolene).
        || trigger
            .downcast_ref::<crate::triggers::PlayerAttackDeclarationTrigger>()
            .is_some_and(|attacks| {
                attacks.attacker != PlayerFilter::You && attacks.defender != PlayerFilter::Any
            })
}

/// Whether `trigger` fires on a spell being cast or copied (Magecraft's
/// "cast or copy" is an any-of of both): its object is that spell.
fn triggers_on_spell_cast_or_copy(trigger: &crate::triggers::Trigger) -> bool {
    if let Some(any_of) = trigger.downcast_ref::<crate::triggers::OrTrigger>() {
        return !any_of.triggers.is_empty() && any_of.triggers.iter().all(triggers_on_spell_cast_or_copy);
    }
    trigger.downcast_ref::<crate::triggers::SpellCastTrigger>().is_some()
        || trigger.downcast_ref::<crate::triggers::SpellCopiedTrigger>().is_some()
}

fn describe_triggered_resolution_text_inner(
    triggered: &crate::ability::TriggeredAbility,
    subject: &str,
) -> Option<String> {
    if triggered
        .effects
        .segments
        .iter()
        .all(|segment| segment.self_replacements.is_empty())
    {
        let effects = triggered.effects.flattened_default_effects();
        if let Some(text) = describe_quantified_created_tokens_goaded_forever(effects) {
            return Some(text);
        }
    }
    if let Some((_, text)) = describe_triggered_power_difference_counters(triggered) {
        return Some(text);
    }
    // "target instant or sorcery card in your graveyard gains flashback ...
    // That card gains flashback {0} until end of turn instead if this
    // creature is saddled." (Archmage's Newt): the declared target's grant
    // and its conditional replacement grant read as one target sentence.
    if let [segment] = triggered.effects.segments.as_slice()
        && let Some(text) =
            crate::compiled_text::ast_render::describe_target_flashback_grant_instead_self_replacement(
                segment,
            )
    {
        return Some(lowercase_first(&text));
    }
    if triggered
        .effects
        .segments
        .iter()
        .all(|segment| segment.self_replacements.is_empty())
        && let Some(text) = super::effect_lists::describe_control_gift_then_draw_for_each(
            triggered.effects.flattened_default_effects(),
        )
    {
        return Some(lowercase_first(&text));
    }
    if triggered
        .effects
        .segments
        .iter()
        .all(|segment| segment.self_replacements.is_empty())
        && let Some(text) = super::effect_lists::describe_each_player_reveal_top_chosen_name_split(
            triggered.effects.flattened_default_effects(),
        )
    {
        return Some(lowercase_first(&text));
    }
    // "each opponent chooses money, friends, or secrets. For each player who
    // chose money, ..." (Master of Ceremonies): the named-option program keeps
    // one sentence per option, as it does in a spell.
    if let [segment] = triggered.effects.segments.as_slice()
        && segment.self_replacements.is_empty()
        && let Some(text) =
            super::effect_lists::describe_named_player_option_actions(&segment.default_effects)
    {
        return Some(text);
    }
    // "you and that player each draw a card" (Yume, Chronicler of Valor).
    if let [segment] = triggered.effects.segments.as_slice()
        && segment.self_replacements.is_empty()
        && let Some(text) =
            super::effect_lists::describe_you_and_assisting_player_each_draw(&segment.default_effects)
    {
        return Some(text);
    }
    // "exile the top three cards of your library. Each opponent secretly
    // chooses a number 0 or greater. ... You put a card from among them that
    // wasn't cast this way into your hand." (Itazura, Lingering Wick)
    if let [segment] = triggered.effects.segments.as_slice()
        && segment.self_replacements.is_empty()
        && let Some(text) =
            crate::compiled_text::ast_render::describe_secret_number_chosen_player_cast_effects(
                &segment.default_effects,
                Some(subject),
            )
    {
        return Some(lowercase_first(&text));
    }
    if let [segment] = triggered.effects.segments.as_slice()
        && segment.self_replacements.is_empty()
        && let Some(text) = super::effect_lists::describe_mirrored_reveal_put_creature_then_fight(
            &segment.default_effects,
        )
        .or_else(|| {
            super::effect_lists::describe_top_card_play_with_life_priced_spells(
                &segment.default_effects,
            )
        })
        .or_else(|| {
            super::effect_lists::describe_consult_play_found_then_remainder_bottom(
                &segment.default_effects,
            )
        })
    {
        return Some(lowercase_first(&text));
    }
    if let Some(text) = describe_intervening_legal_target_copy_assignment(triggered) {
        return Some(text);
    }
    if let Some(text) = describe_attack_optional_dynamic_sacrifice_then_group_grant(triggered) {
        return Some(text);
    }
    if let Some(text) = describe_etb_copy_next_spell_when_cast(triggered) {
        return Some(text);
    }
    if let Some(text) = describe_etb_copy_next_filtered_spell_kicked_twice(triggered) {
        return Some(text);
    }
    if let Some(text) =
        describe_last_counter_destroy_attached_land_and_damage_controller(triggered, subject)
    {
        return Some(text);
    }
    if let Some(text) = describe_optional_self_exile_collect_evidence_then_return(triggered) {
        return Some(text);
    }
    if let Some(text) = describe_reveal_hand_cards_then_create_for_duplicate_mana_values(triggered)
    {
        return Some(text);
    }
    if let Some(text) = describe_control_tagged_artifact_then_attach_if_equipment(triggered) {
        return Some(text);
    }
    if let Some(text) = describe_choose_creature_then_debuff_source_and_chosen_complement(triggered)
    {
        return Some(text);
    }
    if let Some(text) = describe_unblocked_attacker_controller_damage_offer(triggered) {
        return Some(text);
    }
    if let Some(text) = describe_destroy_source_and_triggering_attacker(triggered) {
        return Some(text);
    }
    if let Some(text) = describe_attack_grant_unblockable_unless_defender_sacrifices(triggered) {
        return Some(text);
    }
    if let Some(text) = describe_excess_noncombat_damage_to_other_target(triggered, subject) {
        return Some(text);
    }
    if let Some(text) = describe_optional_source_cant_attack_then_vigilance_rule(triggered, subject)
    {
        return Some(text);
    }

    if let Some(text) = describe_upkeep_choose_pay_each_then_untap(triggered) {
        return Some(text);
    }

    if let Some(text) = describe_draw_step_player_life_loss_then_search(triggered) {
        return Some(text);
    }

    if triggered.trigger.saga_chapters().is_some()
        && let [segment] = triggered.effects.segments.as_slice()
        && segment.self_replacements.is_empty()
        && let [first, second] = segment.default_effects.as_slice()
        && let Some(compact) = describe_tap_then_put_counters_same_target(first, second)
        && let Some((tap, counter)) = compact.split_once(" and put ")
    {
        return Some(format!("{tap}. Put {counter}"));
    }

    if let [segment] = triggered.effects.segments.as_slice()
        && segment.self_replacements.is_empty()
        && let Some(text) = describe_you_lose_life_and_draw_additional(&segment.default_effects)
    {
        return Some(text);
    }

    // Preserve the finite player subject on a coordinated trigger whose
    // second action switches to the source object. The general spell-clause
    // renderer intentionally turns leading "you" actions into imperatives,
    // which is not grammatical for "you lose ... and this creature ...".
    if let [segment] = triggered.effects.segments.as_slice()
        && segment.self_replacements.is_empty()
        && let Some(text) = describe_lose_life_then_endure(&segment.default_effects)
    {
        return Some(text);
    }

    if let Some(text) = describe_manifest_dread_graveyard_card_to_hand(triggered) {
        return Some(text);
    }

    if let Some(text) = describe_return_triggering_object_then_remove_all_abilities(triggered) {
        return Some(text);
    }

    if let Some(text) = describe_exile_triggering_object_then_return_source(triggered, subject) {
        return Some(text);
    }

    if let Some(text) = describe_destroy_attached_to_triggering_creature(triggered) {
        return Some(text);
    }

    if let Some(text) = describe_delayed_destroy_attached_to_triggering_creature(triggered) {
        return Some(text);
    }

    if triggered_deals_same_damage_to_each_other_opponent(triggered) {
        return Some("it deals that much damage to each other opponent".to_string());
    }

    if let Some(text) = describe_this_attacks_target_creature_blocks_it(triggered) {
        return Some(text);
    }

    if let Some(keyword) = triggered
        .trigger
        .downcast_ref::<crate::triggers::KeywordActionTrigger>()
        && keyword.action == crate::events::KeywordActionKind::Discover
        && keyword.player == PlayerFilter::You
        && let [segment] = triggered.effects.segments.as_slice()
        && segment.self_replacements.is_empty()
        && let [effect] = segment.default_effects.as_slice()
        && let Some(discover) = effect.downcast_ref::<crate::effects::DiscoverEffect>()
        && discover.player == PlayerFilter::You
        && matches!(
            discover.count,
            crate::effect::Value::EventValue(EventValueSpec::Amount)
        )
    {
        return Some("discover again for the same value".to_string());
    }

    if triggered
        .trigger
        .downcast_ref::<crate::triggers::ThisDealsCombatDamageToPlayerTrigger>()
        .is_some()
        && let [segment] = triggered.effects.segments.as_slice()
        && segment.self_replacements.is_empty()
        && let [effect] = segment.default_effects.as_slice()
        && let Some(surveil) = effect.downcast_ref::<crate::effects::SurveilEffect>()
        && surveil.player == PlayerFilter::You
        && value_prefers_where_x(&surveil.count)
        && matches!(
            surveil.count.unhinted(),
            Value::EventValue(EventValueSpec::Amount)
        )
    {
        return Some(
            "surveil X, where X is the amount of damage it dealt to that player".to_string(),
        );
    }

    if triggered.effects.is_empty() {
        return None;
    }

    // ETB trigger bodies use `it` for ordinary references to the object that
    // entered, but a source-bound phrase (a duration, a linked exile, an
    // attachment) names the source as the trigger does, so it doesn't read
    // as tied to the most recently mentioned target or exiled card.
    let source_bound_subject = triggered
        .trigger
        .downcast_ref::<crate::triggers::zone_changes::ZoneChangeTrigger>()
        .filter(|zone_change| zone_change.this_object)
        .and_then(|zone_change| zone_change.this_object_surface.as_ref())
        .map(crate::target::SourceReferenceSurface::display_text)
        .unwrap_or_else(|| subject.to_string());
    let participant = trigger_participant_reference(triggered);
    let render_program = || {
        if trigger_introduces_each_active_player(triggered) {
            ironsmith_core::filter_model::with_iterated_player_pronoun(|| {
                super::ast_render::describe_resolution_program(&triggered.effects)
            })
        } else {
            super::ast_render::describe_resolution_program(&triggered.effects)
        }
    };
    let render_program = || {
        if trigger_binds_exact_attacked_player(triggered) {
            ironsmith_core::filter_model::with_defending_player_as_attacked_player(render_program)
        } else {
            render_program()
        }
    };
    let self_zone_change = triggered
        .trigger
        .downcast_ref::<crate::triggers::zone_changes::ZoneChangeTrigger>()
        .is_some_and(|zone_change| zone_change.this_object);
    let resolution_subject = if self_zone_change { "it" } else { subject };
    // "Whenever this creature attacks (becomes blocked, blocks), it deals 3
    // damage ...": when the resolution opens with the source's own damage,
    // the trigger has just named the source and the damage reads with the
    // pronoun. An intervening
    // "if" (Gouged Zealot) or an earlier instruction ("If you do, this
    // creature deals ...", Wolf of Devil's Breach) restates the source.
    let self_attack = (triggered
        .trigger
        .downcast_ref::<crate::triggers::combat::ThisAttacksTrigger>()
        .is_some()
        || triggered
            .trigger
            .downcast_ref::<crate::triggers::combat::ThisBecomesBlockedTrigger>()
            .is_some()
        || triggered
            .trigger
            .downcast_ref::<crate::triggers::combat::ThisBlocksTrigger>()
            .is_some())
        && triggered.intervening_if.is_none()
        && triggered
            .effects
            .flattened_default_effects()
            .first()
            .is_some_and(|first| {
                // A sequence opens with its own first instruction ("it deals
                // 2 damage to each attacking creature and each blocking
                // creature", Goblin Swine-Rider).
                let mut first = first;
                while let Some(sequence) = first.downcast_ref::<crate::effects::SequenceEffect>()
                    && let Some(head) = sequence.effects.first()
                {
                    first = head;
                }
                plain_source_damage_amount(first).is_some()
            });
    let mut effects = {
        let _damage_subject = if self_zone_change || self_attack {
            ironsmith_core::filter_model::SourceDamageSubjectScope::install_pronoun("it", subject)
        } else {
            ironsmith_core::filter_model::SourceDamageSubjectScope::install(subject)
        };
        crate::compiled_text::with_source_bound_subject(&source_bound_subject, || {
            crate::compiled_text::normalize_common::with_attacking_player_introduced(
                trigger_introduces_attacking_player(&triggered.trigger),
                || {
                    ironsmith_core::filter_model::with_enchanted_player_introduced(
                        trigger_introduces_enchanted_player_turn(&triggered.trigger),
                        || crate::compiled_text::with_named_reference(participant, render_program),
                    )
                },
            )
        })
    };
    effects = super::super::normalize_chosen_creature_type_surface(&effects);
    effects = rewrite_each_upkeep_active_player_reference(triggered, effects);
    effects = rewrite_per_attacking_player_reference(triggered, effects);
    effects = rewrite_damaged_player_reference_for_damage_trigger(triggered, effects);
    effects = rewrite_triggering_artifact_reference_for_tap_or_ability_trigger(triggered, effects);
    effects = rewrite_source_no_counter_resolution_surface(effects, subject);
    effects = effects;
    effects = rewrite_triggering_source_damage_subject(triggered, effects);
    effects = normalize_ability_self_reference_surface(&effects, resolution_subject);
    if trigger_is_this_attacks(&triggered.trigger)
        && triggered.choices.is_empty()
        && let Some(Condition::SourceMatches(filter)) = triggered.intervening_if.as_ref()
        && describe_exact_keyword_condition("it", filter).is_some()
        && let [segment] = triggered.effects.segments.as_slice()
        && segment.self_replacements.is_empty()
        && let [effect] = segment.default_effects.as_slice()
        && let Some(apply) = structural_unwrap_render_wrappers(effect)
            .downcast_ref::<crate::effects::ApplyContinuousEffect>()
        && apply.target == crate::continuous::EffectTarget::Source
        && apply
            .target_spec
            .as_ref()
            .is_none_or(|spec| matches!(spec.base(), ChooseSpec::Source))
        && let Some(grant) = effects.strip_prefix(&format!("{subject} gains "))
    {
        effects = format!("it gains {grant}");
    }
    effects = split_sacrifice_then_lose_life_resolution(effects);
    if !effects.contains("counts toward your devotion")
        && let Some(color) = triggered_search_devotion_color(triggered)
    {
        effects = format!(
            "{}. {STANDARD_REMINDER_OPEN_SENTINEL}Each {} in the mana costs of permanents you control counts toward your devotion to {}.{STANDARD_REMINDER_CLOSE_SENTINEL}",
            effects.trim_end_matches('.'),
            describe_mana_symbol(ManaSymbol::from_color(color)),
            color.name()
        );
    }
    Some(effects)
}

/// A dynamic mana-value bound can be rendered by a structural search bundle
/// rather than the single-effect search renderer. Preserve the standard
/// devotion reminder at the triggered-resolution boundary after proving that
/// the executable search filter is actually bounded by the controller's
/// devotion.
pub(crate) fn triggered_search_devotion_color(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<crate::color::Color> {
    fn search_devotion_color(effect: &Effect) -> Option<crate::color::Color> {
        if let Some(search) = effect.downcast_ref::<crate::effects::SearchLibraryEffect>()
            && let Some(crate::filter::Comparison::LessThanOrEqualExpr(limit)) =
                &search.filter.mana_value
            && let Value::Devotion {
                player: PlayerFilter::You,
                color,
            } = limit.unhinted()
        {
            return Some(*color);
        }
        if let Some(search) = effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && search.is_search
            && search.chooser == PlayerFilter::You
            && search.zone == Some(Zone::Library)
            && let Some(crate::filter::Comparison::LessThanOrEqualExpr(limit)) =
                &search.filter.mana_value
            && let Value::Devotion {
                player: PlayerFilter::You,
                color,
            } = limit.unhinted()
        {
            return Some(*color);
        }

        let mut found = None;
        effect.visit_child_effects(&mut |child| {
            if found.is_none() {
                found = search_devotion_color(child);
            }
        });
        found
    }

    triggered
        .effects
        .all_effects()
        .into_iter()
        .find_map(search_devotion_color)
}

fn describe_control_tagged_artifact_then_attach_if_equipment(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    let [segment] = triggered.effects.segments.as_slice() else {
        return None;
    };
    if !segment.self_replacements.is_empty() {
        return None;
    }
    let [control_effect, conditional_effect] = segment.default_effects.as_slice() else {
        return None;
    };
    let tagged = control_effect.downcast_ref::<crate::effects::TaggedEffect>()?;
    let control = tagged
        .effect
        .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    if control.target != crate::continuous::EffectTarget::Source
        || control.modification.is_some()
        || !control.additional_modifications.is_empty()
        || control.runtime_modifications.as_slice()
            != [crate::effects::continuous::RuntimeModification::ChangeControllerToEffectController]
        || control.until != Until::Forever
        || control.condition.is_some()
        || control.lock_filter_at_resolution
        || control.resolve_set_pt_values_at_resolution
        || control.require_creature_target
    {
        return None;
    }
    let target_spec = control.target_spec.as_ref()?;
    if !target_spec.is_target()
        || describe_choose_spec(target_spec) != "target artifact with mana value X or less"
    {
        return None;
    }

    let conditional = conditional_effect.downcast_ref::<crate::effects::ConditionalEffect>()?;
    let Condition::TaggedObjectMatches(condition_tag, filter) = &conditional.condition else {
        return None;
    };
    if condition_tag != &tagged.tag
        || conditional.surface != ironsmith_core::ConditionalSurface::LeadingIf
        || !conditional.if_false.is_empty()
        || filter.zone.is_some()
        || !filter.card_types.is_empty()
        || filter.subtypes.as_slice() != [Subtype::Equipment]
        || filter.union_surface.demonstrative_antecedent()
            != Some(ironsmith_core::DemonstrativeAntecedentSurface::Artifact)
    {
        return None;
    }
    let [attach_effect] = conditional.if_true.as_slice() else {
        return None;
    };
    let attach = attach_effect.downcast_ref::<crate::effects::AttachObjectsEffect>()?;
    if attach.individual_targets
        || !choose_spec_references_exact_tag(&attach.objects, &tagged.tag)
        || !matches!(attach.target.base(), ChooseSpec::Source)
    {
        return None;
    }

    Some(
        "gain control of target artifact with mana value X or less. If that artifact is an Equipment, attach it to this creature"
            .to_string(),
    )
}

/// A relative-power block trigger binds two distinct event participants.
/// Preserve the destroy filter's exact tagged identity in the surface instead
/// of collapsing both directions to the ambiguous "that creature."
/// The tagged combat participant a trigger body names by its role.
fn trigger_participant_reference(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<(ChooseSpec, String)> {
    // "Whenever this creature becomes blocked, each creature blocking it
    // gets -1/-1": the trigger tags every blocker, so a continuous effect on
    // that tag covers each of them, not a single "that creature".
    if triggered
        .trigger
        .downcast_ref::<crate::triggers::ThisBecomesBlockedTrigger>()
        .is_some()
        && triggered
            .effects
            .flattened_default_effects()
            .iter()
            .filter_map(|effect| {
                structural_unwrap_render_wrappers(effect)
                    .downcast_ref::<crate::effects::ApplyContinuousEffect>()
            })
            .any(|apply| {
                matches!(
                    apply.target_spec.as_ref().map(ChooseSpec::base),
                    Some(ChooseSpec::Tagged(tag)) if tag.as_str() == "blocking"
                )
            })
    {
        return Some((
            ChooseSpec::Tagged(crate::TagKey::from("blocking")),
            "each creature blocking it".to_string(),
        ));
    }
    relative_power_block_destroy_participant(triggered)
}

fn relative_power_block_destroy_participant(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<(ChooseSpec, String)> {
    let (tag, participant) = if triggered
        .trigger
        .downcast_ref::<crate::triggers::BecomesBlockedByObjectWithLesserPowerTrigger>()
        .is_some()
    {
        ("blocking", "the blocking creature")
    } else if triggered
        .trigger
        .downcast_ref::<crate::triggers::BlocksObjectWithLesserPowerTrigger>()
        .is_some()
    {
        ("blocked", "the attacking creature")
    } else {
        return None;
    };
    let destroy = triggered
        .effects
        .flattened_default_effects()
        .iter()
        .find_map(|effect| effect.downcast_ref::<crate::effects::DestroyEffect>())?;
    let filter = match destroy.spec.base() {
        ChooseSpec::Object(filter) | ChooseSpec::All(filter) => filter,
        _ => return None,
    };
    let [constraint] = filter.tagged_constraints.as_slice() else {
        return None;
    };
    (constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
        && constraint.tag.as_str() == tag)
        .then(|| (destroy.spec.base().clone(), participant.to_string()))
}

/// A player-only attack event binds one concrete attacked player. Object
/// filters retain that identity as `Defending`, while Oracle uses the
/// trigger's demonstrative antecedent ("that player") in its effect.
fn trigger_binds_exact_attacked_player(triggered: &crate::ability::TriggeredAbility) -> bool {
    triggered
        .trigger
        .downcast_ref::<crate::triggers::combat::AttacksTrigger>()
        .is_some_and(|attacks| {
            attacks
                .filter
                .attacking_player_or_planeswalker_controlled_by
                .is_some()
                && attacks.filter.targets_only_player.is_some()
        })
}

fn describe_upkeep_choose_pay_each_then_untap(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    let [setup_segment, result_segment] = triggered.effects.segments.as_slice() else {
        return None;
    };
    if !setup_segment.self_replacements.is_empty() || !result_segment.self_replacements.is_empty() {
        return None;
    }

    let [setup_effect] = setup_segment.default_effects.as_slice() else {
        return None;
    };
    let setup = setup_effect.downcast_ref::<crate::effects::WithIdEffect>()?;
    let may = setup.effect.downcast_ref::<crate::effects::MayEffect>()?;
    if may.decider != Some(PlayerFilter::IteratedPlayer) {
        return None;
    }
    let [sequence_effect] = may.effects.as_slice() else {
        return None;
    };
    let sequence = sequence_effect.downcast_ref::<crate::effects::SequenceEffect>()?;
    let [choose_effect, pay_each_effect] = sequence.effects.as_slice() else {
        return None;
    };
    let choose = choose_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    if choose.chooser != PlayerFilter::IteratedPlayer
        || !choose.count.is_any_number()
        || choose_primary_zone(choose) != Some(Zone::Battlefield)
        || choose.filter.controller != Some(PlayerFilter::IteratedPlayer)
        || !choose.filter.tapped
    {
        return None;
    }
    let pay_each = pay_each_effect.downcast_ref::<crate::effects::ForEachTaggedEffect>()?;
    let [payment_effect] = pay_each.effects.as_slice() else {
        return None;
    };
    let payment = payment_effect.downcast_ref::<crate::effects::PayManaEffect>()?;
    if pay_each.tag != choose.tag
        || payment.player.base() != &ChooseSpec::Player(PlayerFilter::IteratedPlayer)
    {
        return None;
    }

    let [result_effect] = result_segment.default_effects.as_slice() else {
        return None;
    };
    let result = result_effect.downcast_ref::<crate::effects::IfEffect>()?;
    if result.condition != setup.id
        || result.predicate != EffectPredicate::Happened
        || !result.else_.is_empty()
    {
        return None;
    }
    let [untap_effect] = result.then.as_slice() else {
        return None;
    };
    let untap = untap_effect.downcast_ref::<crate::effects::UntapEffect>()?;
    let ChooseSpec::All(untap_filter) = untap.target.base() else {
        return None;
    };
    if !object_filter_has_tag(untap_filter, &choose.tag) {
        return None;
    }

    let mut selected_filter = choose.filter.clone();
    selected_filter.zone = None;
    selected_filter.controller = None;
    selected_filter.tapped = false;
    let selected =
        pluralize_noun_phrase(strip_leading_article(&selected_filter.description()).trim());
    if selected.is_empty() {
        return None;
    }
    let paid_for = if selected_filter.card_types.as_slice() == [CardType::Creature] {
        "creature"
    } else {
        "object"
    };
    Some(format!(
        "That player may choose any number of tapped {selected} they control and pay {} for each {paid_for} chosen this way. If the player does, untap those creatures",
        describe_pay_mana_cost(payment)
    ))
}

fn rewrite_each_upkeep_iterated_player_choice_surface(mut text: String) -> String {
    fn rewrite_single_choice(
        text: &mut String,
        imperative: &str,
        finite_subject: &str,
        required_suffix: &str,
    ) {
        let controlled = " that player controls";
        let mut search_from = 0;
        while let Some(relative_start) = text[search_from..].find(imperative) {
            let start = search_from + relative_start;
            let object_start = start + imperative.len();
            let Some(relative_controlled) = text[object_start..].find(controlled) else {
                break;
            };
            let object_end = object_start + relative_controlled;
            let object = text[object_start..object_end].trim();
            let controlled_end = object_end + controlled.len();
            if !(object.starts_with("a ") || object.starts_with("an "))
                || !text[controlled_end..].starts_with(required_suffix)
            {
                search_from = controlled_end;
                continue;
            }

            let replace_end = controlled_end + required_suffix.len();
            let replacement = format!("{finite_subject}{object} they control{required_suffix}");
            text.replace_range(start..replace_end, &replacement);
            search_from = start + replacement.len();
        }
    }

    // A single indefinite controlled object is chosen by the upkeep player at
    // resolution. The generic effect renderer faithfully describes the filter
    // ("a permanent that player controls") but has no standalone actor field;
    // recover the finite event-player surface while leaving mass instructions
    // such as Noetic Scales' "each creature that player controls" unchanged.
    for (imperative, finite_subject) in [
        ("Return ", "That player returns "),
        ("return ", "that player returns "),
    ] {
        rewrite_single_choice(&mut text, imperative, finite_subject, " to ");
    }
    for (imperative, finite_subject) in [
        ("Untap ", "That player untaps "),
        ("untap ", "that player untaps "),
        ("Tap ", "That player taps "),
        ("tap ", "that player taps "),
    ] {
        rewrite_single_choice(&mut text, imperative, finite_subject, "");
    }
    text
}

/// Contextualize the event participant only when an each-player upkeep
/// trigger proves that the active player is the player just introduced by the
/// trigger. Outside that typed context, "the active player" remains the
/// correct standalone rules term and must not be rewritten.
/// "Whenever a player attacks enchanted player with one or more creatures,
/// that attacking player may discard a card" (Curse of Chaos): a trigger that
/// fires once per attacking player names that player as the trigger's own.
fn rewrite_per_attacking_player_reference(
    triggered: &crate::ability::TriggeredAbility,
    text: String,
) -> String {
    let per_attacking_player = triggered
        .trigger
        .downcast_ref::<crate::triggers::AttacksTrigger>()
        .is_some_and(|attacks| attacks.per_attacking_player);
    if !per_attacking_player {
        return text;
    }
    if let Some(rest) = text.strip_prefix("the attacking player ") {
        return format!("that attacking player {rest}");
    }
    if let Some(rest) = text.strip_prefix("The attacking player ") {
        return format!("That attacking player {rest}");
    }
    // After an intervening condition: "if that opponent has more life ...,
    // that attacking player draws a card" (Breena, the Demagogue).
    text.to_string()
}

/// Each player's upkeep, and each combat (on each player's turn): the
/// trigger introduces the active player, who the body names as "that
/// player" (the iterated player) and whose objects are "they control".
pub(super) fn trigger_introduces_each_active_player(
    triggered: &crate::ability::TriggeredAbility,
) -> bool {
    triggered
        .trigger
        .downcast_ref::<crate::triggers::BeginningOfUpkeepTrigger>()
        .map(|upkeep| upkeep.player == PlayerFilter::Any)
        .or_else(|| {
            triggered
                .trigger
                .downcast_ref::<crate::triggers::BeginningOfCombatTrigger>()
                .map(|combat| combat.player == PlayerFilter::Any)
        })
        == Some(true)
}

pub(super) fn rewrite_each_upkeep_active_player_reference(
    triggered: &crate::ability::TriggeredAbility,
    mut text: String,
) -> String {
    if !trigger_introduces_each_active_player(triggered) {
        return text;
    }

    text = rewrite_each_upkeep_iterated_player_choice_surface(text);

    // Some single-object actions encode the active player in the controlled
    // object filter rather than in an actor presentation field. Recover the
    // authored subject before applying the ordinary pronoun substitutions.
    for (needle, subject) in [
        ("Return the active player's ", "That player returns "),
        ("return the active player's ", "that player returns "),
    ] {
        while let Some(start) = text.find(needle) {
            let object_start = start + needle.len();
            let Some(to_offset) = text[object_start..].find(" to ") else {
                break;
            };
            let object_end = object_start + to_offset;
            let object = text[object_start..object_end].trim();
            if object.is_empty() {
                break;
            }
            let replacement = format!(
                "{subject}{} they control to ",
                with_indefinite_article(object)
            );
            text.replace_range(start..object_end + " to ".len(), &replacement);
        }
    }

    for (needle, subject) in [
        ("Untap the active player's ", "That player untaps "),
        ("untap the active player's ", "that player untaps "),
    ] {
        while let Some(start) = text.find(needle) {
            let object_start = start + needle.len();
            let object_end = [". ", ", then ", "; "]
                .into_iter()
                .filter_map(|delimiter| {
                    text[object_start..]
                        .find(delimiter)
                        .map(|offset| object_start + offset)
                })
                .min()
                .unwrap_or(text.len());
            let object = text[object_start..object_end].trim().trim_end_matches('.');
            if object.is_empty() {
                break;
            }
            let replacement = format!("{subject}{} they control", with_indefinite_article(object));
            text.replace_range(start..object_end, &replacement);
        }
    }

    // A counter put by the ability's controller after the active player's
    // clause names its own actor: "If they do, they can't attack this turn
    // and you put a peace counter on this enchantment."
    fn puts_counters(effect: &Effect) -> bool {
        let mut found = effect.downcast_ref::<crate::effects::PutCountersEffect>().is_some();
        effect.visit_child_effects(&mut |child| found |= puts_counters(child));
        found
    }
    if triggered.effects.all_effects().into_iter().any(puts_counters)
        && let Some(at) = text.find("If they do, they ")
    {
        let sentence_end = text[at..].find(". ").map_or(text.len(), |end| at + end);
        if let Some(offset) = text[at..sentence_end].find(" and put ") {
            text.replace_range(at + offset..at + offset + " and put ".len(), " and you put ");
        }
    }
    text
}

/// Replace the generic triggering-object noun with the concrete card type
/// carried by a typed permanent trigger. The damage renderer cannot recover
/// that type from `ControllerOf(Tagged("triggering"))` alone, but the trigger
/// matcher still has the exact filter that established the reference.
/// "Whenever a creature dies, if another creature is on the battlefield,
/// return the first card to the battlefield ..." (Lifeline): when the
/// intervening condition counts *other* objects of the dying object's own
/// type, a bare pronoun for the returned triggering card is ambiguous between
/// the two. The returned object is the triggering card (now in a graveyard),
/// so it is named as the first-mentioned card.
/// "At the beginning of combat on your turn, if you control five or more
/// Deserts, create that many 1/1 ... tokens." (Desert Warfare): a token count
/// equal to the number of objects the intervening condition just counted is
/// that condition's amount.
/// "At the beginning of your end step, if you control an Employee, a
/// Performer, or a Robot, ... If you control all three, ..." (Done for the
/// Day): a later conjunction requiring every alternative subtype of the
/// trigger's own "an X, a Y, or a Z" condition is that condition's "all N".
pub(super) fn rewrite_intervening_subtype_union_all_followup(
    triggered: &crate::ability::TriggeredAbility,
    text: String,
) -> String {
    let Some(crate::effect::Condition::PlayerControls { player, filter }) =
        triggered.intervening_if.as_ref()
    else {
        return text;
    };
    let count_word = match filter.subtypes.len() {
        3 => "three",
        4 => "four",
        5 => "five",
        _ => return text,
    };
    fn leaves<'a>(
        condition: &'a crate::effect::Condition,
        out: &mut Vec<(&'a PlayerFilter, &'a ObjectFilter)>,
    ) -> bool {
        match condition {
            crate::effect::Condition::And(left, right) => leaves(left, out) && leaves(right, out),
            crate::effect::Condition::PlayerControls { player, filter } => {
                out.push((player, filter));
                true
            }
            _ => false,
        }
    }
    let mut text = text;
    for effect in triggered.effects.flattened_default_effects() {
        let Some(conditional) = structural_unwrap_render_wrappers(effect)
            .downcast_ref::<crate::effects::ConditionalEffect>()
        else {
            continue;
        };
        let mut found = Vec::new();
        if !leaves(&conditional.condition, &mut found) || found.len() != filter.subtypes.len() {
            continue;
        }
        let covers_every_alternative = found.iter().all(|(leaf_player, leaf_filter)| {
            *leaf_player == player
                && leaf_filter.subtypes.len() == 1
                && filter.subtypes.contains(&leaf_filter.subtypes[0])
        }) && filter.subtypes.iter().all(|subtype| {
            found
                .iter()
                .any(|(_, leaf_filter)| leaf_filter.subtypes.first() == Some(subtype))
        });
        if !covers_every_alternative {
            continue;
        }
        let rendered = describe_condition(&conditional.condition);
        let subject = describe_player_filter(player);
        let replacement = format!(
            "{subject} {} all {count_word}",
            player_verb(&subject, "control", "controls")
        );
        text = text.replacen(&rendered, &replacement, 1);
    }
    text
}

/// "At the beginning of each end step, if all lands on the battlefield are
/// Islands, remove all flood counters from them." (Quicksilver Fountain): a
/// per-object instruction over exactly the set the intervening "all X are Y"
/// condition counted refers back to that set.
pub(super) fn rewrite_intervening_counted_set_back_reference(
    triggered: &crate::ability::TriggeredAbility,
    text: String,
) -> String {
    let Some(crate::effect::Condition::ValueComparison {
        left,
        operator: crate::effect::ValueComparisonOperator::Equal,
        right,
    }) = triggered.intervening_if.as_ref()
    else {
        return text;
    };
    let (Value::Count(all), Value::Count(_)) = (left.unhinted(), right.unhinted()) else {
        return text;
    };
    let [effect] = triggered.effects.flattened_default_effects() else {
        return text;
    };
    let Some(for_each) = effect.downcast_ref::<crate::effects::ForEachObject>() else {
        return text;
    };
    if for_each.filter != *all {
        return text;
    }
    let noun = pluralize_noun_phrase(strip_indefinite_article(&all.description()));
    text.replacen(&format!(" from all {noun}"), " from them", 1)
}

/// Whether the trigger's one token creation counts exactly the objects its
/// intervening "if you control N or more ..." counts, so it reads "create
/// that many ... tokens" (Desert Warfare).
pub(super) fn intervening_count_token_create(triggered: &crate::ability::TriggeredAbility) -> bool {
    let Some(crate::effect::Condition::PlayerHasAtLeast { player, filter, .. }) =
        triggered.intervening_if.as_ref()
    else {
        return false;
    };
    let same_count = |counted: &ObjectFilter| {
        let mut left = counted.clone();
        left.zone = None;
        let mut right = filter.clone();
        right.zone = None;
        if right.controller.is_none() {
            right.controller = Some(player.clone());
        }
        left == right
    };
    let creates = triggered
        .effects
        .all_effects()
        .into_iter()
        .filter_map(|effect| {
            structural_unwrap_render_wrappers(effect)
                .downcast_ref::<crate::effects::CreateTokenEffect>()
        })
        .collect::<Vec<_>>();
    matches!(
        creates.as_slice(),
        [create] if matches!(create.count.unhinted(), crate::effect::Value::Count(counted) if same_count(counted))
    )
}

pub(super) fn rewrite_intervening_count_token_amount(
    triggered: &crate::ability::TriggeredAbility,
    text: String,
) -> String {
    let Some(crate::effect::Condition::PlayerHasAtLeast { player, filter, .. }) =
        triggered.intervening_if.as_ref()
    else {
        return text;
    };
    let same_count = |counted: &ObjectFilter| {
        let mut left = counted.clone();
        left.zone = None;
        let mut right = filter.clone();
        right.zone = None;
        if right.controller.is_none() {
            right.controller = Some(player.clone());
        }
        left == right
    };
    let creates = triggered
        .effects
        .all_effects()
        .into_iter()
        .filter_map(|effect| {
            structural_unwrap_render_wrappers(effect)
                .downcast_ref::<crate::effects::CreateTokenEffect>()
        })
        .collect::<Vec<_>>();
    let [create] = creates.as_slice() else {
        return text;
    };
    if !matches!(create.count.unhinted(), crate::effect::Value::Count(counted) if same_count(counted))
    {
        return text;
    }
    // The token phrase was rendered with a distributive count: "create a
    // <token> for each <counted>".
    for create_word in ["create ", "Create "] {
        let Some(start) = text.find(create_word) else {
            continue;
        };
        let after = &text[start + create_word.len()..];
        let Some(article_len) = ["a ", "an "]
            .into_iter()
            .find(|article| after.starts_with(article))
            .map(str::len)
        else {
            continue;
        };
        let Some(per) = after.find(" token for each ") else {
            continue;
        };
        let token = &after[article_len..per];
        let tail_start = per + " token for each ".len();
        let tail = &after[tail_start..];
        let tail_end = tail.find(". ").or_else(|| tail.find('.')).unwrap_or(tail.len());
        let rest = &tail[tail_end..];
        return format!(
            "{}{create_word}that many {token} tokens{rest}",
            &text[..start]
        );
    }
    text
}

pub(super) fn rewrite_died_object_return_against_other_object_condition(
    triggered: &crate::ability::TriggeredAbility,
    text: String,
) -> String {
    let Some(zone_change) = triggered
        .trigger
        .downcast_ref::<crate::triggers::zone_changes::ZoneChangeTrigger>()
    else {
        return text;
    };
    if zone_change.this_object
        || zone_change.from
            != crate::triggers::zone_changes::ZonePattern::Specific(Zone::Battlefield)
        || zone_change.to != crate::triggers::zone_changes::ZonePattern::Specific(Zone::Graveyard)
    {
        return text;
    }
    let Some(crate::effect::Condition::ValueComparison {
        left: crate::effect::Value::Count(counted),
        ..
    }) = triggered.intervening_if.as_ref()
    else {
        return text;
    };
    if !counted.other
        || counted.card_types.is_empty()
        || counted.card_types != zone_change.object_filter.card_types
    {
        return text;
    }

    fn returns_triggering_to_battlefield(effect: &Effect) -> bool {
        if effect
            .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
            .is_some_and(|move_to_zone| {
                move_to_zone.zone == Zone::Battlefield
                    && matches!(move_to_zone.target.base(), ChooseSpec::Tagged(tag) if tag.as_str() == "triggering")
            })
        {
            return true;
        }
        let mut found = false;
        effect.visit_child_effects(&mut |child| {
            if !found && returns_triggering_to_battlefield(child) {
                found = true;
            }
        });
        found
    }
    if !triggered
        .effects
        .all_effects()
        .into_iter()
        .any(returns_triggering_to_battlefield)
    {
        return text;
    }
    for (pronoun, noun) in [
        ("Return it to the battlefield", "Return the first card to the battlefield"),
        ("return it to the battlefield", "return the first card to the battlefield"),
    ] {
        if text.contains(pronoun) {
            return text.replacen(pronoun, noun, 1);
        }
    }
    text
}

/// Preserve the conjunction in a linked death cleanup: the trigger tags its
/// object, exiles that exact object, then returns the ability source. The tag
/// is runtime plumbing and should not force two independent sentences.
fn describe_exile_triggering_object_then_return_source(
    triggered: &crate::ability::TriggeredAbility,
    subject: &str,
) -> Option<String> {
    let [segment] = triggered.effects.segments.as_slice() else {
        return None;
    };
    if !segment.self_replacements.is_empty() {
        return None;
    }
    let [tag_effect, move_effect, return_effect] = segment.default_effects.as_slice() else {
        return None;
    };
    let tag = tag_effect.downcast_ref::<crate::effects::TagTriggeringObjectEffect>()?;
    let move_to_zone = move_effect.downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)?;
    let return_to_hand = return_effect.downcast_ref::<crate::effects::ReturnToHandEffect>()?;
    if move_to_zone.zone != Zone::Exile
        || !matches!(move_to_zone.target.base(), ChooseSpec::Tagged(key) if key == &tag.tag)
        || !matches!(return_to_hand.spec.base(), ChooseSpec::Source)
    {
        return None;
    }

    Some(format!("exile it and return {subject} to its owner's hand"))
}

pub(super) fn describe_this_attacks_target_creature_blocks_it(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    if !trigger_is_this_attacks(&triggered.trigger) {
        return None;
    }

    let mut triggering_tag = None;
    let mut target_tag = None;
    let mut must_block = None;
    for effect in triggered.effects.flattened_default_effects() {
        if let Some(tag_triggering) =
            effect.downcast_ref::<crate::effects::TagTriggeringObjectEffect>()
        {
            triggering_tag = Some(tag_triggering.tag.clone());
            continue;
        }
        if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>()
            && let Some(target_only) = tagged
                .effect
                .downcast_ref::<crate::effects::TargetOnlyEffect>()
            && matches!(
                &target_only.target,
                ChooseSpec::Target(inner)
                    if matches!(
                        inner.as_ref(),
                        ChooseSpec::Object(filter)
                            if filter.card_types == [CardType::Creature]
                    )
            )
        {
            target_tag = Some(tagged.tag.clone());
            continue;
        }
        if let Some(cant) = effect.downcast_ref::<crate::effects::CantEffect>()
            && cant.duration == Until::EndOfTurn
            && let crate::effect::Restriction::MustBlockSpecificAttacker { blockers, attacker } =
                &cant.restriction
        {
            must_block = Some((blockers, attacker));
        }
    }

    let triggering_tag = triggering_tag.as_ref()?;
    let target_tag = target_tag.as_ref()?;
    let (blockers, attacker) = must_block?;
    if object_filter_has_tagged_constraint(blockers, target_tag)
        && object_filter_has_tagged_constraint(attacker, triggering_tag)
    {
        return Some("target creature blocks it this turn if able".to_string());
    }
    None
}

pub(super) fn split_sacrifice_then_lose_life_resolution(text: String) -> String {
    let Some((sacrifice, life_loss)) = text.split_once(", then lose ") else {
        return text;
    };
    if !sacrifice.starts_with("Sacrifice ") || life_loss.trim().is_empty() {
        return text;
    }
    format!("{sacrifice}. You lose {}", life_loss.trim())
}

pub(super) fn rewrite_triggering_artifact_reference_for_tap_or_ability_trigger(
    triggered: &crate::ability::TriggeredAbility,
    text: String,
) -> String {
    if triggered.trigger.display()
        != "Whenever an artifact becomes tapped or a player activates an artifact's ability without {T} in its activation cost"
    {
        return text;
    }
    text.to_string()
}

pub(super) fn rewrite_source_no_counter_resolution_surface(
    mut text: String,
    subject: &str,
) -> String {
    if subject != "this creature" && subject != "this enchantment" {
        return text;
    }

    for needle in ["if there are no ", "If there are no "] {
        let mut search_from = 0;
        while let Some(relative_start) = text[search_from..].find(needle) {
            let start = search_from + relative_start;
            let counter_start = start + needle.len();
            let Some(relative_end) = text[counter_start..].find(" counters on it") else {
                break;
            };
            let counter_end = counter_start + relative_end;
            let counter_text = &text[counter_start..counter_end];
            if counter_text.starts_with("more ") {
                search_from = counter_end;
                continue;
            }
            let condition_prefix = if needle.starts_with('I') { "If" } else { "if" };
            let replacement = if subject == "this creature" {
                format!(
                    "{condition_prefix} this creature doesn't have {} on it",
                    with_indefinite_article(&format!("{counter_text} counter"))
                )
            } else {
                format!("{condition_prefix} this enchantment has no {counter_text} counters on it")
            };
            let replace_end = counter_end + " counters on it".len();
            text.replace_range(start..replace_end, &replacement);
            search_from = start + replacement.len();
        }
    }

    text
}

pub(super) fn describe_return_triggering_object_then_remove_all_abilities(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    if !triggered.choices.is_empty() || !trigger_is_this_dies(&triggered.trigger) {
        return None;
    }

    let [segment] = triggered.effects.segments.as_slice() else {
        return None;
    };
    if !segment.self_replacements.is_empty() {
        return None;
    }

    let [tag_triggering, return_effect, remove_abilities] = segment.default_effects.as_slice()
    else {
        return None;
    };
    let tag_triggering =
        tag_triggering.downcast_ref::<crate::effects::TagTriggeringObjectEffect>()?;
    if tag_triggering.tag.as_str() != "triggering" {
        return None;
    }

    let return_effect = unwrap_basic_tag_wrappers(return_effect)
        .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)?;
    if return_effect.zone != Zone::Battlefield
        || return_effect.to_top
        || return_effect.enters_tapped
        || return_effect.enters_attacking
        || return_effect.enters_face_down
        || return_effect.transfer_exiled_with_source_links
        || return_effect.battlefield_controller != ironsmith_core::BattlefieldController::Owner
        || !matches!(
            return_effect.target.base(),
            ChooseSpec::Tagged(tag) if tag.as_str() == "triggering"
        )
    {
        return None;
    }

    let remove_abilities =
        remove_abilities.downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    if remove_abilities.until != Until::Forever
        || !matches!(
            remove_abilities.target,
            crate::continuous::EffectTarget::Source
        )
        || !matches!(
            remove_abilities.target_spec.as_ref(),
            Some(ChooseSpec::Tagged(tag)) if tag.as_str() == "triggering"
        )
        || remove_abilities.modification.is_some()
        || !remove_abilities.additional_modifications.is_empty()
        || !matches!(
            remove_abilities.runtime_modifications.as_slice(),
            [crate::effects::continuous::RuntimeModification::RemoveAllAbilities]
        )
        || remove_abilities.condition.is_some()
    {
        return None;
    }

    Some(
        "return it to the battlefield under its owner's control and it loses all abilities"
            .to_string(),
    )
}

pub(super) fn triggered_deals_same_damage_to_each_other_opponent(
    triggered: &crate::ability::TriggeredAbility,
) -> bool {
    if !triggered
        .trigger
        .downcast_ref::<crate::triggers::ThisDealsCombatDamageToPlayerTrigger>()
        .is_some_and(|trigger| trigger.player == PlayerFilter::Opponent)
    {
        return false;
    }
    let [segment] = triggered.effects.segments.as_slice() else {
        return false;
    };
    if !segment.self_replacements.is_empty() {
        return false;
    }
    let [effect] = segment.default_effects.as_slice() else {
        return false;
    };
    let Some(for_players) = effect.downcast_ref::<crate::effects::ForPlayersEffect>() else {
        return false;
    };
    if !matches!(
        &for_players.filter,
        PlayerFilter::Excluding { base, excluded }
            if matches!(base.as_ref(), PlayerFilter::Opponent)
                && matches!(excluded.as_ref(), PlayerFilter::DamagedPlayer)
    ) {
        return false;
    }
    let [inner] = for_players.effects.as_slice() else {
        return false;
    };
    let Some(deal_damage) = inner.downcast_ref::<crate::effects::DealDamageEffect>() else {
        return false;
    };
    matches!(
        deal_damage.amount,
        Value::EventValue(EventValueSpec::Amount)
    ) && matches!(
        deal_damage.target,
        ChooseSpec::Player(PlayerFilter::IteratedPlayer)
    ) && !deal_damage.source_is_combat
}

/// For a self trigger ("Whenever ~ deals combat damage to a player"), the
/// tagged triggering object IS this ability's source, so oracle names the
/// follow-up damage subject "it" ("it deals X damage to any target"). The
/// generic damage renderer only sees the tagged source and defaults to the
/// demonstrative "that creature"; restore the authored pronoun here where the
/// trigger context proves they coincide.
pub(super) fn rewrite_triggering_source_damage_subject(
    triggered: &crate::ability::TriggeredAbility,
    effects: String,
) -> String {
    let combat_damage_self_trigger = triggered
        .trigger
        .downcast_ref::<crate::triggers::ThisDealsCombatDamageToPlayerTrigger>()
        .is_some();
    let triggering_source_damage_count =
        triggering_reference_damage_source_count(&triggered.effects).or_else(|| {
            triggered
                .trigger
                .downcast_ref::<crate::triggers::combat::ThisAttacksTrigger>()
                .and_then(|_| {
                    damage_source_count_for_tag(&triggered.effects, &TagKey::from("triggering"))
                })
        });
    if !combat_damage_self_trigger && triggering_source_damage_count.is_none() {
        return effects;
    }
    if let Some(source_count) = triggering_source_damage_count {
        let rendered_count = effects.matches("that creature deals ").count()
            + effects.matches("That creature deals ").count();
        if rendered_count > source_count {
            return effects;
        }
    }
    if let Some(rest) = effects.strip_prefix("that creature deals ") {
        return format!("it deals {rest}");
    }
    if let Some(rest) = effects.strip_prefix("That creature deals ") {
        return format!("It deals {rest}");
    }
    effects
}

/// A self-attack trigger already identifies the permanent that owns the
/// ability. When that permanent is also the leading damage source, Oracle uses
/// the pronoun "it" rather than repeating either its permanent type or name.
fn triggering_reference_damage_source_count(
    program: &crate::resolution::ResolutionProgram,
) -> Option<usize> {
    let triggering_tags = program
        .flattened_default_effects()
        .iter()
        .filter_map(triggering_reference_tag)
        .collect::<Vec<_>>();
    let [triggering_tag] = triggering_tags.as_slice() else {
        return None;
    };

    damage_source_count_for_tag(program, triggering_tag)
}

fn damage_source_count_for_tag(
    program: &crate::resolution::ResolutionProgram,
    triggering_tag: &TagKey,
) -> Option<usize> {
    fn inspect(
        effect: &Effect,
        triggering_tag: &TagKey,
        matching: &mut usize,
        incompatible: &mut bool,
    ) {
        if let Some(distributed) =
            effect.downcast_ref::<crate::effects::DealDistributedDamageEffect>()
        {
            if matches!(
                distributed.source.unhinted(),
                ChooseSpec::Tagged(tag) if tag == triggering_tag
            ) {
                *matching += 1;
            } else {
                *incompatible = true;
            }
            return;
        }
        if let Some(execute) = effect.downcast_ref::<crate::effects::ExecuteWithSourceEffect>()
            && damage_effect_view(&execute.effect).is_some()
        {
            if matches!(
                execute.source.unhinted(),
                ChooseSpec::Tagged(tag) if tag == triggering_tag
            ) {
                *matching += 1;
            } else {
                *incompatible = true;
            }
            return;
        }
        effect.visit_child_effects(&mut |child| {
            inspect(child, triggering_tag, matching, incompatible);
        });
    }

    let mut matching = 0usize;
    let mut incompatible = false;
    for effect in program.flattened_default_effects() {
        inspect(effect, triggering_tag, &mut matching, &mut incompatible);
    }
    (matching > 0 && !incompatible).then_some(matching)
}

#[cfg(test)]
#[test]
fn triggering_reference_damage_source_uses_pronoun_for_single_damage_clause() {
    let triggering = TagKey::from("triggering");
    let triggered = crate::ability::TriggeredAbility {
        trigger: crate::triggers::Trigger::this_attacks(),
        effects: crate::resolution::ResolutionProgram::from_effects(vec![
            Effect::tag_triggering_object(triggering.clone()),
            Effect::new(crate::effects::ExecuteWithSourceEffect::new(
                ChooseSpec::Tagged(triggering),
                Effect::deal_damage(Value::Fixed(3), ChooseSpec::AnyTarget),
            )),
        ]),
        choices: Vec::new(),
        intervening_if: None,
        presentation_label: None,
    };

    assert_eq!(
        rewrite_triggering_source_damage_subject(
            &triggered,
            "that creature deals 3 damage to any target".to_string(),
        ),
        "it deals 3 damage to any target"
    );
}

#[cfg(test)]
#[test]
fn self_attack_triggering_tag_damage_source_uses_pronoun_without_tag_scaffold() {
    let triggered = crate::ability::TriggeredAbility {
        trigger: crate::triggers::Trigger::this_attacks(),
        effects: crate::resolution::ResolutionProgram::from_effects(vec![Effect::new(
            crate::effects::ExecuteWithSourceEffect::new(
                ChooseSpec::Tagged(TagKey::from("triggering")),
                Effect::deal_damage(Value::Fixed(1), ChooseSpec::AnyTarget),
            ),
        )]),
        choices: Vec::new(),
        intervening_if: None,
        presentation_label: None,
    };

    assert_eq!(
        rewrite_triggering_source_damage_subject(
            &triggered,
            "that creature deals 1 damage to any target".to_string(),
        ),
        "it deals 1 damage to any target"
    );
}

pub(super) fn rewrite_damaged_player_reference_for_damage_trigger(
    triggered: &crate::ability::TriggeredAbility,
    effects: String,
) -> String {
    let references_damaged_player = triggered
        .trigger
        .downcast_ref::<crate::triggers::ThisDealsCombatDamageToPlayerTrigger>()
        .is_some()
        || triggered
            .trigger
            .downcast_ref::<crate::triggers::combat::DealsDamageTrigger>()
            .is_some_and(|trigger| trigger.damaged_player.is_some());

    if !references_damaged_player {
        return effects;
    }
    effects
        .to_string()
}

pub(super) fn describe_unique_creature_control_leader_upkeep_control_change(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    let upkeep = triggered
        .trigger
        .downcast_ref::<crate::triggers::BeginningOfUpkeepTrigger>()?;
    if upkeep.player != PlayerFilter::You
        || !triggered.choices.is_empty()
        || triggered.presentation_label.is_some()
    {
        return None;
    }
    let Condition::PlayerControlsMoreThanEachOtherPlayer { player, filter } =
        triggered.intervening_if.as_ref()?
    else {
        return None;
    };
    if *player != PlayerFilter::Any {
        return None;
    }
    let [effect] = triggered.effects.flattened_default_effects() else {
        return None;
    };
    let control = effect.downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    let [
        crate::effects::continuous::RuntimeModification::ChangeControllerToPlayer(
            PlayerFilter::ControlsMost {
                filter: leader_filter,
            },
        ),
    ] = control.runtime_modifications.as_slice()
    else {
        return None;
    };
    if control.target != crate::continuous::EffectTarget::Source
        || control.until != Until::Forever
        || control.modification.is_some()
        || !control.additional_modifications.is_empty()
        || control.condition.is_some()
        || leader_filter.as_ref() != filter
    {
        return None;
    }

    let leader = PlayerFilter::ControlsMost {
        filter: Box::new(filter.clone()),
    }
    .description();
    let objects = leader.strip_prefix("the player who controls the most ")?;
    Some(format!(
        "At the beginning of your upkeep, if a player controls more {objects} than each other player, {leader} gains control of this creature"
    ))
}

/// A player-or-permanent target trigger names the triggering stack object as
/// "that spell or ability" and its controller as "that player". Keep those
/// authored roles when the executable consequence is an unless-life-payment
/// wrapper around countering that exact triggering source.
pub(super) fn describe_targeted_player_or_permanent_counter_unless_life(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    if triggered.intervening_if.is_some()
        || !triggered.choices.is_empty()
        || triggered.presentation_label.is_some()
    {
        return None;
    }
    let trigger = triggered
        .trigger
        .downcast_ref::<crate::triggers::PlayerOrObjectBecomesTargetedBySourceControllerTrigger>(
    )?;
    let mut object_filter = trigger.object_filter.clone();
    let exact_scope = object_filter.zone == Some(Zone::Battlefield)
        && object_filter.controller == Some(PlayerFilter::You);
    object_filter.zone = None;
    object_filter.controller = None;
    object_filter.set_explicit_card_noun(false);
    object_filter.set_explicit_card_type_noun(None);
    if trigger.player_filter != PlayerFilter::You
        || trigger.source_controller != PlayerFilter::Opponent
        || !exact_scope
        || object_filter != ObjectFilter::default()
    {
        return None;
    }
    let [tag_effect, unless_effect] = triggered.effects.flattened_default_effects() else {
        return None;
    };
    let tag = &tag_effect
        .downcast_ref::<crate::effects::TagTriggeringSourceEffect>()?
        .tag;
    let unless = unless_effect.downcast_ref::<crate::effects::UnlessPaysEffect>()?;
    if unless.leading_surface
        || unless.before_delayed_step
        || unless.player
            != PlayerFilter::ControllerOf(crate::filter::ObjectRef::Tagged(tag.clone()))
    {
        return None;
    }
    let [counter_effect] = unless.effects.as_slice() else {
        return None;
    };
    let counter = counter_effect.downcast_ref::<crate::effects::CounterEffect>()?;
    if counter.exile_permission.is_some()
        || counter.target != ChooseSpec::Tagged(tag.clone()) {
        return None;
    }
    let [cost] = unless.cost.as_all()? else {
        return None;
    };
    let lose_life = cost
        .effect_ref()?
        .downcast_ref::<crate::effects::LoseLifeEffect>()?;
    let Value::Fixed(amount) = lose_life.amount else {
        return None;
    };
    if lose_life.player != ChooseSpec::Player(PlayerFilter::You) {
        return None;
    }

    Some(format!(
        "{}, counter that spell or ability unless that player pays {amount} life",
        crate::triggers::TriggerMatcher::display(trigger)
    ))
}

/// Preserve the target opponent as both copier and retargeting decision owner
/// for "up to one target opponent may also copy that spell". The explicit
/// target declaration is execution machinery for the embedded Oracle clause,
/// not a standalone "choose target opponent" sentence.
pub(super) fn describe_target_opponent_may_copy_triggering_spell(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    if triggered.intervening_if.is_some() || triggered.presentation_label.is_some() {
        return None;
    }
    let trigger = triggered
        .trigger
        .downcast_ref::<crate::triggers::SpellCopiedTrigger>()?;
    if trigger.copier != PlayerFilter::You || trigger.filter.is_some() {
        return None;
    }
    let [tag_effect, target_effect, may_effect] = triggered.effects.flattened_default_effects()
    else {
        return None;
    };
    let triggering_tag = &tag_effect
        .downcast_ref::<crate::effects::TagTriggeringObjectEffect>()?
        .tag;
    let target = target_effect.downcast_ref::<crate::effects::TargetOnlyEffect>()?;
    let count = target.target.count();
    if !target.explicit_declaration
        || target.chooser.is_some()
        || !target.target.is_target()
        || !matches!(
            target.target.base(),
            ChooseSpec::Player(PlayerFilter::Opponent)
        )
        || count.min != 0
        || count.max != Some(1)
    {
        return None;
    }
    let [declared_target, embedded_target] = triggered.choices.as_slice() else {
        return None;
    };
    let expected_embedded_target = ChooseSpec::target(target.target.base().clone());
    if declared_target != &target.target || embedded_target != &expected_embedded_target {
        return None;
    }
    let may = may_effect.downcast_ref::<crate::effects::MayEffect>()?;
    if may.decider.as_ref() != Some(&PlayerFilter::target_opponent()) {
        return None;
    }
    let [copy_effect, retarget_effect] = may.effects.as_slice() else {
        return None;
    };
    let tagged = copy_effect.downcast_ref::<crate::effects::TaggedEffect>()?;
    if tagged.tag.as_str() != COPIED_STACK_OBJECT_TAG {
        return None;
    }
    let with_id = tagged
        .effect
        .downcast_ref::<crate::effects::WithIdEffect>()?;
    let copy = with_id
        .effect
        .downcast_ref::<crate::effects::CopySpellEffect>()?;
    if copy.target != ChooseSpec::Tagged(triggering_tag.clone())
        || copy.target_reference_kind != Some(crate::filter::StackObjectKind::Spell)
        || copy.count.unhinted() != &Value::Fixed(1)
        || copy.count_surface.is_some()
        || copy.copier != PlayerFilter::target_opponent()
        || !copy.removed_supertypes.is_empty()
        || copy.has_characteristic_modifiers()
    {
        return None;
    }
    let retarget = retarget_effect.downcast_ref::<crate::effects::ChooseNewTargetsEffect>()?;
    if retarget.from_effect != with_id.id
        || !retarget.may
        || retarget.chooser.as_ref() != Some(&PlayerFilter::target_opponent())
        || retarget.single_target_surface
    {
        return None;
    }

    Some(
        "Whenever you copy a spell, up to one target opponent may also copy that spell. They may choose new targets for that copy"
            .to_string(),
    )
}

#[cfg(all(test, ironsmith_runtime_parser_tests))]
mod target_opponent_may_copy_triggering_spell_tests {
    use super::*;

    fn parsed() -> crate::ability::TriggeredAbility {
        let oracle = "Whenever you copy a spell, up to one target opponent may also copy that spell. They may choose new targets for that copy.";
        let definition = crate::cards::builders::CardDefinitionBuilder::new(
            crate::ids::CardId::new(),
            "Target Opponent Copy Probe",
        )
        .parse_text(oracle)
        .expect("typed target-opponent copy offer");
        let [ability] = definition.abilities.as_slice() else {
            panic!("expected one ability: {definition:#?}");
        };
        let crate::ability::AbilityKind::Triggered(triggered) = &ability.kind else {
            panic!("expected triggered ability: {ability:#?}");
        };
        triggered.clone()
    }

    #[test]
    fn folds_the_embedded_target_choice_but_rejects_a_nontarget_actor() {
        let triggered = parsed();
        assert_eq!(
            describe_target_opponent_may_copy_triggering_spell(&triggered).as_deref(),
            Some(
                "Whenever you copy a spell, up to one target opponent may also copy that spell. They may choose new targets for that copy"
            )
        );

        let mut nontarget_actor = triggered;
        nontarget_actor.choices[1] = ChooseSpec::Player(PlayerFilter::Opponent);
        assert!(
            describe_target_opponent_may_copy_triggering_spell(&nontarget_actor).is_none(),
            "a nontarget opponent choice must not inherit the target-opponent compaction"
        );
    }
}

pub(super) fn is_oath_of_ghouls_player(player: &PlayerFilter) -> bool {
    matches!(player, PlayerFilter::Active | PlayerFilter::IteratedPlayer)
}

/// "When a player other than this creature's owner controls it, that player
/// sacrifices it. If the player does, this creature deals 7 damage to the
/// player." (Bronze Bombshell): a state trigger gated on a non-owner
/// controlling the source is controlled by that player (CR 603.3a), so the
/// ability's own "you" is the player its condition names.
pub(super) fn describe_non_owner_controller_state_trigger_sacrifice(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    triggered
        .trigger
        .downcast_ref::<crate::triggers::StateTrigger>()?;
    if !triggered.choices.is_empty() || triggered.presentation_label.is_some() {
        return None;
    }
    let Condition::SourceMatches(filter) = triggered.intervening_if.as_ref()? else {
        return None;
    };
    let mut residual = filter.clone();
    residual.source = false;
    if residual.owner.take() != Some(PlayerFilter::NotYou) || residual != ObjectFilter::default() {
        return None;
    }
    let trigger_text = triggered.trigger.display();
    let trigger_text = trigger_text.trim().trim_end_matches(',');
    let lower = trigger_text.to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("when a player other than ") else {
        return None;
    };
    let Some(noun) = rest
        .strip_prefix("this ")
        .and_then(|rest| rest.strip_suffix("'s owner controls it"))
    else {
        return None;
    };
    if noun.is_empty() || noun.contains(' ') {
        return None;
    }
    let [segment] = triggered.effects.segments.as_slice() else {
        return None;
    };
    if !segment.self_replacements.is_empty() {
        return None;
    }
    let effects = segment
        .default_effects
        .iter()
        .filter(|effect| {
            effect
                .downcast_ref::<crate::effects::TagTriggeringObjectEffect>()
                .is_none()
        })
        .collect::<Vec<_>>();
    let [sacrifice_effect, if_effect] = effects.as_slice() else {
        return None;
    };
    let with_id = sacrifice_effect.downcast_ref::<crate::effects::WithIdEffect>()?;
    let sacrifice = with_id
        .effect
        .downcast_ref::<crate::effects::SacrificeTargetEffect>()?;
    if !matches!(sacrifice.target.unhinted(), ChooseSpec::Source)
        || !matches!(sacrifice.player, None | Some(PlayerFilter::You))
    {
        return None;
    }
    let if_effect = if_effect.downcast_ref::<crate::effects::IfEffect>()?;
    if if_effect.condition != with_id.id
        || if_effect.predicate != EffectPredicate::Happened
        || !if_effect.else_.is_empty()
        || if_effect.per_player_result
    {
        return None;
    }
    let [damage_effect] = if_effect.then.as_slice() else {
        return None;
    };
    let damage = damage_effect.downcast_ref::<crate::effects::DealDamageEffect>()?;
    let Value::Fixed(amount) = damage.amount.unhinted() else {
        return None;
    };
    if !matches!(damage.target, ChooseSpec::SourceController)
        || damage.source_is_combat
        || damage.unpreventable
        || damage.excess_to_controller.is_some()
    {
        return None;
    }
    Some(format!(
        "{}, that player sacrifices it. If the player does, this {noun} deals {amount} damage to the player",
        capitalize_first(trigger_text)
    ))
}

pub(super) fn describe_oath_of_ghouls_triggered_ability(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    let upkeep = triggered
        .trigger
        .downcast_ref::<crate::triggers::BeginningOfUpkeepTrigger>()?;
    if upkeep.player != PlayerFilter::Any
        || !triggered.choices.is_empty()
        || triggered.presentation_label.is_some()
    {
        return None;
    }
    let Condition::AnOpponentHasFewerThanPlayer { player, filter } =
        triggered.intervening_if.as_ref()?
    else {
        return None;
    };
    if !is_oath_of_ghouls_player(player) || !oath_of_ghouls_creature_graveyard_filter(filter, None)
    {
        return None;
    }
    let [segment] = triggered.effects.segments.as_slice() else {
        return None;
    };
    if !segment.self_replacements.is_empty() {
        return None;
    }
    let [may_effect] = segment.default_effects.as_slice() else {
        return None;
    };
    let may = may_effect.downcast_ref::<crate::effects::MayEffect>()?;
    let decider = may.decider.as_ref()?;
    if !is_oath_of_ghouls_player(decider) {
        return None;
    }
    let [return_effect] = may.effects.as_slice() else {
        return None;
    };
    let return_from_gy =
        return_effect.downcast_ref::<crate::effects::ReturnFromGraveyardToHandEffect>()?;
    if return_from_gy.random || !exact_count(&return_from_gy.target.count(), 1) {
        return None;
    }
    let ChooseSpec::Object(return_filter) = return_from_gy.target.base() else {
        return None;
    };
    if !oath_of_ghouls_creature_graveyard_filter(return_filter, Some(decider)) {
        return None;
    }

    Some(
        "At the beginning of each player's upkeep, that player chooses target player whose graveyard has fewer creature cards in it than their graveyard does and is their opponent. The first player may return a creature card from their graveyard to their hand"
            .to_string(),
    )
}

pub(super) fn describe_copy_exile_with_counters_suspend_triggered_ability(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    if triggered.intervening_if.is_some() || !triggered.choices.is_empty() {
        return None;
    }
    let spell_cast = triggered
        .trigger
        .downcast_ref::<crate::triggers::SpellCastTrigger>()?;
    if spell_cast.caster != PlayerFilter::You {
        return None;
    }
    let (tag_effect, copy_effect, move_effect, put_effect, conditional_effect) = match triggered
        .effects
        .segments
        .as_slice()
    {
        [segment] if segment.self_replacements.is_empty() && !segment.starts_new_source_line => {
            let [tag, copy, move_to_exile, put, conditional] = segment.default_effects.as_slice()
            else {
                return None;
            };
            (tag, copy, move_to_exile, put, conditional)
        }
        [action_segment, condition_segment]
            if action_segment.self_replacements.is_empty()
                && condition_segment.self_replacements.is_empty()
                && !action_segment.starts_new_source_line =>
        {
            let [tag, sequence_effect] = action_segment.default_effects.as_slice() else {
                return None;
            };
            let sequence = sequence_effect.downcast_ref::<crate::effects::SequenceEffect>()?;
            if sequence.surface != ironsmith_core::SequenceSurface::RepeatedCommaThen
                || sequence.result_label.is_some()
            {
                return None;
            }
            let [copy, move_to_exile, put] = sequence.effects.as_slice() else {
                return None;
            };
            let [conditional] = condition_segment.default_effects.as_slice() else {
                return None;
            };
            (tag, copy, move_to_exile, put, conditional)
        }
        _ => return None,
    };
    let tag_triggering = tag_effect.downcast_ref::<crate::effects::TagTriggeringObjectEffect>()?;
    let tag = &tag_triggering.tag;

    let tagged_copy = copy_effect.downcast_ref::<crate::effects::TaggedEffect>()?;
    if tagged_copy.tag.as_str() != "__copied_stack_object__" {
        return None;
    }
    let with_id = tagged_copy
        .effect
        .downcast_ref::<crate::effects::WithIdEffect>()?;
    let copy = with_id
        .effect
        .downcast_ref::<crate::effects::CopySpellEffect>()?;
    if copy.copier != PlayerFilter::You
        || copy.count != Value::Fixed(1)
        || !copy.removed_supertypes.is_empty()
        || copy.has_characteristic_modifiers()
        || !matches!(&copy.target, ChooseSpec::Tagged(found) if found == tag)
    {
        return None;
    }

    let move_to_zone = move_to_zone_surface_view(move_effect)?;
    if move_to_zone.zone != Zone::Exile
        || move_to_zone.enters_tapped
        || move_to_zone.enters_attacking
        || move_to_zone.enters_face_down
        || !matches!(&move_to_zone.target, ChooseSpec::Tagged(found) if found == tag)
    {
        return None;
    }

    let put = unwrap_basic_tag_wrappers(put_effect)
        .downcast_ref::<crate::effects::PutCountersEffect>()?;
    let ChooseSpec::Tagged(counter_target_tag) = &put.target else {
        return None;
    };
    if put.counter_type != CounterType::Time
        || !matches!(put.amount.unhinted(), Value::Fixed(count) if *count > 0)
        || put.target_count.is_some()
        || put.distributed
        || !(counter_target_tag == tag || counter_target_tag.as_str() == "__source_exiled__")
    {
        return None;
    }

    let conditional = conditional_effect.downcast_ref::<crate::effects::ConditionalEffect>()?;
    if !conditional.if_false.is_empty()
        || conditional.if_true.len() != 1
        || !condition_is_tagged_object_without_suspend(&conditional.condition, counter_target_tag)
    {
        return None;
    }
    let apply = unwrap_basic_tag_wrappers(&conditional.if_true[0])
        .downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    if !apply_grants_suspend_to_tag(apply, counter_target_tag) {
        return None;
    }

    let trigger = describe_trigger_surface_with_frequency(triggered, None, "this creature");
    let counters = describe_put_counter_phrase(&put.amount, put.counter_type);
    Some(apply_triggered_presentation_label(
        triggered,
        format!(
            "{trigger}, copy it, then exile the spell you cast with {counters} on it. If it doesn't have suspend, it gains suspend"
        ),
    ))
}

#[cfg(test)]
mod flurry_copy_exile_suspend_tests {
    use super::*;

    const LINE: &str = "Flurry — Whenever you cast your second spell each turn, copy it, then exile the spell you cast with four time counters on it. If it doesn't have suspend, it gains suspend.";

    #[test]
    fn copy_exile_renderer_uses_the_actual_trigger_and_counter_amount() {
        let text = LINE
            .replace("second", "third")
            .replace("four", "six")
            .replace("Flurry — ", "");
        let definition =
            crate::CardDefinitionBuilder::new(crate::ids::CardId::new(), "Copy Exile Probe")
                .card_types(vec![CardType::Creature])
                .parse_text(&text)
                .unwrap();
        assert_eq!(
            crate::compiled_text::compiled_text_lines(&definition),
            [text],
            "{:#?}",
            definition.abilities
        );
    }

    #[test]
    fn migrated_two_segment_route_rejoins_only_with_the_ordered_surface() {
        let definition = crate::CardDefinitionBuilder::new(
            crate::ids::CardId::new(),
            "Taigam, Master Opportunist",
        )
        .card_types(vec![CardType::Creature])
        .parse_text(LINE)
        .expect("flurry copy-exile-suspend line should parse");
        assert_eq!(
            crate::compiled_text::compiled_text_lines(&definition),
            [LINE]
        );

        let AbilityKind::Triggered(triggered) = &definition.abilities[0].kind else {
            panic!("expected spell-cast trigger");
        };
        assert_eq!(
            describe_copy_exile_with_counters_suspend_triggered_ability(triggered).as_deref(),
            Some(LINE.trim_end_matches('.'))
        );

        let mut changed = triggered.clone();
        let sequence = changed.effects.segments[0].default_effects[1]
            .downcast_ref::<crate::effects::SequenceEffect>()
            .expect("ordered action sequence");
        let mut sequence = sequence.clone();
        sequence.surface = ironsmith_core::SequenceSurface::Coordinated;
        changed.effects.segments[0].default_effects[1] = Effect::new(sequence);
        assert!(describe_copy_exile_with_counters_suspend_triggered_ability(&changed).is_none());
    }

    #[test]
    fn migrated_condition_source_boundary_keeps_the_correlated_spell_reference() {
        let definition = crate::CardDefinitionBuilder::new(
            crate::ids::CardId::new(),
            "Taigam, Master Opportunist",
        )
        .card_types(vec![CardType::Creature])
        .parse_text(
            "Flurry — Whenever you cast your second spell each turn, copy it, then exile the spell you cast with four time counters on it. If it doesn't have suspend, it gains suspend. (At the beginning of its owner's upkeep, they remove a time counter. When the last is removed, they may play it without paying its mana cost. If it's a creature, it has haste.)",
        )
        .expect("reminder-expanded flurry line should compile");

        assert_eq!(
            crate::compiled_text::compiled_text_lines(&definition),
            [LINE]
        );
    }
}

#[cfg(test)]
mod target_opponent_villainous_choice_tests {
    use super::*;

    const LINE: &str = "Draw three cards. Then target opponent faces a villainous choice — They discard three cards, or you may cast a spell from your hand without paying its mana cost.";

    #[test]
    fn public_route_preserves_the_targeted_chooser_and_leading_then() {
        let definition = crate::CardDefinitionBuilder::new(
            crate::ids::CardId::new(),
            "Great Intelligence's Plan",
        )
        .card_types(vec![CardType::Sorcery])
        .parse_text(LINE)
        .expect("target-opponent villainous choice should parse");
        assert_eq!(
            crate::compiled_text::compiled_text_lines(&definition),
            [LINE]
        );

        let program = definition.spell_effect.as_ref().expect("sorcery effects");
        assert_eq!(program.segments.len(), 2, "{program:#?}");
        let [ordered_choice] = program.segments[1].default_effects.as_slice() else {
            panic!("expected one sentence-leading choice sequence: {program:#?}");
        };
        let sequence = ordered_choice
            .downcast_ref::<crate::effects::SequenceEffect>()
            .expect("second sentence should retain its leading then");
        assert_eq!(
            sequence.surface,
            ironsmith_core::SequenceSurface::SentenceLeadingThen
        );
        assert!(
            sequence.effects[0]
                .downcast_ref::<crate::effects::TargetOnlyEffect>()
                .is_some()
        );
        let choice = sequence.effects[1]
            .downcast_ref::<crate::effects::VillainousChoiceEffect>()
            .expect("targeted chooser should retain villainous-choice semantics");
        assert_eq!(choice.player, PlayerFilter::target_opponent());
    }
}

#[cfg(test)]
mod sacrifice_then_destroy_no_regeneration_tests {
    use super::*;

    const LINE: &str = "At the beginning of your upkeep, if there are four or more creatures on the battlefield, sacrifice this enchantment and destroy all creatures. They can't be regenerated.";

    #[test]
    fn coordinated_destroy_keeps_its_regeneration_followup_sentence() {
        let mut definition =
            crate::CardDefinitionBuilder::new(crate::ids::CardId::new(), "Planar Collapse")
                .card_types(vec![CardType::Enchantment])
                .parse_text(LINE)
                .expect("coordinated sacrifice and destroy should parse");
        assert_eq!(
            crate::compiled_text::compiled_text_lines(&definition),
            [LINE]
        );

        let AbilityKind::Triggered(triggered) = &mut definition.abilities[0].kind else {
            panic!("expected upkeep trigger");
        };
        let sequence = triggered.effects.segments[0].default_effects[0]
            .downcast_ref::<crate::effects::SequenceEffect>()
            .expect("coordinated resolution")
            .clone();
        let mut changed = sequence;
        changed.surface = ironsmith_core::SequenceSurface::Sequential;
        triggered.effects.segments[0].default_effects[0] = Effect::new(changed);
        assert_ne!(
            crate::compiled_text::compiled_text_lines(&definition),
            [LINE]
        );
    }
}

pub(super) fn describe_convoke_cast_damage_opponents_and_protected_battles(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    if triggered.intervening_if.is_some()
        || triggered.presentation_label.is_some()
        || !triggered.choices.is_empty()
    {
        return None;
    }
    let cast = triggered
        .trigger
        .downcast_ref::<crate::triggers::SpellCastTrigger>()?;
    if cast.caster != PlayerFilter::You
        || cast.mana_source_filter.is_some()
        || cast.timing.is_some()
        || cast.during_turn.is_some()
        || cast.min_spells_this_turn.is_some()
        || cast.exact_spells_this_turn.is_some()
        || cast.count_all_spells_this_turn
        || cast.from_not_hand
        || cast.first_spell_of_game
    {
        return None;
    }
    let mut spell_filter = cast.filter.clone()?;
    if spell_filter.static_abilities != [crate::static_abilities::StaticAbilityId::Convoke]
        || !spell_filter.ability_markers.is_empty()
    {
        return None;
    }
    spell_filter.static_abilities.clear();
    // The object-filter grammar records that an authored spell "has convoke"
    // as both the exact static-ability predicate and the implied presence of a
    // mana cost.  The latter is redundant for this already-proved Convoke
    // shape, but ObjectFilter::spell() intentionally leaves it unset.
    spell_filter.has_mana_cost = false;
    if spell_filter != ObjectFilter::spell() {
        return None;
    }

    let [segment] = triggered.effects.segments.as_slice() else {
        return None;
    };
    if !segment.self_replacements.is_empty() {
        return None;
    }
    let [root] = segment.default_effects.as_slice() else {
        return None;
    };
    let sequence = root.downcast_ref::<crate::effects::SequenceEffect>()?;
    if sequence.surface != ironsmith_core::SequenceSurface::Coordinated
        || sequence.result_label.is_some()
    {
        return None;
    }
    let [players_effect] = sequence.effects.as_slice() else {
        return None;
    };
    let players = players_effect.downcast_ref::<crate::effects::ForPlayersEffect>()?;
    if players.filter != PlayerFilter::Opponent
        || players.starting_with_controller
        || players.stop_after_first_happened
    {
        return None;
    }
    let [player_damage, battle_loop] = players.effects.as_slice() else {
        return None;
    };
    let player_damage = unwrap_basic_tag_wrappers(player_damage)
        .downcast_ref::<crate::effects::DealDamageEffect>()?;
    if player_damage.amount != Value::Fixed(1)
        || player_damage.target != ChooseSpec::Player(PlayerFilter::IteratedPlayer)
        || player_damage.source_is_combat
        || player_damage.unpreventable
    {
        return None;
    }
    let battles =
        unwrap_basic_tag_wrappers(battle_loop).downcast_ref::<crate::effects::ForEachObject>()?;
    let mut battle_filter = battles.filter.clone();
    if battle_filter.protected_by != Some(PlayerFilter::IteratedPlayer) {
        return None;
    }
    battle_filter.protected_by = None;
    let mut expected_battle = ObjectFilter::default()
        .with_type(CardType::Battle)
        .in_zone(Zone::Battlefield);
    expected_battle.set_explicit_card_type_noun(Some(CardType::Battle));
    if battle_filter != expected_battle {
        return None;
    }
    let [battle_damage] = battles.effects.as_slice() else {
        return None;
    };
    let battle_damage = unwrap_basic_tag_wrappers(battle_damage)
        .downcast_ref::<crate::effects::DealDamageEffect>()?;
    if battle_damage.amount != Value::Fixed(1)
        || battle_damage.target != ChooseSpec::Iterated
        || battle_damage.source_is_combat
        || battle_damage.unpreventable
    {
        return None;
    }

    Some(
        "Whenever you cast a spell that has convoke, this creature deals 1 damage to each opponent and each battle they protect"
            .to_string(),
    )
}

/// Render an optional spell copy followed by a successful-result keyword
/// grant to the exact original-and-copy pair. Two equal typed grants prove
/// the plural subject; the shared result id proves neither grant can happen
/// when the copy is declined.
pub(super) fn describe_optional_copy_plural_keyword_grant(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    if triggered.intervening_if.is_some()
        || triggered.presentation_label.is_some()
        || !triggered.choices.is_empty()
    {
        return None;
    }
    let cast = triggered
        .trigger
        .downcast_ref::<crate::triggers::SpellCastTrigger>()?;
    if cast.caster != PlayerFilter::You
        || cast.timing.is_some()
        || cast.during_turn.is_some()
        || cast.min_spells_this_turn.is_some()
        || cast.exact_spells_this_turn.is_some()
        || cast.count_all_spells_this_turn
        || cast.from_not_hand
        || cast.first_spell_of_game
        || cast.mana_source_filter.is_some()
    {
        return None;
    }
    let mut spell_filter = cast.filter.clone()?;
    if spell_filter.card_types.as_slice() != [CardType::Instant, CardType::Sorcery]
        || spell_filter.target_count != Some(ironsmith_core::ChoiceCount::exactly(1))
    {
        return None;
    }
    spell_filter.card_types.clear();
    spell_filter.target_count = None;
    spell_filter.set_explicit_card_type_noun(None);
    let mut expected_spell_filter = ObjectFilter::spell();
    // The public filter parser retains this executable discriminator for an
    // explicitly authored spell noun. It is redundant with the Stack/Spell
    // domain for this renderer, but must not make the otherwise exact
    // original-and-copy program miss its plural surface.
    expected_spell_filter.has_mana_cost = true;
    if spell_filter != expected_spell_filter {
        return None;
    }

    let [copy_segment, grant_segment, retarget_segment] = triggered.effects.segments.as_slice()
    else {
        return None;
    };
    if [copy_segment, grant_segment, retarget_segment]
        .iter()
        .any(|segment| !segment.self_replacements.is_empty())
    {
        return None;
    }
    let [tag_triggering, copy_root] = copy_segment.default_effects.as_slice() else {
        return None;
    };
    let tag_triggering =
        tag_triggering.downcast_ref::<crate::effects::TagTriggeringObjectEffect>()?;
    let copy_result = copy_root.downcast_ref::<crate::effects::WithIdEffect>()?;
    let may_copy = copy_result
        .effect
        .downcast_ref::<crate::effects::MayEffect>()?;
    let [tagged_copy] = may_copy.effects.as_slice() else {
        return None;
    };
    let tagged_copy = tagged_copy.downcast_ref::<crate::effects::TaggedEffect>()?;
    let copy_with_id = tagged_copy
        .effect
        .downcast_ref::<crate::effects::WithIdEffect>()?;
    let copy = copy_with_id
        .effect
        .downcast_ref::<crate::effects::CopySpellEffect>()?;
    if may_copy.decider != Some(PlayerFilter::You)
        || tagged_copy.tag.as_str() != COPIED_STACK_OBJECT_TAG
        || copy_with_id.id != copy_result.id
        || copy.copier != PlayerFilter::You
        || copy.target_reference_kind != Some(crate::filter::StackObjectKind::Spell)
        || copy.count != Value::Fixed(1)
        || copy.count_surface.is_some()
        || !copy.removed_supertypes.is_empty()
        || copy.has_characteristic_modifiers()
        || !matches!(copy.target.base(), ChooseSpec::Tagged(tag) if tag == &tag_triggering.tag)
    {
        return None;
    }

    let [result_root] = grant_segment.default_effects.as_slice() else {
        return None;
    };
    let result = result_root.downcast_ref::<crate::effects::IfEffect>()?;
    let [original_grant, copied_grant] = result.then.as_slice() else {
        return None;
    };
    let original_grant = original_grant.downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    let copied_grant = copied_grant.downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    let Some(crate::continuous::Modification::AddAbility(ability)) = &original_grant.modification
    else {
        return None;
    };
    if result.condition != copy_result.id
        || result.predicate != crate::effect::EffectPredicate::Happened
        || !result.else_.is_empty()
        || original_grant.until != crate::effect::Until::Forever
        || original_grant.set_quantifier_surface
            != Some(ironsmith_core::SetQuantifierSurface::Those)
        || !matches!(
            original_grant.target_spec.as_ref().map(ChooseSpec::base),
            Some(ChooseSpec::Tagged(tag)) if tag == &tag_triggering.tag
        )
        || !matches!(
            copied_grant.target_spec.as_ref().map(ChooseSpec::base),
            Some(ChooseSpec::Tagged(tag)) if tag == &tagged_copy.tag
        )
    {
        return None;
    }
    let mut original_base = original_grant.clone();
    original_base.target_spec = None;
    let mut copied_base = copied_grant.clone();
    copied_base.target_spec = None;
    if original_base != copied_base || !ability.id().is_keyword() {
        return None;
    }

    let [retarget_root] = retarget_segment.default_effects.as_slice() else {
        return None;
    };
    let may_retarget = retarget_root.downcast_ref::<crate::effects::MayEffect>()?;
    let [retarget] = may_retarget.effects.as_slice() else {
        return None;
    };
    let retarget = retarget.downcast_ref::<crate::effects::RetargetStackObjectEffect>()?;
    if may_retarget.decider != Some(PlayerFilter::You)
        || retarget.chooser != PlayerFilter::You
        || retarget.require_change
        || retarget.copy_reference_plural
        || retarget.new_target_restriction.is_some()
        || retarget.mode != crate::effects::RetargetMode::All
        || !matches!(retarget.target.base(), ChooseSpec::Tagged(tag) if tag == &tagged_copy.tag)
    {
        return None;
    }

    let keyword = describe_static_ability_with_subject(ability, "this spell")
        .trim_end_matches('.')
        .to_ascii_lowercase();
    (!keyword.is_empty()).then(|| {
        format!(
            "Whenever you cast an instant or sorcery spell with a single target, you may copy it. If you do, those spells gain {keyword}. You may choose new targets for the copy"
        )
    })
}

pub(super) fn describe_tap_lands_sharing_mana_types_with_triggering_land(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    let trigger = triggered
        .trigger
        .downcast_ref::<crate::triggers::TapForManaTrigger>()?;
    if trigger.player != PlayerFilter::Any
        || trigger.filter.zone != Some(Zone::Battlefield)
        || trigger.filter.controller != Some(PlayerFilter::Opponent)
        || trigger.filter.card_types.as_slice() != [CardType::Land]
    {
        return None;
    }

    // The triggering land may be tagged first so the tapped set can relate
    // to it ("that land could produce").
    let effect = match triggered.effects.flattened_default_effects() {
        [effect] => effect,
        [tag, effect]
            if tag
                .downcast_ref::<crate::effects::TagTriggeringObjectEffect>()
                .is_some() =>
        {
            effect
        }
        _ => return None,
    };
    let tap = effect.downcast_ref::<crate::effects::TapEffect>()?;
    let ChooseSpec::All(filter) = tap.target.base() else {
        return None;
    };
    if filter.zone != Some(Zone::Battlefield)
        || filter.controller != Some(PlayerFilter::IteratedPlayer)
        || filter.card_types.as_slice() != [CardType::Land]
    {
        return None;
    }

    Some(
        "Whenever a land an opponent controls is tapped for mana, tap all lands that player controls that could produce any type of mana that land could produce"
            .to_string(),
    )
}

pub(super) fn describe_tap_for_mana_actual_produced_type_bonus(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    if triggered.intervening_if.is_some()
        || !triggered.choices.is_empty()
        || triggered.presentation_label.is_some()
    {
        return None;
    }
    let trigger = triggered
        .trigger
        .downcast_ref::<crate::triggers::TapForManaTrigger>()?;
    let [segment] = triggered.effects.segments.as_slice() else {
        return None;
    };
    if !segment.self_replacements.is_empty() {
        return None;
    }
    let add = segment
        .default_effects
        .first()?
        .downcast_ref::<crate::effects::AddManaOfLandProducedTypesEffect>()?;
    if add.amount != Value::Fixed(1)
        || add.player != PlayerFilter::IteratedPlayer
        || add.land_filter.card_types.as_slice() != [CardType::Land]
        || !add.allow_colorless
        || add.same_type
        || add.mana_type_source != crate::effects::ManaTypeSource::TriggeringEventProduced
    {
        return None;
    }

    let resolution = lowercase_first(&super::ast_render::describe_resolution_program(
        &triggered.effects,
    ));
    if !resolution.starts_with("that player adds one mana of any type that land produced") {
        return None;
    }
    Some(format!(
        "{}, {resolution}",
        crate::triggers::TriggerMatcher::display(trigger)
    ))
}

fn additional_mana_effect_player(effect: &Effect) -> Option<&PlayerFilter> {
    if let Some(add) = effect.downcast_ref::<crate::effects::AddManaEffect>() {
        return Some(&add.player);
    }
    if let Some(add) = effect.downcast_ref::<crate::effects::AddScaledManaEffect>() {
        return Some(&add.player);
    }
    if let Some(add) = effect.downcast_ref::<crate::effects::AddManaOfAnyColorEffect>() {
        return Some(&add.player);
    }
    if let Some(add) = effect.downcast_ref::<crate::effects::AddManaOfAnyOneColorEffect>() {
        return Some(&add.player);
    }
    effect
        .downcast_ref::<crate::effects::mana::AddManaOfChosenColorEffect>()
        .map(|add| &add.player)
}

fn describe_additional_mana_amount(effect: &Effect, player: &PlayerFilter) -> Option<String> {
    let rendered = describe_effect(effect);
    let destination = describe_add_mana_destination_suffix(player);
    if let Some(amount) = rendered
        .strip_prefix("Add ")
        .and_then(|body| body.strip_suffix(&destination))
    {
        return Some(amount.to_string());
    }

    if *player == PlayerFilter::You
        && let Some(amount) = rendered.strip_prefix("You add ")
    {
        return Some(amount.to_string());
    }
    let subject_prefix = format!("{} adds ", describe_player_filter(player));
    // A sentence-initial subject is capitalized ("Its controller adds ...").
    rendered
        .strip_prefix(&subject_prefix)
        .or_else(|| rendered.strip_prefix(&capitalize_first(&subject_prefix)))
        .map(ToString::to_string)
}

/// "Whenever you tap a land for {C}, add an additional {C}" (Ultima, Origin
/// of Oblivion): mana a tap-for-mana trigger adds for the tapping player is
/// in addition to the tapped source's mana, so Oracle says "additional".
/// The event may carry a produced-mana qualification ("for {C}").
fn describe_you_tap_for_mana_additional_mana_trigger(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    let tap = triggered
        .trigger
        .downcast_ref::<crate::triggers::TapForManaTrigger>()
        .or_else(|| {
            triggered
                .trigger
                .downcast_ref::<crate::triggers::ConditionQualifiedTrigger>()
                .and_then(|qualified| {
                    qualified
                        .trigger
                        .downcast_ref::<crate::triggers::TapForManaTrigger>()
                })
        })?;
    if tap.player != PlayerFilter::You {
        return None;
    }
    let [segment] = triggered.effects.segments.as_slice() else {
        return None;
    };
    if !segment.self_replacements.is_empty() {
        return None;
    }
    let [add_effect] = segment.default_effects.as_slice() else {
        return None;
    };
    let add = add_effect.downcast_ref::<crate::effects::AddManaEffect>()?;
    if add.player != PlayerFilter::You {
        return None;
    }
    let amount = describe_additional_mana_amount(add_effect, &add.player)?;
    let head = triggered.trigger.display();
    if !head.starts_with("Whenever you tap ") {
        return None;
    }
    Some(format!("{head}, add an additional {amount}"))
}

pub(super) fn describe_tap_for_mana_additional_mana_trigger(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    if triggered.intervening_if.is_some()
        || !triggered.choices.is_empty()
        || triggered.presentation_label.is_some()
    {
        return None;
    }

    if let Some(rendered) = describe_you_tap_for_mana_additional_mana_trigger(triggered) {
        return Some(rendered);
    }
    let trigger = triggered
        .trigger
        .downcast_ref::<crate::triggers::TapForManaTrigger>()?;
    if trigger.player != PlayerFilter::Any {
        return None;
    }

    let [segment] = triggered.effects.segments.as_slice() else {
        return None;
    };
    if !segment.self_replacements.is_empty() {
        return None;
    }
    let [tag_effect, add_effect] = segment.default_effects.as_slice() else {
        return None;
    };
    let tag = tag_effect.downcast_ref::<crate::effects::TagTriggeringObjectEffect>()?;
    // "Whenever a land you control is tapped for mana, add an additional
    // ..." (Sasaya's Essence): the tapped land's controller is you, so the
    // mana goes to you without naming its controller.
    let you_control_tapped = trigger.filter.controller == Some(PlayerFilter::You);
    let player = additional_mana_effect_player(add_effect).or_else(|| {
        add_effect
            .downcast_ref::<crate::effects::AddManaOfLandProducedTypesEffect>()
            .map(|add| &add.player)
    })?;
    if you_control_tapped && player == &PlayerFilter::You {
        let amount = describe_additional_mana_amount(add_effect, player)?;
        let active_surface = crate::triggers::TriggerMatcher::display(trigger);
        let object = active_surface
            .strip_prefix("Whenever a player taps ")?
            .strip_suffix(" for mana")?;
        return Some(format!(
            "Whenever {object} is tapped for mana, add an additional {amount}"
        ));
    }
    if player != &PlayerFilter::ControllerOf(crate::filter::ObjectRef::Tagged(tag.tag.clone())) {
        return None;
    }
    let amount = describe_additional_mana_amount(add_effect, player)?;

    let active_surface = crate::triggers::TriggerMatcher::display(trigger);
    let object = active_surface
        .strip_prefix("Whenever a player taps ")?
        .strip_suffix(" for mana")?;
    let object = object
        .strip_prefix("a enchanted ")
        .or_else(|| object.strip_prefix("an enchanted "))
        .map(|rest| format!("enchanted {rest}"))
        .unwrap_or_else(|| object.to_string());

    Some(format!(
        "Whenever {object} is tapped for mana, its controller adds an additional {amount}"
    ))
}

/// Preserve the authored relative-power surface after the executable program
/// binds the later choice to the first tagged attacker. The generic filter
/// renderer necessarily spells out that comparison source; this exact four-
/// segment shape originated from the shorter Oracle phrase "with lesser
/// power".
pub(super) fn describe_kamiz_relational_attacker_sequence(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    if triggered.intervening_if.is_some() || triggered.presentation_label.is_some() {
        return None;
    }
    let attacks = triggered
        .trigger
        .downcast_ref::<crate::triggers::AttacksTrigger>()?;
    if attacks.filter.card_types.as_slice() != [CardType::Creature]
        || attacks.filter.controller != Some(PlayerFilter::You)
        || !attacks.one_or_more
        || attacks.min_total_attackers != 1
        || attacks.max_total_attackers.is_some()
    {
        return None;
    }
    let [
        target_segment,
        connive_segment,
        choice_segment,
        grant_segment,
    ] = triggered.effects.segments.as_slice()
    else {
        return None;
    };
    if triggered
        .effects
        .segments
        .iter()
        .any(|segment| !segment.self_replacements.is_empty() || segment.starts_new_source_line)
    {
        return None;
    }

    let [target_effect, restriction_effect] = target_segment.default_effects.as_slice() else {
        return None;
    };
    let targeted = target_effect.downcast_ref::<crate::effects::TaggedEffect>()?;
    let target_only = targeted
        .effect
        .downcast_ref::<crate::effects::TargetOnlyEffect>()?;
    let ChooseSpec::Object(target_filter) = target_only.target.inner() else {
        return None;
    };
    if targeted.tag.as_str() != "targeted_0"
        || target_filter.card_types.as_slice() != [CardType::Creature]
        || !target_filter.attacking
        || triggered.choices.as_slice() != [target_only.target.clone()]
    {
        return None;
    }
    let cant = restriction_effect.downcast_ref::<crate::effects::CantEffect>()?;
    let crate::effect::Restriction::BeBlocked(restricted) = &cant.restriction else {
        return None;
    };
    if !restricted.tagged_constraints.iter().any(|constraint| {
        constraint.tag == targeted.tag
            && constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
    }) || cant.duration != crate::effect::Until::EndOfTurn
    {
        return None;
    }

    let [connive_effect] = connive_segment.default_effects.as_slice() else {
        return None;
    };
    let connived = connive_effect.downcast_ref::<crate::effects::TaggedEffect>()?;
    let connive = connived
        .effect
        .downcast_ref::<crate::effects::ConniveEffect>()?;
    if connive.descriptive || connive.target != ChooseSpec::Tagged(targeted.tag.clone())
        || connive.count != crate::effect::Value::Fixed(1)
    {
        return None;
    }

    let [choice_effect] = choice_segment.default_effects.as_slice() else {
        return None;
    };
    let with_source = choice_effect.downcast_ref::<crate::effects::ExecuteWithSourceEffect>()?;
    if with_source.source.base() != &ChooseSpec::Tagged(targeted.tag.clone()) {
        return None;
    }
    let sequence = with_source
        .effect
        .downcast_ref::<crate::effects::SequenceEffect>()?;
    let [choose_effect] = sequence.effects.as_slice() else {
        return None;
    };
    let choose = choose_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    if sequence.surface != ironsmith_core::SequenceSurface::SentenceLeadingThen
        || sequence.result_label.is_some()
        || choose.filter.card_types.as_slice() != [CardType::Creature]
        || !choose.filter.attacking
        || !choose.filter.other
        || choose.filter.power_relative_to_source
            != Some(crate::filter::SourcePowerRelation::LessThanSource)
        || choose.count != ironsmith_core::ChoiceCount::exactly(1)
        || choose.chooser != PlayerFilter::You
        || choose.tag.as_str() != "__it__"
        || choose.zone != Some(Zone::Battlefield)
        || !choose.additional_zones.is_empty()
        || choose.is_search
        || choose.reveal
        || choose.top_only
        || choose.bottom_only
    {
        return None;
    }

    let [grant_effect] = grant_segment.default_effects.as_slice() else {
        return None;
    };
    let grant = grant_effect.downcast_ref::<crate::effects::ApplyContinuousEffect>()?;
    if grant.until != crate::effect::Until::EndOfTurn
        || !grant.target_spec.as_ref().is_some_and(
            |spec| matches!(spec.base(), ChooseSpec::Tagged(tag) if tag.as_str() == "__it__"),
        )
        || !matches!(
            grant.modification.as_ref(),
            Some(crate::continuous::Modification::AddAbility(ability))
                if ability.id() == crate::static_abilities::StaticAbilityId::DoubleStrike
        )
    {
        return None;
    }

    Some("Whenever you attack, target attacking creature can't be blocked this turn. It connives. Then choose another attacking creature with lesser power. That creature gains double strike until end of turn".to_string())
}

/// Preserve a grammar-proven named source across an Explore instruction and
/// its following source-power gate. The two source sentences deliberately
/// remain separate resolution segments; matching their exact typed shape here
/// prevents the generic trigger join from turning the retained leading `Then`
/// into a second inline connective.
fn describe_named_source_explore_then_exact_power_destruction(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    if triggered.intervening_if.is_some()
        || triggered.presentation_label.is_some()
        || !triggered.choices.is_empty()
    {
        return None;
    }
    let [explore_segment, destroy_segment] = triggered.effects.segments.as_slice() else {
        return None;
    };
    if [explore_segment, destroy_segment]
        .iter()
        .any(|segment| !segment.self_replacements.is_empty() || segment.starts_new_source_line)
    {
        return None;
    }

    let [explore_root] = explore_segment.default_effects.as_slice() else {
        return None;
    };
    let explore = structural_unwrap_render_wrappers(explore_root)
        .downcast_ref::<crate::effects::ExploreEffect>().filter(|effect| !effect.descriptive)?;
    let surface = explore.target.source_reference_surface()?;
    if !matches!(
        surface,
        crate::target::SourceReferenceSurface::FullName(_)
            | crate::target::SourceReferenceSurface::ShortName(_)
    ) {
        return None;
    }

    let [destroy_root] = destroy_segment.default_effects.as_slice() else {
        return None;
    };
    let sequence = destroy_root.downcast_ref::<crate::effects::SequenceEffect>()?;
    if sequence.surface != ironsmith_core::SequenceSurface::SentenceLeadingThen
        || sequence.result_label.is_some()
    {
        return None;
    }
    let [conditional_root] = sequence.effects.as_slice() else {
        return None;
    };
    let conditional = structural_unwrap_render_wrappers(conditional_root)
        .downcast_ref::<crate::effects::ConditionalEffect>()?;
    if conditional.surface != ironsmith_core::ConditionalSurface::TrailingIf
        || !conditional.if_false.is_empty()
    {
        return None;
    }
    let Condition::ValueComparison {
        left,
        operator: ironsmith_core::ValueComparisonOperator::Equal,
        right,
    } = &conditional.condition
    else {
        return None;
    };
    if !matches!(
        left.unhinted(),
        Value::PowerOf(spec) if matches!(spec.unhinted(), ChooseSpec::Source)
    ) || right.unhinted() != &Value::Fixed(20)
        || !right.has_surface_hint(ironsmith_core::ValueSurfaceHint::ExactComparison)
    {
        return None;
    }
    let [destroy_effect] = conditional.if_true.as_slice() else {
        return None;
    };
    let destroy = structural_unwrap_render_wrappers(destroy_effect)
        .downcast_ref::<crate::effects::DestroyEffect>()?;
    if destroy.spec != ChooseSpec::all(ObjectFilter::creature().other()) {
        return None;
    }

    Some(format!(
        "{} explores. Then destroy all other creatures if its power is exactly 20",
        capitalize_first(&surface.display_text())
    ))
}

pub(super) fn describe_triggered_inline_ability(
    triggered: &crate::ability::TriggeredAbility,
    self_subject: &str,
) -> String {
    if triggered.intervening_if.is_none()
        && triggered.presentation_label.is_none()
        && matches!(
            triggered.effects.flattened_default_effects(),
            [effect] if effect
                .downcast_ref::<crate::effects::HauntExileEffect>()
                .is_some_and(|link| !link.descriptive)
        )
    {
        return "Haunt".to_string();
    }
    if let Some(rendered) = describe_structural_hideaway_keyword(triggered) {
        return rendered;
    }
    if let Some(rendered) = describe_kamiz_relational_attacker_sequence(triggered) {
        return rendered;
    }
    if let Some(rendered) = describe_named_source_explore_then_exact_power_destruction(triggered) {
        let trigger = describe_trigger_surface_with_frequency(triggered, None, self_subject);
        return format!("{trigger}, {rendered}");
    }
    if let Some(rendered) = describe_backup_keyword(triggered) {
        return rendered;
    }
    if let Some(rendered) = describe_unique_creature_control_leader_upkeep_control_change(triggered)
    {
        return rendered;
    }
    if let Some(rendered) = describe_targeted_player_or_permanent_counter_unless_life(triggered) {
        return rendered;
    }
    if let Some(rendered) = describe_target_opponent_may_copy_triggering_spell(triggered) {
        return rendered;
    }
    if let Some(rendered) = describe_oath_of_ghouls_triggered_ability(triggered) {
        return rendered;
    }
    if let Some(rendered) = describe_non_owner_controller_state_trigger_sacrifice(triggered) {
        return rendered;
    }
    if let Some(rendered) = describe_copy_exile_with_counters_suspend_triggered_ability(triggered) {
        return rendered;
    }
    if let Some(rendered) = describe_convoke_cast_damage_opponents_and_protected_battles(triggered)
    {
        return rendered;
    }
    if let Some(rendered) = describe_optional_copy_plural_keyword_grant(triggered) {
        return rendered;
    }
    if let Some(rendered) = describe_etb_source_power_reciprocal_damage(triggered) {
        return rendered;
    }
    if let Some(rendered) = describe_tap_for_mana_actual_produced_type_bonus(triggered) {
        return rendered;
    }
    if let Some(rendered) = describe_tap_lands_sharing_mana_types_with_triggering_land(triggered) {
        return rendered;
    }
    if let Some(rendered) = describe_tap_for_mana_additional_mana_trigger(triggered) {
        return rendered;
    }
    if let Some(rendered) = describe_each_player_first_main_counter_then_scaled_mana(triggered) {
        return rendered;
    }
    if let Some(rendered) = describe_each_player_first_main_scaled_artifact_mana(triggered) {
        return rendered;
    }
    if let Some(rendered) =
        describe_active_player_postcombat_opponents_lost_life_mana_trigger(triggered)
    {
        return rendered;
    }

    let (intervening_condition, trigger_frequency) = triggered
        .intervening_if
        .as_ref()
        .map(split_trigger_intervening_if)
        .unwrap_or((None, None));
    let mut intervening_condition =
        retain_state_trigger_residual_condition(&triggered.trigger, intervening_condition);
    intervening_condition = intervening_condition
        .and_then(|condition| remove_presentation_label_chosen_option(&condition, triggered));
    let mut line =
        describe_trigger_surface_with_frequency(triggered, trigger_frequency, self_subject);
    fold_first_time_your_turn_frequency(&mut line, trigger_frequency, &mut intervening_condition);
    if line.to_ascii_lowercase().ends_with("becomes tapped") {
        let mut conjuncts = Vec::new();
        if let Some(condition) = intervening_condition.take() {
            flatten_condition_and_expr(&condition, &mut conjuncts);
        }
        let had_your_turn = conjuncts
            .iter()
            .any(|condition| matches!(condition, Condition::YourTurn));
        conjuncts.retain(|condition| !matches!(condition, Condition::YourTurn));
        intervening_condition = fold_condition_exprs(conjuncts);
        if had_your_turn {
            line.push_str(" during your turn");
        }
    }
    let saga_intervening_condition = if triggered.trigger.saga_chapters().is_some() {
        intervening_condition.take()
    } else {
        None
    };
    if let Some(condition) = intervening_condition {
        line.push_str(", if ");
        line.push_str(&describe_trigger_intervening_condition(
            &condition,
            triggered,
            Some(self_subject),
        ));
    }

    let mut clauses = Vec::new();
    if !triggered.choices.is_empty()
        && !(!triggered.effects.is_empty() && choices_are_simple_targets(&triggered.choices))
    {
        clauses.push(format!(
            "choose {}",
            triggered
                .choices
                .iter()
                .map(describe_choose_spec)
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    if let Some(effects) = describe_triggered_resolution_text(triggered, self_subject) {
        let effects = rewrite_intervening_subtype_union_all_followup(triggered, effects);
        clauses.push(rewrite_intervening_counted_set_back_reference(triggered, effects));
    }

    if !clauses.is_empty() {
        if let Some(condition) = saga_intervening_condition.as_ref() {
            line.push_str(" — If ");
            line.push_str(&describe_trigger_intervening_condition(
                condition,
                triggered,
                Some(self_subject),
            ));
            line.push_str(", ");
            line.push_str(&lowercase_first(&clauses.join(": ")));
        } else if clauses.len() == 1 {
            let only = clauses[0].trim_start();
            if triggered.trigger.saga_chapters().is_some() {
                // A chapter line always reads "III — If ...".
                line.push_str(" — ");
                line.push_str(&capitalize_first(only));
            } else if let Some(rest) = only.strip_prefix("If ") {
                line.push_str(", if ");
                line.push_str(rest.trim_start());
            } else if let Some(rest) = only.strip_prefix("if ") {
                line.push_str(", if ");
                line.push_str(rest.trim_start());
            } else if only.contains(" if ") && !only.contains(". ") && !only.contains(": ") {
                line.push_str(", ");
                line.push_str(&lowercase_first(only));
            } else if triggered.trigger.saga_chapters().is_some() {
                line.push_str(" — ");
                line.push_str(&capitalize_first(only));
            } else if triggered.presentation_label.is_some() {
                line.push_str(", ");
                line.push_str(&lowercase_first(only));
            } else {
                // A triggered ability's trigger and instruction are one
                // sentence in Oracle text. The colon is reserved for costs
                // and labels, not a generic trigger/effect boundary.
                line.push_str(", ");
                line.push_str(&lowercase_first(only));
            }
        } else {
            line.push_str(": ");
            line.push_str(&clauses.join(": "));
        }
    }

    match trigger_frequency {
        Some(TriggerFrequencySurface::AbilityMaxTriggersPerObject(max)) => {
                    line.push_str(&if max == 1 { ". This ability triggers only once".to_string() } else { format!(". This ability triggers only {max} times") });
                }
                Some(TriggerFrequencySurface::AbilityMaxTimesEachTurn(max)) => {
            if max == 1 {
                line.push_str(". This ability triggers only once each turn");
            } else if max == 2 {
                line.push_str(". This ability triggers only twice each turn");
            } else {
                line.push_str(". This ability triggers only ");
                line.push_str(&max.to_string());
                line.push_str(" times each turn");
            }
        }
        Some(TriggerFrequencySurface::DoThisMaxTimesEachTurn(max)) => {
            if max == 1 {
                line.push_str(". Do this only once each turn");
            } else if max == 2 {
                line.push_str(". Do this only twice each turn");
            } else {
                line.push_str(". Do this only ");
                line.push_str(&max.to_string());
                line.push_str(" times each turn");
            }
        }
        _ => {}
    }

    line = normalize_redundant_short_name_etb_surface(line, triggered, self_subject);
    line = normalize_modal_named_source_etb_surface(line, triggered, self_subject);
    line = normalize_spellcast_trigger_mana_value_surface(triggered, line);
    if triggered.presentation_label.is_none()
        && line.starts_with("Whenever you cast a spell that targets this creature")
    {
        line = format!("Heroic — {line}");
    }
    let mut line = apply_triggered_presentation_label(triggered, line);
    let condition_qualified = triggered
        .trigger
        .downcast_ref::<crate::triggers::ConditionQualifiedTrigger>();
    fn puts_stun_counter(effect: &Effect) -> bool {
        if effect
            .downcast_ref::<crate::effects::PutCountersEffect>()
            .is_some_and(|put| put.counter_type == crate::object::CounterType::Stun)
        {
            return true;
        }
        let mut found = false;
        effect.visit_child_effects(&mut |child| {
            if !found {
                found = puts_stun_counter(child);
            }
        });
        found
    }
    let puts_stun_counter = triggered
        .effects
        .all_effects()
        .into_iter()
        .any(puts_stun_counter);
    if condition_qualified.is_some_and(|qualified| qualified.stun_counter_reminder_surface)
        || (condition_qualified.is_some() && puts_stun_counter)
    {
        line.push_str(". ");
        line.push_str(STANDARD_REMINDER_OPEN_SENTINEL);
        line.push_str(
            "If a permanent with a stun counter would become untapped, remove one from it instead.",
        );
        line.push_str(STANDARD_REMINDER_CLOSE_SENTINEL);
    }
    line
}

/// Render the reciprocal ETB damage shape only after the runtime program has
/// retained all three identities: the entering source, the chosen opposing
/// creature, and the latter creature as the source of the return damage.
/// The Battlefield condition is semantic, not presentation metadata; this
/// matcher deliberately rejects the formerly produced unconstrained gate.
fn describe_etb_source_power_reciprocal_damage(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    let enters = triggered
        .trigger
        .downcast_ref::<crate::triggers::ZoneChangeTrigger>()?;
    if !enters.this_object
        || enters.from != crate::triggers::zone_changes::ZonePattern::Any
        || enters.to != crate::triggers::zone_changes::ZonePattern::Specific(Zone::Battlefield)
        || enters.player != crate::triggers::zone_changes::PlayerRelation::Any
        || enters.cause_filter.is_some()
        || enters.during_turn.is_some()
        || enters.timing.is_some()
        || enters.origin_condition.is_some()
        || enters.count_mode != crate::triggers::zone_changes::CountMode::Each
        || enters.this_object_surface
            != Some(crate::target::SourceReferenceSurface::ThisPermanentType(
                "this creature".to_string(),
            ))
        || triggered.intervening_if != Some(Condition::SourceIsInZone(Zone::Battlefield))
        || triggered.presentation_label.is_some()
    {
        return None;
    }
    let [declared_choice] = triggered.choices.as_slice() else {
        return None;
    };
    let [segment] = triggered.effects.segments.as_slice() else {
        return None;
    };
    if segment.starts_new_source_line || !segment.self_replacements.is_empty() {
        return None;
    }
    let [tag_effect, sequence_effect] = segment.default_effects.as_slice() else {
        return None;
    };
    let triggering = tag_effect.downcast_ref::<crate::effects::TagTriggeringObjectEffect>()?;
    let sequence = sequence_effect.downcast_ref::<crate::effects::SequenceEffect>()?;
    if !sequence.surface.is_coordinated() {
        return None;
    }
    let [target_effect, source_damage_effect, return_damage_effect] = sequence.effects.as_slice()
    else {
        return None;
    };
    let target = target_effect.downcast_ref::<crate::effects::TargetOnlyEffect>()?;
    if target.chooser.is_some()
        || target.explicit_declaration
        || target.target.unhinted() != declared_choice.unhinted()
    {
        return None;
    }
    let ChooseSpec::Target(target_inner) = target.target.unhinted() else {
        return None;
    };
    let ChooseSpec::Object(target_filter) = target_inner.unhinted() else {
        return None;
    };
    let mut expected_target = ObjectFilter::creature()
        .in_zone(Zone::Battlefield)
        .controlled_by(PlayerFilter::Opponent);
    expected_target.set_explicit_card_type_noun(Some(CardType::Creature));
    if target_filter != &expected_target {
        return None;
    }

    let source_damage = unwrap_basic_tag_wrappers(source_damage_effect)
        .downcast_ref::<crate::effects::ExecuteWithSourceEffect>()?;
    let source_damage_inner = unwrap_basic_tag_wrappers(&source_damage.effect)
        .downcast_ref::<crate::effects::DealDamageEffect>()?;
    if !matches!(
        source_damage.source.unhinted(),
        ChooseSpec::Tagged(tag) if tag == &triggering.tag
    ) || source_damage_inner.target.unhinted() != target.target.unhinted()
        || !matches!(
            source_damage_inner.amount.unhinted(),
            Value::PowerOf(spec) if spec.unhinted() == source_damage.source.unhinted()
        )
        || source_damage_inner.source_is_combat
        || source_damage_inner.unpreventable
    {
        return None;
    }

    let return_damage = unwrap_basic_tag_wrappers(return_damage_effect)
        .downcast_ref::<crate::effects::ExecuteWithSourceEffect>()?;
    let return_damage_inner = unwrap_basic_tag_wrappers(&return_damage.effect)
        .downcast_ref::<crate::effects::DealDamageEffect>()?;
    if return_damage.source.unhinted() != target.target.unhinted()
        || !matches!(return_damage_inner.target.base(), ChooseSpec::Source)
        || !matches!(
            return_damage_inner.amount.unhinted(),
            Value::PowerOf(spec) if spec.unhinted() == return_damage.source.unhinted()
        )
        || return_damage_inner.source_is_combat
        || return_damage_inner.unpreventable
    {
        return None;
    }

    Some(
        "When this creature enters, if it's on the battlefield, it deals damage equal to its power to target creature an opponent controls and that creature deals damage equal to its power to this creature"
            .to_string(),
    )
}

/// Preserve the event player as both the mana recipient and controller of the
/// counted artifacts for an each-player first-main trigger. The generic mana
/// renderer otherwise repeats the player at the end of the instruction and
/// loses the natural `that player ... they control` correlation.
pub(super) fn describe_each_player_first_main_scaled_artifact_mana(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    if !triggered.choices.is_empty() || triggered.presentation_label.is_some() {
        return None;
    }
    let source_is_untapped = match triggered.intervening_if.as_ref()? {
        Condition::SourceIsUntapped => true,
        Condition::Not(inner) => matches!(inner.as_ref(), Condition::SourceIsTapped),
        _ => false,
    };
    if !source_is_untapped {
        return None;
    }
    let phase = triggered
        .trigger
        .downcast_ref::<crate::triggers::BeginningOfMainPhaseTrigger>()?;
    if phase.player != PlayerFilter::Any
        || phase.phase_type != crate::triggers::phase_step::MainPhaseType::Precombat
        || phase.main_phase_surface != ironsmith_core::trigger_model::MainPhaseSurface::MainPhase
    {
        return None;
    }
    let [segment] = triggered.effects.segments.as_slice() else {
        return None;
    };
    if segment.starts_new_source_line || !segment.self_replacements.is_empty() {
        return None;
    }
    let [effect] = segment.default_effects.as_slice() else {
        return None;
    };
    let add = effect.downcast_ref::<crate::effects::AddScaledManaEffect>()?;
    if add.player != PlayerFilter::IteratedPlayer
        || add.mana.as_slice() != [crate::mana::ManaSymbol::Colorless]
    {
        return None;
    }
    let Value::Count(filter) = add.amount.unhinted() else {
        return None;
    };
    let mut expected = ObjectFilter::artifact().controlled_by(PlayerFilter::IteratedPlayer);
    expected.set_explicit_card_type_noun(Some(CardType::Artifact));
    if filter != &expected {
        return None;
    }

    Some(
        "At the beginning of each player's first main phase, if this artifact is untapped, that player adds {C} for each artifact they control"
            .to_string(),
    )
}

#[cfg(all(test, ironsmith_runtime_parser_tests))]
mod each_player_first_main_scaled_artifact_mana_tests {
    use super::*;

    fn parsed() -> crate::ability::TriggeredAbility {
        let oracle = "At the beginning of each player's first main phase, if this artifact is untapped, that player adds {C} for each artifact they control.";
        let definition = crate::cards::builders::CardDefinitionBuilder::new(
            crate::ids::CardId::new(),
            "First Main Artifact Mana Probe",
        )
        .card_types(vec![CardType::Artifact])
        .parse_text(oracle)
        .expect("typed each-player scaled-mana trigger");
        assert_eq!(
            crate::compiled_text::compiled_text_lines(&definition),
            vec![oracle.to_string()]
        );
        let [ability] = definition.abilities.as_slice() else {
            panic!("expected one ability: {definition:#?}");
        };
        let crate::ability::AbilityKind::Triggered(triggered) = &ability.kind else {
            panic!("expected triggered ability: {ability:#?}");
        };
        triggered.clone()
    }

    #[test]
    fn exact_shape_keeps_the_event_player_and_artifact_count_correlated() {
        let triggered = parsed();
        assert_eq!(
            describe_each_player_first_main_scaled_artifact_mana(&triggered).as_deref(),
            Some(
                "At the beginning of each player's first main phase, if this artifact is untapped, that player adds {C} for each artifact they control"
            )
        );

        let mut changed_actor = triggered.clone();
        let add = changed_actor.effects.segments[0].default_effects[0]
            .downcast_ref::<crate::effects::AddScaledManaEffect>()
            .expect("scaled mana")
            .clone();
        changed_actor.effects.segments[0].default_effects[0] =
            Effect::new(crate::effects::AddScaledManaEffect {
                player: PlayerFilter::You,
                ..add
            });
        assert!(
            describe_each_player_first_main_scaled_artifact_mana(&changed_actor).is_none(),
            "a different recipient must not inherit the event-player pronoun"
        );

        let mut changed_condition = triggered;
        changed_condition.intervening_if = None;
        assert!(
            describe_each_player_first_main_scaled_artifact_mana(&changed_condition).is_none(),
            "the source-untapped condition is part of the compacted shape"
        );
    }
}

/// Preserve the event player across an optional counter action and its
/// result-gated mana payoff. The runtime program deliberately uses
/// `IteratedPlayer` for both the choice and the mana recipient; rendering the
/// second segment as an imperative loses that shared actor.
pub(super) fn describe_each_player_first_main_counter_then_scaled_mana(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    if triggered.intervening_if.is_some()
        || !triggered.choices.is_empty()
        || triggered.presentation_label.is_some()
    {
        return None;
    }
    let phase = triggered
        .trigger
        .downcast_ref::<crate::triggers::BeginningOfMainPhaseTrigger>()?;
    if phase.player != PlayerFilter::Any
        || phase.phase_type != crate::triggers::phase_step::MainPhaseType::Precombat
        || phase.main_phase_surface != ironsmith_core::trigger_model::MainPhaseSurface::MainPhase
    {
        return None;
    }
    let [counter_segment, mana_segment] = triggered.effects.segments.as_slice() else {
        return None;
    };
    if counter_segment.starts_new_source_line
        || mana_segment.starts_new_source_line
        || !counter_segment.self_replacements.is_empty()
        || !mana_segment.self_replacements.is_empty()
    {
        return None;
    }
    let [with_id_effect] = counter_segment.default_effects.as_slice() else {
        return None;
    };
    let with_id = with_id_effect.downcast_ref::<crate::effects::WithIdEffect>()?;
    let may = with_id.effect.downcast_ref::<crate::effects::MayEffect>()?;
    if may.decider != Some(PlayerFilter::IteratedPlayer)
        || may.fallback != crate::decision::FallbackStrategy::Decline
    {
        return None;
    }
    let [put_effect] = may.effects.as_slice() else {
        return None;
    };
    let put = put_effect.downcast_ref::<crate::effects::PutCountersEffect>()?;
    if put.counter_type != crate::object::CounterType::PlusOnePlusOne
        || put.amount.unhinted() != &Value::Fixed(1)
        || !matches!(put.target.base(), ChooseSpec::Source)
        || put.target_count.is_some()
        || put.distributed
    {
        return None;
    }
    let [if_effect] = mana_segment.default_effects.as_slice() else {
        return None;
    };
    let result = if_effect.downcast_ref::<crate::effects::IfEffect>()?;
    if result.condition != with_id.id
        || result.predicate != EffectPredicate::Happened
        || !result.else_.is_empty()
        || result.per_player_result
        || result.prior_result_replacement_surface
    {
        return None;
    }
    let [add_effect] = result.then.as_slice() else {
        return None;
    };
    let add = add_effect.downcast_ref::<crate::effects::AddScaledManaEffect>()?;
    if add.player != PlayerFilter::IteratedPlayer
        || add.mana.as_slice() != [crate::mana::ManaSymbol::Colorless]
        || !matches!(
            add.amount.unhinted(),
            Value::CountersOn(spec, None) if matches!(spec.base(), ChooseSpec::Source)
        )
    {
        return None;
    }

    Some(
        "At the beginning of each player's first main phase, that player may put a +1/+1 counter on this creature. If they do, they add {C} for each counter on it"
            .to_string(),
    )
}

#[cfg(all(test, ironsmith_runtime_parser_tests))]
mod each_player_first_main_counter_mana_surface_tests {
    use super::*;

    fn parsed() -> crate::ability::TriggeredAbility {
        let definition = crate::cards::builders::CardDefinitionBuilder::new(
            crate::ids::CardId::new(),
            "Each Main Counter Probe",
        )
        .card_types(vec![CardType::Creature])
        .parse_text(
            "At the beginning of each player's first main phase, that player may put a +1/+1 counter on this creature. If they do, they add {C} for each counter on it.",
        )
        .expect("typed per-player counter/mana trigger");
        let [ability] = definition.abilities.as_slice() else {
            panic!("expected one ability: {definition:#?}");
        };
        let crate::ability::AbilityKind::Triggered(triggered) = &ability.kind else {
            panic!("expected triggered ability: {ability:#?}");
        };
        triggered.clone()
    }

    #[test]
    fn exact_shape_compacts_but_changed_mana_recipient_does_not() {
        let triggered = parsed();
        assert_eq!(
            describe_each_player_first_main_counter_then_scaled_mana(&triggered).as_deref(),
            Some(
                "At the beginning of each player's first main phase, that player may put a +1/+1 counter on this creature. If they do, they add {C} for each counter on it"
            )
        );

        let mut near_miss = triggered.clone();
        let result = near_miss.effects.segments[1].default_effects[0]
            .downcast_ref::<crate::effects::IfEffect>()
            .expect("result gate")
            .clone();
        let mut changed = result.then[0]
            .downcast_ref::<crate::effects::AddScaledManaEffect>()
            .expect("scaled mana")
            .clone();
        changed.player = PlayerFilter::You;
        let mut result = result;
        result.then[0] = Effect::new(changed);
        near_miss.effects.segments[1].default_effects[0] = Effect::new(result);
        assert!(
            describe_each_player_first_main_counter_then_scaled_mana(&near_miss).is_none(),
            "a different mana recipient must not inherit the event-player pronoun"
        );
    }
}

/// Preserve the combat-relative phase wording and event-participant actor for
/// the reusable "active player gets mana for opponents who lost life" shape.
/// The generic phase renderer deliberately prefers first/second-main wording,
/// while the typed value distinguishes affected opponents from total life
/// lost.
pub(super) fn describe_active_player_postcombat_opponents_lost_life_mana_trigger(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    if triggered.intervening_if.is_some()
        || !triggered.choices.is_empty()
        || triggered.presentation_label.is_some()
    {
        return None;
    }
    let phase = triggered
        .trigger
        .downcast_ref::<crate::triggers::BeginningOfMainPhaseTrigger>()?;
    if phase.player != PlayerFilter::Any
        || phase.phase_type != crate::triggers::phase_step::MainPhaseType::Postcombat
    {
        return None;
    }
    let [segment] = triggered.effects.segments.as_slice() else {
        return None;
    };
    if !segment.self_replacements.is_empty() || segment.starts_new_source_line {
        return None;
    }
    let [effect] = segment.default_effects.as_slice() else {
        return None;
    };
    let add = effect.downcast_ref::<crate::effects::AddScaledManaEffect>()?;
    if add.player != PlayerFilter::Active
        || !matches!(
            add.amount.unhinted(),
            Value::TurnHistoryCount(ironsmith_core::TurnHistoryCount::PlayersLostLife(
                PlayerFilter::Opponent
            ))
        )
    {
        return None;
    }
    let mana = add
        .mana
        .iter()
        .copied()
        .map(describe_mana_symbol)
        .collect::<Vec<_>>()
        .join("");
    Some(format!(
        "At the beginning of each postcombat main phase, the active player adds {} for each of your opponents who lost life this turn",
        if mana.is_empty() { "{0}" } else { &mana }
    ))
}

#[cfg(test)]
mod active_player_postcombat_lost_life_mana_tests {
    use super::*;

    #[test]
    fn belbe_surface_keeps_active_player_and_distinct_opponent_count() {
        let oracle = "At the beginning of each postcombat main phase, the active player adds {C}{C} for each of your opponents who lost life this turn.";
        let definition = crate::compiler_test_support::CardDefinitionBuilder::new(
            crate::ids::CardId::new(),
            "Belbe, Corrupted Observer",
        )
        .supertypes(vec![crate::types::Supertype::Legendary])
        .card_types(vec![crate::types::CardType::Creature])
        .parse_text(oracle)
        .expect("Belbe-style postcombat mana trigger should compile");

        let [ability] = definition.abilities.as_slice() else {
            panic!("expected one triggered ability: {definition:#?}");
        };
        let crate::ability::AbilityKind::Triggered(triggered) = &ability.kind else {
            panic!("expected a triggered ability: {ability:#?}");
        };
        let [effect] = triggered.effects.flattened_default_effects() else {
            panic!("expected one mana effect: {triggered:#?}");
        };
        let add = effect
            .downcast_ref::<crate::effects::AddScaledManaEffect>()
            .expect("expected scaled mana");
        assert_eq!(add.player, PlayerFilter::Active);
        assert!(matches!(
            add.amount.unhinted(),
            Value::TurnHistoryCount(ironsmith_core::TurnHistoryCount::PlayersLostLife(
                PlayerFilter::Opponent
            ))
        ));
        assert_eq!(
            crate::compiled_text::compiled_text_lines(&definition),
            vec![oracle.to_string()]
        );
    }
}

pub(super) fn describe_trigger_intervening_condition(
    condition: &Condition,
    triggered: &crate::ability::TriggeredAbility,
    self_subject: Option<&str>,
) -> String {
    ironsmith_core::filter_model::with_attacked_player_named(
        trigger_names_attacked_player(triggered),
        || describe_trigger_intervening_condition_scoped(condition, triggered, self_subject),
    )
}

fn describe_trigger_intervening_condition_scoped(
    condition: &Condition,
    triggered: &crate::ability::TriggeredAbility,
    self_subject: Option<&str>,
) -> String {
    if let Condition::AttachedToSourceMatches(filter) = condition
        && filter.card_types == [CardType::Creature]
        && (self_subject.is_some_and(|subject| subject.eq_ignore_ascii_case("this aura"))
            || triggered
                .trigger
                .downcast_ref::<crate::triggers::ZoneChangeTrigger>()
                .and_then(|entry| entry.this_object_surface.as_ref())
                .is_some_and(|surface| surface.display_text().eq_ignore_ascii_case("this aura")))
    {
        let mut property = filter.clone();
        property.card_types.clear();
        if property.zone == Some(Zone::Battlefield) {
            property.zone = None;
        }
        if let Some(text) = describe_exact_keyword_condition("enchanted creature", &property) {
            return text;
        }
    }
    if triggered.intervening_if.as_ref() == Some(condition)
        && let Some((text, _)) = describe_triggered_power_difference_counters(triggered)
    {
        return text;
    }
    if trigger_is_this_attacks(&triggered.trigger) {
        let (negated, inner) = match condition {
            Condition::Not(inner) => (true, inner.as_ref()),
            _ => (false, condition),
        };
        let filter = match inner {
            Condition::SourceMatches(filter) => Some(filter),
            Condition::TaggedObjectMatches(tag, filter) if tag.as_str() == "triggering" => {
                Some(filter)
            }
            _ => None,
        };
        if let Some(clause) = filter.and_then(|filter| {
            if negated {
                describe_exact_keyword_condition_negated("it", filter)
            } else {
                describe_exact_keyword_condition("it", filter)
            }
        }) {
            return clause;
        }
    }
    if matches!(condition, Condition::SourceIsInZone(Zone::Battlefield)) {
        if triggered
            .trigger
            .downcast_ref::<crate::triggers::ZoneChangeTrigger>()
            .is_some_and(|entry| {
                entry.this_object
                    && entry.to
                        == crate::triggers::zone_changes::ZonePattern::Specific(Zone::Battlefield)
            })
        {
            return "it's on the battlefield".to_owned();
        }
        return format!(
            "{} is on the battlefield",
            self_subject.unwrap_or("this object")
        );
    }

    if matches!(
        condition,
        Condition::TriggeringObjectBecameTappedFirstTimeThisTurn
    ) && let Some(tapped) = triggered
        .trigger
        .downcast_ref::<crate::triggers::PermanentBecomesTappedTrigger>()
        && let Some(noun) = simple_filter_singular_noun(&tapped.filter)
    {
        return format!("it's the first time that {noun} has become tapped this turn");
    }
    if matches!(
        condition,
        Condition::TriggeringObjectHadCountersPutFirstTimeThisTurn
    ) && let Some(counters) = triggered
        .trigger
        .downcast_ref::<crate::triggers::CounterPutOnTrigger>()
        && let Some(noun) = simple_filter_singular_noun(&counters.filter)
    {
        return format!("it's the first time counters have been put on that {noun} this turn");
    }
    if matches!(condition, Condition::ThisSpellWasKicked)
        && trigger_is_this_enters_battlefield(&triggered.trigger)
    {
        return "it was kicked".to_string();
    }
    if let Condition::SourceHasNoCounter(counter_type) = condition
        && let Some(subject) = self_subject
    {
        if subject == "this creature" {
            return format!(
                "this creature doesn't have {} on it",
                with_indefinite_article(&format!("{} counter", counter_type.description()))
            );
        }
        if subject == "this enchantment" {
            return format!(
                "this enchantment has no {} counters on it",
                counter_type.description()
            );
        }
    }
    if let Condition::TriggeringObjectHadCounters {
        counter_type,
        min_count,
    } = condition
        && trigger_is_this_dies(&triggered.trigger)
    {
        return format!(
            "it had {} on it",
            triggering_object_counter_phrase(*counter_type, *min_count)
        );
    }
    if let Condition::Not(inner) = condition
        && let Condition::TriggeringObjectHadCounters {
            counter_type,
            min_count,
        } = inner.as_ref()
        && trigger_is_this_dies(&triggered.trigger)
    {
        let counter = counter_type.description();
        return if *min_count == 1 {
            format!("it had no {counter} counters on it")
        } else {
            format!("it had fewer than {min_count} {counter} counters on it")
        };
    }
    if let Condition::PlayerCardsInHandOrFewer { player, count } = condition
        && *player == PlayerFilter::You
        && triggered_has_you_difference_draw(triggered)
    {
        let threshold = count + 1;
        if threshold > 0 {
            let count_text = number_word(threshold).unwrap_or_else(|| threshold.to_string());
            return format!("you have fewer than {count_text} cards in hand");
        }
    }
    if matches!(condition, Condition::SourceIsInZone(Zone::Graveyard))
        && let Some(subject) = source_return_from_graveyard_subject(triggered)
    {
        return format!("{subject} is in your graveyard");
    }
    describe_condition(condition)
}

pub(super) fn triggering_object_counter_phrase(
    counter_type: CounterType,
    min_count: u32,
) -> String {
    let counter = counter_type.description();
    if min_count == 1 {
        return with_indefinite_article(&format!("{counter} counter"));
    }
    format!("{min_count} or more {counter} counters")
}

pub(super) fn triggered_has_you_difference_draw(
    triggered: &crate::ability::TriggeredAbility,
) -> bool {
    triggered
        .effects
        .segments
        .iter()
        .flat_map(|segment| segment.default_effects.iter())
        .any(|effect| {
            effect
                .downcast_ref::<crate::effects::DrawCardsEffect>()
                .is_some_and(|draw| {
                    draw.player == PlayerFilter::You
                        && draw.count.has_surface_hint(ValueSurfaceHint::Difference)
                })
        })
}

pub(super) fn source_return_from_graveyard_subject(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    triggered
        .effects
        .segments
        .iter()
        .flat_map(|segment| segment.default_effects.iter())
        .find_map(source_return_from_graveyard_subject_in_effect)
}

pub(super) fn source_return_from_graveyard_subject_in_effect(effect: &Effect) -> Option<String> {
    if let Some(return_to_battlefield) =
        effect.downcast_ref::<crate::effects::MoveToZoneEffect>().and_then(crate::effect_text_shared::GraveyardReturn::from_move)
        && matches!(return_to_battlefield.target.unhinted(), ChooseSpec::Source)
    {
        return Some(describe_choose_spec(&return_to_battlefield.target));
    }
    if let Some(if_effect) = effect.downcast_ref::<crate::effects::IfEffect>() {
        return if_effect
            .then
            .iter()
            .chain(if_effect.else_.iter())
            .find_map(source_return_from_graveyard_subject_in_effect);
    }
    if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
        return source_return_from_graveyard_subject_in_effect(&tagged.effect);
    }
    if let Some(with_id) = effect.downcast_ref::<crate::effects::WithIdEffect>() {
        return source_return_from_graveyard_subject_in_effect(&with_id.effect);
    }
    None
}

pub(super) fn describe_delayed_coin_flip_result(
    schedule: &crate::effects::ScheduleDelayedTriggerEffect,
) -> Option<String> {
    if !schedule.one_shot || schedule.start_next_turn || schedule.until_end_of_turn {
        return None;
    }
    let trigger_text = schedule.trigger.display().to_ascii_lowercase();
    if !trigger_text.contains("beginning of") || !trigger_text.contains("end step") {
        return None;
    }

    let effects: &[Effect] = &schedule.effects;
    let [flip_effect, branch_effect] = effects else {
        return None;
    };
    let flip_with_id = flip_effect.downcast_ref::<crate::effects::WithIdEffect>()?;
    let flip_coin = flip_with_id
        .effect
        .downcast_ref::<crate::effects::FlipCoinEffect>()?;
    if flip_coin.player != PlayerFilter::You {
        return None;
    }

    let if_effect = branch_effect.downcast_ref::<crate::effects::IfEffect>()?;
    if if_effect.condition != flip_with_id.id
        || !matches!(if_effect.predicate, EffectPredicate::DidNotHappen)
        || !if_effect.else_.is_empty()
    {
        return None;
    }
    let [choose_effect, sacrifice_effect] = if_effect.then.as_slice() else {
        return None;
    };
    let choose = choose_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    let sacrifice = sacrifice_view(sacrifice_effect)?;
    let sacrifice_text = describe_choose_then_sacrifice(choose, sacrifice)?;
    if !sacrifice_text.starts_with("you sacrifice ") {
        return None;
    }
    if !choose.filter.tagged_constraints.iter().any(|constraint| {
        constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
            && constraint.tag.as_str().starts_with("targeted_")
    }) {
        return None;
    }

    let object = if choose.filter.card_types.contains(&CardType::Creature) {
        "creature"
    } else if choose.filter.card_types.contains(&CardType::Artifact) {
        "artifact"
    } else if choose.filter.card_types.contains(&CardType::Enchantment) {
        "enchantment"
    } else if choose.filter.card_types.contains(&CardType::Planeswalker) {
        "planeswalker"
    } else if choose.filter.card_types.contains(&CardType::Land) {
        "land"
    } else {
        "permanent"
    };

    Some(format!(
        "Flip a coin at the beginning of the next end step. If you lose the flip, sacrifice that {object}"
    ))
}

pub(super) fn describe_delayed_life_loss_and_source_return(
    schedule: &crate::effects::ScheduleDelayedTriggerEffect,
) -> Option<String> {
    if !schedule.one_shot || schedule.start_next_turn || schedule.until_end_of_turn {
        return None;
    }
    let trigger_text = schedule.trigger.display().to_ascii_lowercase();
    if !trigger_text.contains("beginning of") || !trigger_text.contains("end step") {
        return None;
    }
    let [lose_effect, return_effect] = schedule.effects.flattened_default_effects() else {
        return None;
    };
    let lose =
        unwrap_basic_tag_wrappers(lose_effect).downcast_ref::<crate::effects::LoseLifeEffect>()?;
    let returned = unwrap_basic_tag_wrappers(return_effect)
        .downcast_ref::<crate::effects::ReturnToHandEffect>()?;
    if !matches!(lose.player.base(), ChooseSpec::Player(PlayerFilter::You))
        || !matches!(returned.spec.base(), ChooseSpec::Source)
    {
        return None;
    }

    let lose_text = lowercase_first(describe_effect(lose_effect).trim().trim_end_matches('.'));
    let return_text = lowercase_first(describe_effect(return_effect).trim().trim_end_matches('.'));
    Some(format!(
        "At the beginning of the next end step, {lose_text} and {return_text}"
    ))
}

/// A dies-trigger delayed return is authored action-first because the upkeep
/// belongs to the returned card's owner: "return it ... at the beginning of
/// their next upkeep." The schedule stores the same relationship as an
/// owner-scoped upkeep trigger around a tagged-object move.
pub(super) fn describe_delayed_owned_object_return_at_next_upkeep(
    schedule: &crate::effects::ScheduleDelayedTriggerEffect,
) -> Option<String> {
    if !schedule.one_shot
        || !schedule.start_next_turn
        || schedule.until_end_of_turn
        || schedule.until_end_of_combat
    {
        return None;
    }
    let upkeep = schedule
        .trigger
        .downcast_ref::<crate::triggers::BeginningOfUpkeepTrigger>()?;
    let PlayerFilter::OwnerOf(crate::target::ObjectRef::Tagged(owner_tag)) = &upkeep.player else {
        return None;
    };
    let [return_effect] = schedule.effects.flattened_default_effects() else {
        return None;
    };
    let returned = unwrap_basic_tag_wrappers(return_effect)
        .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)?;
    if returned.zone != Zone::Battlefield
        || returned.verb_surface != ironsmith_core::MoveToZoneVerbSurface::Return
        || returned.battlefield_controller != crate::effects::BattlefieldController::Owner
        || !returned.controller_surface_explicit
        || !matches!(returned.target.base(), ChooseSpec::Tagged(return_tag) if return_tag == owner_tag)
    {
        return None;
    }

    let mut action = "return it to the battlefield".to_string();
    if returned.enters_tapped {
        action.push_str(" tapped");
    }
    action.push_str(" under its owner's control at the beginning of their next upkeep");
    Some(action)
}

/// Preserve an action-first delayed return whose upkeep player and battlefield
/// controller are the same previously targeted opponent.
///
/// The schedule and the nested generic battlefield move independently retain
/// the aliased player. Requiring both links prevents an unrelated delayed move
/// from borrowing the reflexive "that player's/their" surface.
pub(super) fn describe_delayed_source_return_under_target_player_control_at_next_upkeep(
    schedule: &crate::effects::ScheduleDelayedTriggerEffect,
) -> Option<String> {
    if !schedule.one_shot
        || !schedule.start_next_turn
        || schedule.until_end_of_turn
        || schedule.until_end_of_combat
        || schedule.leading_duration_surface
        || schedule.watch_ability_source
        || schedule.watch_all_object_targets
        || schedule.either_of_watched_objects
        || schedule.duration != ironsmith_core::DelayedTriggerDuration::Forever
        || schedule.while_any_tagged_object_in_zone.is_some()
        || !schedule.target_objects.is_empty()
        || schedule.target_tag.is_some()
        || schedule.target_filter.is_some()
        || schedule.controller != PlayerFilter::You
        || schedule.prepayment.is_some()
        || schedule.event_value_from_prior_prevention
    {
        return None;
    }
    let upkeep = schedule
        .trigger
        .downcast_ref::<crate::triggers::BeginningOfUpkeepTrigger>()?;
    let expected_player = PlayerFilter::AliasedTarget(Box::new(PlayerFilter::Opponent));
    if upkeep.player != expected_player {
        return None;
    }
    let [return_effect] = schedule.effects.flattened_default_effects() else {
        return None;
    };
    let returned = unwrap_basic_tag_wrappers(return_effect)
        .downcast_ref::<crate::effects::PutOntoBattlefieldEffect>()?;
    if returned.controller != expected_player
        || !matches!(returned.target.unhinted(), ChooseSpec::Source)
        || !returned.enters_with_counters.is_empty()
    {
        return None;
    }

    let mut action = format!(
        "Return {} to the battlefield",
        describe_choose_spec(&returned.target)
    );
    if returned.tapped {
        action.push_str(" tapped");
    }
    action.push_str(" under that player's control at the beginning of their next upkeep");
    Some(action)
}

/// Dynamic token counts inside a one-shot upkeep schedule are evaluated when
/// that schedule resolves. Preserve the common action-first Oracle surface
/// and make the evaluation point explicit in the trailing X definition.
pub(super) fn describe_delayed_dynamic_token_creation_at_next_upkeep(
    schedule: &crate::effects::ScheduleDelayedTriggerEffect,
) -> Option<String> {
    if !schedule.one_shot
        || !schedule.start_next_turn
        || schedule.until_end_of_turn
        || schedule.until_end_of_combat
    {
        return None;
    }
    let upkeep = schedule
        .trigger
        .downcast_ref::<crate::triggers::BeginningOfUpkeepTrigger>()?;
    if upkeep.player != PlayerFilter::You {
        return None;
    }
    let [create_effect] = schedule.effects.flattened_default_effects() else {
        return None;
    };
    let create = unwrap_basic_tag_wrappers(create_effect)
        .downcast_ref::<crate::effects::CreateTokenEffect>()?;
    if matches!(create.count.unhinted(), Value::Fixed(_)) {
        return None;
    }

    let created = describe_effect(create_effect);
    let created = created.trim().trim_end_matches('.');
    let (action, where_x) = created.split_once(", where X is ")?;
    let where_x = where_x
        .strip_suffix(" at that time")
        .unwrap_or(where_x)
        .trim();
    Some(format!(
        "{action} at the beginning of your next upkeep, where X is {where_x} at that time"
    ))
}

/// Preserve the action-first surface for a delayed draw-step life payment:
/// "that player loses N life at ... unless they pay ... before that draw
/// step." The executable model stores the advance payment window on the
/// delayed registration itself; legacy nested-payment definitions remain
/// renderable while old snapshots migrate. This renderer only recombines the
/// clause after proving the draw-step owner, payer, and life-loss recipient are
/// all the player damaged by the enclosing trigger.
pub(super) fn describe_delayed_draw_step_life_loss_unless_payment(
    schedule: &crate::effects::ScheduleDelayedTriggerEffect,
) -> Option<String> {
    if !schedule.one_shot
        || !schedule.start_next_turn
        || schedule.until_end_of_turn
        || schedule.until_end_of_combat
    {
        return None;
    }
    let draw_step = schedule
        .trigger
        .downcast_ref::<crate::triggers::phase_step::BeginningOfDrawStepTrigger>()?;
    if draw_step.player != PlayerFilter::DamagedPlayer {
        return None;
    }

    let flattened = schedule.effects.flattened_default_effects();
    let (payer, cost, life_effect) = if let Some(prepayment) = &schedule.prepayment {
        let [life_effect] = flattened else {
            return None;
        };
        (&prepayment.player, &prepayment.cost, life_effect)
    } else {
        let [unless_effect] = flattened else {
            return None;
        };
        let unless = unwrap_basic_tag_wrappers(unless_effect)
            .downcast_ref::<crate::effects::UnlessPaysEffect>()?;
        if unless.leading_surface {
            return None;
        }
        let [life_effect] = unless.effects.as_slice() else {
            return None;
        };
        (&unless.player, &unless.cost, life_effect)
    };
    if payer != &draw_step.player {
        return None;
    }
    let life_loss =
        unwrap_basic_tag_wrappers(life_effect).downcast_ref::<crate::effects::LoseLifeEffect>()?;
    if !matches!(life_loss.player.base(), ChooseSpec::Player(player) if player == &draw_step.player)
    {
        return None;
    }

    let life_text = lowercase_first(describe_effect(life_effect).trim().trim_end_matches('.'));
    let payment = describe_total_cost_payment(cost);
    let payment = payment.strip_prefix("Pay ").unwrap_or(&payment);
    Some(format!(
        "{life_text} at the beginning of their next draw step unless they pay {payment} before that draw step"
    ))
}

/// Recombine a poison counter followed by a prepayable delayed second poison
/// counter into the action-first Oracle surface used by Asp-style abilities.
pub(super) fn describe_delayed_upkeep_additional_poison_unless_payment(
    schedule: &crate::effects::ScheduleDelayedTriggerEffect,
) -> Option<String> {
    if !schedule.one_shot
        || !schedule.start_next_turn
        || schedule.until_end_of_turn
        || schedule.until_end_of_combat
    {
        return None;
    }
    let upkeep = schedule
        .trigger
        .downcast_ref::<crate::triggers::phase_step::BeginningOfUpkeepTrigger>()?;
    if upkeep.player != PlayerFilter::DamagedPlayer {
        return None;
    }
    let prepayment = schedule.prepayment.as_ref()?;
    if prepayment.player != upkeep.player {
        return None;
    }
    let [poison_effect] = schedule.effects.flattened_default_effects() else {
        return None;
    };
    let poison = unwrap_basic_tag_wrappers(poison_effect)
        .downcast_ref::<crate::effects::PoisonCountersEffect>()?;
    if poison.player != upkeep.player || poison.count != Value::Fixed(1) {
        return None;
    }

    let payment = describe_total_cost_payment(&prepayment.cost);
    let payment = payment.strip_prefix("Pay ").unwrap_or(&payment);
    Some(format!(
        "the player gets another poison counter at the beginning of their next upkeep unless they pay {payment} before that step"
    ))
}

pub(super) fn describe_delayed_each_player_discard_hand_return_exiled(
    schedule: &crate::effects::ScheduleDelayedTriggerEffect,
) -> Option<String> {
    if !schedule.one_shot || schedule.start_next_turn || schedule.until_end_of_turn {
        return None;
    }
    let trigger_text = schedule.trigger.display().to_ascii_lowercase();
    if !trigger_text.contains("beginning of") || !trigger_text.contains("end step") {
        return None;
    }

    let effects = schedule.effects.flattened_default_effects();
    let Some(for_players_effect) = effects.first() else {
        return None;
    };
    let for_players = for_players_effect.downcast_ref::<crate::effects::ForPlayersEffect>()?;
    if for_players.filter != PlayerFilter::Any {
        return None;
    }
    let coordinated = match for_players.effects.as_slice() {
        [sequence_effect] => sequence_effect
            .downcast_ref::<crate::effects::SequenceEffect>()
            .filter(|sequence| sequence.surface == ironsmith_core::SequenceSurface::Coordinated)
            .map(|sequence| sequence.effects.as_slice()),
        _ => None,
    };
    let (discard_effect, return_effect) =
        match (coordinated, for_players.effects.as_slice(), effects) {
            (Some([discard_effect, return_effect]), _, [_]) => (discard_effect, return_effect),
            (None, [discard_effect, return_effect], [_]) => (discard_effect, return_effect),
            (None, [discard_effect], [_, return_effect]) => (discard_effect, return_effect),
            _ => return None,
        };
    let discard = discard_effect.downcast_ref::<crate::effects::DiscardHandEffect>()?;
    if discard.player != PlayerFilter::IteratedPlayer {
        return None;
    }
    let return_spec = if let Some(return_to_hand) =
        return_effect.downcast_ref::<crate::effects::ReturnToHandEffect>()
    {
        &return_to_hand.spec
    } else {
        let move_to_hand = return_effect.downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)?;
        if move_to_hand.zone != Zone::Hand {
            return None;
        }
        &move_to_hand.target
    };
    if !choose_spec_is_all_exiled_cards_tagged_this_way(return_spec) {
        return None;
    }

    Some(
        "At the beginning of the next end step, each player discards their hand and returns to their hand each card they exiled this way"
            .to_string(),
    )
}

pub(super) fn choose_spec_is_all_exiled_cards_tagged_this_way(spec: &ChooseSpec) -> bool {
    match spec.base() {
        ChooseSpec::All(filter) if filter.zone == Some(Zone::Exile) => {
            filter.tagged_constraints.iter().any(|constraint| {
                constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                    && tag_is_exiled_this_way(&constraint.tag)
            })
        }
        ChooseSpec::Tagged(tag) => tag_is_exiled_this_way(tag),
        _ => false,
    }
}

pub(super) fn tag_is_exiled_this_way(tag: &TagKey) -> bool {
    tag.as_str() == crate::tag::SOURCE_EXILED_TAG
        || tag.as_str().starts_with("exiled_")
        || crate::cards::is_sentence_helper_tag(tag.as_str(), "exiled")
}

/// Return whether a delayed trigger can observe a cast spell, an activated
/// ability, or both. The copy effect itself stores only a generic triggering
/// stack-object reference, so its Oracle noun must come from this typed
/// trigger provenance rather than from the copy effect's fallback surface.
fn delayed_copy_trigger_stack_object_kinds(trigger: &crate::triggers::Trigger) -> (bool, bool) {
    if trigger
        .downcast_ref::<crate::triggers::SpellCastTrigger>()
        .is_some()
    {
        return (true, false);
    }
    if trigger
        .downcast_ref::<crate::triggers::AbilityActivatedTrigger>()
        .is_some()
    {
        return (false, true);
    }
    if let Some(or_trigger) = trigger.downcast_ref::<crate::triggers::OrTrigger>() {
        return or_trigger
            .triggers
            .iter()
            .map(delayed_copy_trigger_stack_object_kinds)
            .fold((false, false), |(spells, abilities), (spell, ability)| {
                (spells || spell, abilities || ability)
            });
    }
    (false, false)
}

fn describe_next_cast_entry_counter_replacement(
    schedule: &crate::effects::ScheduleDelayedTriggerEffect,
) -> Option<String> {
    if schedule.until_end_of_combat
        || schedule.leading_duration_surface
        || schedule.watch_ability_source
        || schedule.watch_all_object_targets
        || schedule.either_of_watched_objects
        || schedule.while_any_tagged_object_in_zone.is_some()
        || !schedule.target_objects.is_empty()
        || schedule.target_tag.is_some()
        || schedule.target_filter.is_some()
        || schedule.controller != PlayerFilter::You
        || schedule.prepayment.is_some()
        || schedule.event_value_from_prior_prevention
    {
        return None;
    }
    let trigger = schedule
        .trigger
        .downcast_ref::<crate::triggers::SpellCastTrigger>()?;
    let spell_filter = trigger.filter.as_ref()?;
    if trigger.caster != PlayerFilter::You
        || trigger.mana_source_filter.is_some()
        || trigger.timing.is_some()
        || trigger.during_turn.is_some()
        || trigger.min_spells_this_turn.is_some()
        || trigger.exact_spells_this_turn.is_some()
        || trigger.count_all_spells_this_turn
        || trigger.from_not_hand
        || trigger.first_spell_of_game
        || spell_filter.card_types.as_slice() != [CardType::Creature]
    {
        return None;
    }
    let [tag_effect, register_effect] = schedule.effects.flattened_default_effects() else {
        return None;
    };
    let tag = tag_effect.downcast_ref::<crate::effects::TagTriggeringObjectEffect>()?;
    let register = register_effect
        .downcast_ref::<crate::effects::RegisterNextBatchEnterWithCountersEffect>()?;
    let mut expected_filter = spell_filter.clone();
    expected_filter.zone = Some(Zone::Battlefield);
    expected_filter.stack_kind = None;
    expected_filter.has_mana_cost = false;
    let Value::Fixed(count) = register.count.unhinted() else {
        return None;
    };
    if register.filter != expected_filter
        || register.same_stable_id_tag.as_ref() != Some(&tag.tag)
        || *count < 1
        || !register
            .count
            .has_surface_hint(ValueSurfaceHint::InlineBattlefieldEntryCounter)
        || !register
            .count
            .has_surface_hint(ValueSurfaceHint::AdditionalEntryCounter)
    {
        return None;
    }
    let counter = describe_counter_type(register.counter_type);
    // "that creature enters with two additional +1/+1 counters on it"
    // (Yuna, Grand Summoner).
    if *count > 1 {
        let count = number_word(*count).unwrap_or_else(|| count.to_string());
        return Some(format!(
            "that creature enters with {count} additional {counter} counters on it"
        ));
    }
    Some(format!(
        "that creature enters with an additional {counter} counter on it"
    ))
}

pub(super) fn describe_next_spell_delayed_trigger(
    schedule: &crate::effects::ScheduleDelayedTriggerEffect,
    additional: bool,
) -> Option<String> {
    if !schedule.one_shot || !schedule.until_end_of_turn || schedule.start_next_turn {
        return None;
    }
    // "When you cast it this turn, ..." (Havengul Lich): the watched spell is
    // the one card the earlier permission named, not any next spell.
    if !additional
        && let Some(cast_trigger) = schedule
            .trigger
            .downcast_ref::<crate::triggers::SpellCastTrigger>()
        && cast_trigger.caster == PlayerFilter::You
        && let Some(spell_filter) = cast_trigger.filter.as_ref()
        && let [constraint] = spell_filter.tagged_constraints.as_slice()
        && constraint.relation == crate::target::TaggedOpbjectRelation::SameStableId
        && (ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
            tagged_constraints: Vec::new(),
            union_surface: Default::default(),
            ..ironsmith_core::filter_model::ObjectFilterFields::from(spell_filter.clone())
        })) == ObjectFilter::default()
    {
        let delayed_text = lowercase_first(&describe_effect_list(&schedule.effects));
        let delayed_text = delayed_text.trim().trim_end_matches('.');
        if !delayed_text.is_empty() {
            return Some(format!("When you cast it this turn, {delayed_text}"));
        }
    }
    let trigger_display =
        cleanup_decompiled_text(schedule.trigger.display().trim().trim_end_matches('.'));
    let trigger_action = trigger_display
        .strip_prefix("Whenever you ")
        .or_else(|| trigger_display.strip_prefix("When you "))?
        .trim();
    // "When you next activate a loyalty ability this turn" (Jaya's Phoenix)
    // leads with the verb itself.
    if !trigger_action.starts_with("cast ")
        && !trigger_action.starts_with("activate ")
        && !trigger_action.contains(" activate ")
    {
        return None;
    }
    let trigger_action = trigger_action
        .strip_suffix(" this turn")
        .unwrap_or(trigger_action)
        .to_string();
    // "When you next cast an instant or sorcery spell": the singular delayed
    // event keeps its article.
    let trigger_action = match trigger_action.strip_prefix("cast ") {
        Some(spell)
            if !["a ", "an ", "another ", "your ", "one ", "two ", "three ", "spells"]
                .iter()
                .any(|lead| spell.starts_with(lead))
                && spell.ends_with(" spell") =>
        {
            format!("cast {}", with_indefinite_article(spell))
        }
        _ => trigger_action,
    };
    let (trigger_can_cast_spell, trigger_can_activate_ability) =
        delayed_copy_trigger_stack_object_kinds(&schedule.trigger);
    if let Some(delayed_text) = describe_next_cast_entry_counter_replacement(schedule) {
        return Some(format!(
            "When you next {trigger_action} this turn, {delayed_text}"
        ));
    }
    let mut delayed_text = lowercase_first(&describe_effect_list(&schedule.effects));
    let copied_object = match (trigger_can_cast_spell, trigger_can_activate_ability) {
        (true, true) => "spell or ability",
        (false, true) => "ability",
        _ => "spell",
    };
    // An authored "copy it" keeps the pronoun (Rimefire Torque).
    let authored_pronoun = schedule
        .effects
        .flattened_default_effects()
        .iter()
        .any(|effect| copy_spell_from_effect(effect).is_some_and(|copy| copy.target_reference_pronoun));
    if !authored_pronoun && let Some(rest) = delayed_text.strip_prefix("copy it") {
        delayed_text = format!("copy that {copied_object}{rest}");
    } else if copied_object != "spell"
        && !delayed_text.starts_with(&format!("copy that {copied_object}"))
        && let Some(rest) = delayed_text.strip_prefix("copy that spell")
    {
        delayed_text = format!("copy that {copied_object}{rest}");
    }
    if additional {
        let copied_object_surface = if authored_pronoun {
            "copy it".to_string()
        } else {
            format!("copy that {copied_object}")
        };
        delayed_text = delayed_text.replacen(
            &copied_object_surface,
            &format!("{copied_object_surface} an additional time"),
            1,
        );
    }
    Some(format!(
        "When you next {trigger_action} this turn, {delayed_text}"
    ))
}

/// Render the exact one-shot copy loop that chooses a new legal recipient for
/// each opponent other than the opponent singled out by the triggering spell.
/// Every relationship here is executable: the cast trigger owns the original
/// target, the player loop excludes that target/controller, and the copy is
/// retargeted only to the choice made inside that same loop iteration.
pub(super) fn describe_next_spell_each_other_opponent_copy_loop(
    schedule: &crate::effects::ScheduleDelayedTriggerEffect,
) -> Option<String> {
    if !schedule.one_shot
        || !schedule.until_end_of_turn
        || schedule.start_next_turn
        || schedule.until_end_of_combat
        || schedule.leading_duration_surface
        || schedule.watch_ability_source
        || schedule.watch_all_object_targets
        || schedule.either_of_watched_objects
        || schedule.duration != ironsmith_core::DelayedTriggerDuration::EndOfTurn
        || schedule.while_any_tagged_object_in_zone.is_some()
        || !schedule.target_objects.is_empty()
        || schedule.target_tag.is_some()
        || schedule.target_filter.is_some()
        || schedule.controller != PlayerFilter::You
        || schedule.prepayment.is_some()
        || schedule.event_value_from_prior_prevention
    {
        return None;
    }

    let trigger = schedule
        .trigger
        .downcast_ref::<crate::triggers::SpellCastTrigger>()?;
    let mut expected_spell = ObjectFilter::instant_or_sorcery()
        .targeting_only(
            Some(PlayerFilter::Opponent),
            Some(ObjectFilter::permanent().controlled_by(PlayerFilter::Opponent)),
        )
        .target_count_exact(1);
    expected_spell.has_mana_cost = true;
    if trigger.filter.as_ref()? != &expected_spell
        || trigger.caster != PlayerFilter::You
        || trigger.mana_source_filter.is_some()
        || trigger.timing.is_some()
        || trigger.during_turn.is_some()
        || trigger.min_spells_this_turn.is_some()
        || trigger.exact_spells_this_turn.is_some()
        || trigger.count_all_spells_this_turn
        || trigger.from_not_hand
        || trigger.first_spell_of_game
    {
        return None;
    }

    let [tag_triggering_effect, for_players_effect] = schedule.effects.flattened_default_effects()
    else {
        return None;
    };
    let tag_triggering =
        tag_triggering_effect.downcast_ref::<crate::effects::TagTriggeringObjectEffect>()?;
    if tag_triggering.tag.as_str() != "triggering" {
        return None;
    }
    let for_players = for_players_effect.downcast_ref::<crate::effects::ForPlayersEffect>()?;
    if for_players.filter
        != PlayerFilter::excluding(
            PlayerFilter::Opponent,
            PlayerFilter::TargetPlayerOrControllerOfTarget,
        )
    {
        return None;
    }

    let [choice_effect, copy_effect, retarget_effect] = for_players.effects.as_slice() else {
        return None;
    };
    let tagged_choice = choice_effect.downcast_ref::<crate::effects::TaggedEffect>()?;
    let choice = tagged_choice
        .effect
        .downcast_ref::<crate::effects::TargetOnlyEffect>()?;
    let expected_permanent = ObjectFilter::permanent().controlled_by(PlayerFilter::IteratedPlayer);
    if choice.chooser.is_some()
        || choice.explicit_declaration
        || !matches!(
            choice.target.base(),
            ChooseSpec::ObjectOrPlayer(object, PlayerFilter::IteratedPlayer)
                if object == &expected_permanent
        )
    {
        return None;
    }

    let (copied_tag, copy) = tagged_copy_spell_from_effect(copy_effect)?;
    if copied_tag.as_str() != "__copied_stack_object__"
        || copy.count != Value::Fixed(1)
        || copy.copier != PlayerFilter::You
        || copy.target_reference_kind != Some(crate::filter::StackObjectKind::Spell)
        || copy.target_reference_pronoun
        || !matches!(&copy.target, ChooseSpec::Tagged(tag) if tag.as_str() == "triggering")
        || !copy.removed_supertypes.is_empty()
        || copy.has_characteristic_modifiers()
    {
        return None;
    }

    let retarget = retarget_effect.downcast_ref::<crate::effects::RetargetStackObjectEffect>()?;
    if retarget.chooser != PlayerFilter::You
        || retarget.require_change
        || retarget.new_target_restriction.is_some()
        || !matches!(&retarget.target, ChooseSpec::Tagged(tag) if tag == copied_tag)
    {
        return None;
    }
    let Some(fixed) = retarget.mode.fixed_target() else {
        return None;
    };
    let ChooseSpec::ObjectOrPlayer(chosen_object, PlayerFilter::IteratedPlayer) = fixed.base()
    else {
        return None;
    };
    let mut expected_chosen_object = expected_permanent;
    expected_chosen_object
        .tagged_constraints
        .push(crate::filter::TaggedObjectConstraint {
            tag: tagged_choice.tag.clone(),
            relation: crate::filter::TaggedOpbjectRelation::IsTaggedObject,
        });
    if chosen_object != &expected_chosen_object {
        return None;
    }

    Some(
        "When you next cast an instant or sorcery spell that targets only a single opponent or a single permanent an opponent controls this turn, for each other opponent, choose that player or a permanent they control, copy that spell, and the copy targets the chosen player or permanent"
            .to_string(),
    )
}

/// An enters trigger may create a one-shot watcher using the authored
/// object-first surface, `copy the next spell ... when you cast it`. Keep that
/// wording only for the exact typed watcher; other delayed spell-copy effects
/// retain the ordinary `When you next cast ...` rendering.
fn describe_etb_copy_next_spell_when_cast(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    let enters = triggered
        .trigger
        .downcast_ref::<crate::triggers::ZoneChangeTrigger>()?;
    if !enters.this_object
        || enters.from != crate::triggers::zone_changes::ZonePattern::Any
        || enters.to != crate::triggers::zone_changes::ZonePattern::Specific(Zone::Battlefield)
        || !triggered.choices.is_empty()
        || triggered.intervening_if.is_some()
    {
        return None;
    }
    let [segment] = triggered.effects.segments.as_slice() else {
        return None;
    };
    if !segment.self_replacements.is_empty() {
        return None;
    }
    let [tag_effect, schedule_effect] = segment.default_effects.as_slice() else {
        return None;
    };
    let triggering = tag_effect.downcast_ref::<crate::effects::TagTriggeringObjectEffect>()?;
    if triggering.tag.as_str() != "triggering" {
        return None;
    }
    let schedule =
        schedule_effect.downcast_ref::<crate::effects::ScheduleDelayedTriggerEffect>()?;
    let watcher = describe_next_spell_delayed_trigger(schedule, false)?;
    let watcher = watcher.trim().trim_end_matches('.');
    if watcher
        != "When you next cast a spell this turn, copy it and you may choose new targets for the copy"
        && watcher
            != "When you next cast a spell this turn, copy that spell. You may choose new targets for the copy"
    {
        return None;
    }
    Some(format!(
        "copy the next spell you cast this turn when you cast it. You may choose new targets for the copy. {STANDARD_REMINDER_OPEN_SENTINEL}A copy of a permanent spell becomes a token.{STANDARD_REMINDER_CLOSE_SENTINEL}"
    ))
}

/// "copy the next instant or sorcery spell with mana value 2 or less you cast
/// this turn when you cast it. If this creature was kicked, copy that spell
/// twice instead. You may choose new targets for the copies." (Sea Gate
/// Stormcaller): a one-copy watcher whose kicked self-replacement schedules
/// the same watcher copying twice.
fn describe_etb_copy_next_filtered_spell_kicked_twice(
    triggered: &crate::ability::TriggeredAbility,
) -> Option<String> {
    let enters = triggered
        .trigger
        .downcast_ref::<crate::triggers::ZoneChangeTrigger>()?;
    if !enters.this_object
        || enters.to != crate::triggers::zone_changes::ZonePattern::Specific(Zone::Battlefield)
        || !triggered.choices.is_empty()
        || triggered.intervening_if.is_some()
    {
        return None;
    }
    let [segment] = triggered.effects.segments.as_slice() else {
        return None;
    };
    let [default_schedule] = segment.default_effects.as_slice() else {
        return None;
    };
    let [branch] = segment.self_replacements.as_slice() else {
        return None;
    };
    if !matches!(
        &branch.condition,
        crate::effect::Condition::TurnHistory(
            ironsmith_core::TurnHistoryCondition::SourceWasKicked { .. }
        )
    ) {
        return None;
    }
    let [replacement_schedule] = branch.replacement_effects.as_slice() else {
        return None;
    };
    let once = describe_next_spell_delayed_trigger(
        default_schedule.downcast_ref::<crate::effects::ScheduleDelayedTriggerEffect>()?,
        false,
    )?;
    let twice = describe_next_spell_delayed_trigger(
        replacement_schedule.downcast_ref::<crate::effects::ScheduleDelayedTriggerEffect>()?,
        false,
    )?;
    let spell = once
        .strip_prefix("When you next cast ")?
        .strip_suffix(" this turn, copy that spell. You may choose new targets for the copy")?;
    let twice_spell = twice.strip_prefix("When you next cast ")?.strip_suffix(
        " this turn, copy that spell twice. You may choose new targets for the copies",
    )?;
    if spell != twice_spell {
        return None;
    }
    // "copy the next instant ..." takes the definite article in place of the
    // watcher's indefinite one.
    let spell = spell
        .strip_prefix("an ")
        .or_else(|| spell.strip_prefix("a "))
        .unwrap_or(spell);
    // The trigger display puts the head noun last ("instant or sorcery with
    // mana value 2 or less spell"); the authored surface reads it before the
    // qualifier.
    let spell = match spell.strip_suffix(" spell") {
        Some(body) => match body.split_once(" with ") {
            Some((head, qualifier)) => format!("{head} spell with {qualifier}"),
            None => format!("{body} spell"),
        },
        None => spell.to_string(),
    };
    let condition = super::normalize_common::describe_condition(&branch.condition);
    Some(format!(
        "copy the next {spell} you cast this turn when you cast it. If {condition}, copy that spell twice instead. You may choose new targets for the copies"
    ))
}

pub(super) fn describe_play_card_this_way_delayed_trigger(
    schedule: &crate::effects::ScheduleDelayedTriggerEffect,
) -> Option<String> {
    if !schedule.one_shot || !schedule.until_end_of_turn || schedule.start_next_turn {
        return None;
    }
    let either = schedule
        .trigger
        .downcast_ref::<crate::triggers::OrTrigger>()?;
    let [first, second] = either.triggers.as_slice() else {
        return None;
    };
    let (spell, land) = if let (Some(spell), Some(land)) = (
        first.downcast_ref::<crate::triggers::SpellCastTrigger>(),
        second.downcast_ref::<crate::triggers::PlayerPlaysLandTrigger>(),
    ) {
        (spell, land)
    } else if let (Some(land), Some(spell)) = (
        first.downcast_ref::<crate::triggers::PlayerPlaysLandTrigger>(),
        second.downcast_ref::<crate::triggers::SpellCastTrigger>(),
    ) {
        (spell, land)
    } else {
        return None;
    };
    let spell_filter = spell.filter.as_ref()?;
    if spell.caster != PlayerFilter::You
        || spell.during_turn.is_some()
        || spell.min_spells_this_turn.is_some()
        || spell.exact_spells_this_turn.is_some()
        || spell.from_not_hand
        || land.player != PlayerFilter::You
        || spell_filter != &land.filter
        || !spell_filter.tagged_constraints.iter().any(|constraint| {
            constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
        })
    {
        return None;
    }
    let delayed = lowercase_first(&describe_effect_list(&schedule.effects));
    Some(format!("When you play a card this way, {delayed}"))
}

pub(super) fn describe_unless_pays_lose_game_payment(effects: &[Effect]) -> Option<String> {
    let [effect] = effects else {
        return None;
    };
    let unless_pays = effect.downcast_ref::<crate::effects::UnlessPaysEffect>()?;
    if unless_pays.player != PlayerFilter::You {
        return None;
    }
    let [lose_effect] = unless_pays.effects.as_slice() else {
        return None;
    };
    let lose_game = lose_effect.downcast_ref::<crate::effects::LoseTheGameEffect>()?;
    if lose_game.player != PlayerFilter::You {
        return None;
    }
    let display = describe_total_cost_payment(&unless_pays.cost);
    Some(display.strip_prefix("Pay ").unwrap_or(&display).to_string())
}

pub(super) fn normalize_modal_named_source_etb_surface(
    line: String,
    triggered: &crate::ability::TriggeredAbility,
    _subject: &str,
) -> String {
    let Some(zone_trigger) = triggered
        .trigger
        .downcast_ref::<crate::triggers::ZoneChangeTrigger>()
    else {
        return line;
    };
    if zone_trigger.this_object
        || zone_trigger.to
            != crate::triggers::zone_changes::ZonePattern::Specific(Zone::Battlefield)
        || zone_trigger.object_filter.subtypes.len() != 1
        || !line.contains("choose one or both")
    {
        return line;
    }
    let subtype = format!("{:?}", zone_trigger.object_filter.subtypes[0]);
    let prefix = format!("Whenever a {subtype} enters,");
    if let Some(start) = line.find(&prefix)
        && (start == 0 || line[..start].ends_with(": "))
    {
        let rest = &line[start + prefix.len()..];
        return format!("{}When this creature enters,{rest}", &line[..start]);
    }
    line
}

/// Suffix for entry counters fused onto a return-to-battlefield move
/// ("with a +1/+1 counter on it").
pub(crate) fn describe_entry_counters_suffix(
    counters: &[ironsmith_core::BattlefieldEntryCounterSpec],
) -> String {
    if counters.is_empty() {
        return String::new();
    }
    if counters
        .iter()
        .any(|spec| spec.condition.is_some() || spec.object_filter.is_some())
    {
        return String::new();
    }
    let parts = counters
        .iter()
        .map(|spec| {
            let type_text = describe_counter_type(spec.counter_type);
            match &spec.amount {
                Value::Fixed(1) => format!("a {type_text} counter"),
                Value::Fixed(n) => {
                    let count_word = crate::compiled_text::normalize_common::number_word(*n)
                        .unwrap_or_else(|| n.to_string());
                    format!("{count_word} {type_text} counters")
                }
                amount => format!("{} {type_text} counters", describe_value(amount)),
            }
        })
        .collect::<Vec<_>>();
    format!(" with {} on it", join_with_and(&parts))
}

#[cfg(test)]
mod typed_attack_tax_render_tests {
    use super::*;

    #[test]
    fn typed_attack_tax_renders_from_cost_filter_and_scope_without_label() {
        let cases = [
            (
                ObjectFilter::creature(),
                true,
                crate::cost::TotalCost::mana(crate::mana::ManaCost::from_pips(vec![vec![
                    crate::mana::ManaSymbol::White,
                    crate::mana::ManaSymbol::Life(2),
                ]])),
                "Creatures can't attack you or planeswalkers you control unless their controller pays {W/P} for each of those creatures",
            ),
            (
                ObjectFilter::creature().without_colors(crate::color::ColorSet::BLACK),
                false,
                crate::cost::TotalCost::mana(crate::mana::ManaCost::from_pips(vec![vec![
                    crate::mana::ManaSymbol::Generic(2),
                ]])),
                "Nonblack creatures can't attack you unless their controller pays {2} for each creature they control that's attacking you",
            ),
            (
                ObjectFilter::creature(),
                true,
                crate::cost::TotalCost::from_cost(crate::costs::Cost::dynamic_mana(
                    ironsmith_core::DynamicManaCost::from_x(
                        crate::mana::ManaCost::from_pips(vec![vec![crate::mana::ManaSymbol::X]]),
                        Value::Count(
                            ObjectFilter::default()
                                .with_type(crate::types::CardType::Enchantment)
                                .controlled_by(PlayerFilter::You),
                        ),
                    ),
                )),
                "Creatures can't attack you or planeswalkers you control unless their controller pays {X} for each of those creatures, where X is the number of enchantments you control",
            ),
        ];
        for (filter, scope, cost, expected) in cases {
            let ability = crate::static_abilities::StaticAbility::attack_cost(
                filter,
                scope,
                cost,
                "ignored arbitrary display label",
            );
            assert_eq!(
                describe_static_ability_with_subject(&ability, "this permanent"),
                expected
            );
        }
    }
}

#[cfg(test)]
#[test]
fn attached_orientation_restrictions_render_from_typed_predicates() {
    let affected = ObjectFilter::creature().match_tagged(
        "equipped",
        crate::filter::TaggedOpbjectRelation::IsTaggedObject,
    );
    let mut property = ObjectFilter::creature();
    property.zone = None;
    property.face_down = Some(true);
    let model = crate::static_abilities::CompiledStaticAbility::restriction(
        crate::effect::Restriction::transform(affected),
        "unrelated display text",
    )
    .with_condition(Condition::AttachedToSourceMatches(property));
    let ability = crate::static_abilities::StaticAbility::from_model(model);
    assert_eq!(
        describe_static_ability_with_subject(&ability, "this equipment"),
        "As long as equipped creature is face down, it can't transform"
    );
}

/// The condition on an excess-damage redirect. A damage-source condition
/// names the object dealing the damage by its description ("the creature you
/// control has trample"), since that object was introduced earlier.
pub(super) fn describe_excess_redirect_condition(condition: &Condition) -> String {
    if let Condition::SourceMatches(filter) = condition
        && let [ability] = filter.static_abilities.as_slice()
        && let Some(keyword) =
            crate::compiled_text::normalize_common::describe_source_condition_static_ability(
                *ability,
            )
    {
        let mut subject = filter.clone();
        subject.static_abilities.clear();
        let description = subject.description();
        let description = description
            .strip_prefix("a ")
            .or_else(|| description.strip_prefix("an "))
            .unwrap_or(&description);
        return format!("the {description} has {keyword}");
    }
    crate::compiled_text::normalize_common::describe_condition(condition)
}


#[cfg(test)]
#[test]
fn replacement_reflexive_followup_preserves_multisentence_payment_and_reward() {
    let definition = crate::CardDefinitionBuilder::new(
        crate::ids::CardId::new(), "Reflexive Replacement Probe",
    ).card_types(vec![CardType::Creature])
    .parse_text("If a nontoken creature an opponent controls would die, exile it instead. When you do, you may pay {2}. If you do, create a 1/1 black and green Pest creature token with \"When this token dies, you gain 1 life.\"")
    .expect("reflexive replacement compiles");
    let rendered = crate::compiled_text::compiled_text_lines(&definition).join("\n");
    assert!(rendered.contains("exile it instead. When you do"), "{rendered}");
    assert!(rendered.contains("you may pay {2}"), "{rendered}");
    assert!(rendered.contains("Pest creature token"), "{rendered}");
    assert!(rendered.contains("you gain 1 life"), "{rendered}");
}

/// "look at the top X cards of your library, put all but one of them on the
/// bottom of your library in a random order, then draw a card" (Aladdin's
/// Lamp): the looked cards are pooled, one is kept, the rest go to the
/// bottom, and the draw then takes the kept card.
fn describe_looked_keep_one_rest_bottom_then_draw(effects: &[Effect]) -> Option<String> {
    let [look_effect, pool_effect, choose_effect, remainder_effect, draw_effect] = effects else {
        return None;
    };
    let look = structural_unwrap_render_wrappers(look_effect)
        .downcast_ref::<crate::effects::LookAtTopCardsEffect>()?;
    let pool = structural_unwrap_render_wrappers(pool_effect)
        .downcast_ref::<crate::effects::TagMatchingObjectsEffect>()?;
    let choose = structural_unwrap_render_wrappers(choose_effect)
        .downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
    let remainder = structural_unwrap_render_wrappers(remainder_effect)
        .downcast_ref::<crate::effects::PutTaggedRemainderOnLibraryBottomEffect>()?;
    let draw = structural_unwrap_render_wrappers(draw_effect)
        .downcast_ref::<crate::effects::DrawCardsEffect>()?;
    let only_tagged = |filter: &ObjectFilter, tag: &TagKey| {
        let mut rest = filter.clone();
        rest.zone = None;
        rest.union_surface = Default::default();
        let constraints = std::mem::take(&mut rest.tagged_constraints);
        matches!(constraints.as_slice(), [constraint]
            if &constraint.tag == tag
                && constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject)
            && rest == ObjectFilter::default()
    };
    if look.player != PlayerFilter::You
        || look.viewer != PlayerFilter::You
        || look.reveal
        || !pool.additional_zones.is_empty()
        || !only_tagged(&pool.filter, &look.tag)
        || choose.chooser != PlayerFilter::You
        || choose.is_search
        || choose.reveal
        || choose.count_value.is_some()
        || choose.aggregate_constraint.is_some()
        || !choose.additional_zones.is_empty()
        || choose.count.dynamic_x
        || choose.count.min != 1
        || choose.count.max != Some(1)
        || !only_tagged(&choose.filter, &pool.tag)
        || remainder.tag != pool.tag
        || remainder.keep_tagged.as_ref() != Some(&choose.tag)
        || remainder.player != PlayerFilter::You
        || draw.player != PlayerFilter::You
        || !matches!(draw.count.unhinted(), Value::Fixed(1))
    {
        return None;
    }
    let (look_count, noun, where_clause) = describe_top_count_noun_and_where_clause(&look.count);
    let order = match remainder.order {
        crate::effects::consult_helpers::LibraryBottomOrder::Random => " in a random order",
        crate::effects::consult_helpers::LibraryBottomOrder::ChooserChooses => " in any order",
    };
    Some(format!(
        "Look at the top {look_count} {noun} of your library{where_clause}, put all but one of them on the bottom of your library{order}, then draw a card"
    ))
}

/// "Exile Sol'Kanar, then return it to the battlefield under an opponent's
/// control." (Sol'Kanar the Tainted): the source's own exile, your choice of
/// an opponent, and the source-exiled card's return under that chosen
/// player's control are Oracle's single return clause.
fn describe_exile_source_then_return_under_chosen_opponent(
    sequence: &crate::effects::SequenceEffect,
) -> Option<String> {
    if sequence.surface != ironsmith_core::SequenceSurface::CommaThen {
        return None;
    }
    let [exile_effect, choose_effect, put_effect] = sequence.effects.as_slice() else {
        return None;
    };
    let exile = exile_effect.downcast_ref::<crate::effects::ExileEffect>()?;
    let choose = choose_effect.downcast_ref::<crate::effects::ChoosePlayerEffect>()?;
    let put = put_effect.downcast_ref::<crate::effects::PutOntoBattlefieldEffect>()?;
    if exile.face_down
        || !matches!(exile.spec.base(), ChooseSpec::Source)
        || choose.chooser != PlayerFilter::You
        || choose.filter != PlayerFilter::Opponent
        || choose.random
        || !choose.excluded_tags.is_empty()
        || put.tapped
        || !put.enters_with_counters.is_empty()
        || !matches!(put.target.base(), ChooseSpec::Tagged(tag) if tag.as_str() == crate::tag::SOURCE_EXILED_TAG)
        || !matches!(&put.controller, PlayerFilter::TaggedPlayer(tag)
            if *tag == choose.tag || tag.as_str() == "__it__")
    {
        return None;
    }
    let exile_text = describe_effect(exile_effect);
    let exile_text = exile_text.trim().trim_end_matches('.');
    if !exile_text.starts_with("Exile ") || exile_text.contains(',') {
        return None;
    }
    Some(format!(
        "{exile_text}, then return it to the battlefield under an opponent's control"
    ))
}

/// "As Indominus Rex enters, discard any number of creature cards. It enters
/// with a flying counter on it if a card discarded this way has flying. The
/// same is true for first strike, ..., and vigilance." The entry program
/// discards a tagged set, then puts one keyword counter on the source for
/// each keyword some discarded card has.
pub(crate) fn describe_discarded_keyword_entry_counters(
    program: &crate::resolution::ResolutionProgram,
    lead: &str,
) -> Option<String> {
    let [discard_effect, conditionals @ ..] = program.flattened_default_effects() else {
        return None;
    };
    let tagged = discard_effect.downcast_ref::<crate::effects::TaggedEffect>()?;
    let discard = tagged.effect.downcast_ref::<crate::effects::DiscardEffect>()?;
    if !discard.any_number || discard.random || discard.player != PlayerFilter::You {
        return None;
    }
    let mut discarded = discard.card_filter.clone()?;
    if discarded.zone != Some(Zone::Hand) {
        return None;
    }
    discarded.zone = None;
    discarded.owner = None;
    // Discarded objects are cards in hand: "discard ... creature cards".
    discarded.set_explicit_card_noun(true);
    if conditionals.len() < 2 {
        return None;
    }
    let mut keywords = Vec::with_capacity(conditionals.len());
    for effect in conditionals {
        let conditional = effect.downcast_ref::<crate::effects::ConditionalEffect>()?;
        let crate::effect::Condition::TaggedObjectMatches(tag, filter) = &conditional.condition else {
            return None;
        };
        if *tag != tagged.tag || filter.static_abilities.len() != 1 || !conditional.if_false.is_empty() {
            return None;
        }
        let [put_effect] = conditional.if_true.as_slice() else { return None };
        let put = put_effect.downcast_ref::<crate::effects::PutCountersEffect>()?;
        if !matches!(put.target.base(), ChooseSpec::Source)
            || !matches!(put.amount.unhinted(), crate::effect::Value::Fixed(1))
        {
            return None;
        }
        keywords.push(describe_counter_type(put.counter_type));
    }
    let (first, others) = keywords.split_first()?;
    let list = match others {
        [only] => only.clone(),
        [init @ .., last] => format!("{}, and {last}", init.join(", ")),
        [] => return None,
    };
    Some(format!(
        "{lead}, discard any number of {}. It enters with {} on it if a card discarded this way has {first}. The same is true for {list}",
        pluralize_noun_phrase(strip_leading_article(&discarded.description())),
        with_indefinite_article(&format!("{first} counter")),
    ))
}
