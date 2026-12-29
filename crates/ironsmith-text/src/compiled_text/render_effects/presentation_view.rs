//! Show executable instruction shapes the way their text states them.
//!
//! Some instructions carry extra bookkeeping so that they execute exactly:
//! a casting restriction checked on the proposed spell, an affected set named
//! before its counters are placed, or a tag for the cards as they exist in
//! exile. None of that is printed. The renderers match on the plain
//! instruction, so this view restores it before they run. It never reaches
//! execution.
use super::*;
use crate::effects::*;
use crate::filter::{TaggedObjectConstraint, TaggedOpbjectRelation};
use ironsmith_core::GrantPlayTaggedObjectSurface as Surface;

/// The presentation view of an instruction list, or `None` when the list
/// already reads as it is printed.
pub(crate) fn presentation_view(effects: &[Effect]) -> Option<Vec<Effect>> {
    let mut view: Option<Vec<Effect>> = None;
    for (index, effect) in effects.iter().enumerate() {
        if let Some(shown) = nested_view(effect) {
            view.get_or_insert_with(|| effects.to_vec())[index] = shown;
        }
    }
    for step in [
        restricted_cast_pools,
        counters_on_named_set,
        searched_cards_exiled,
        capped_cast_choice,
        milled_card_choice,
    ] {
        if let Some(shown) = step(view.as_deref().unwrap_or(effects)) {
            view = Some(shown);
        }
    }
    view
}

/// [`presentation_view`] over a whole program.
pub(crate) fn presentation_view_program(
    program: &crate::resolution::ResolutionProgram,
) -> Option<crate::resolution::ResolutionProgram> {
    let mut shown: Option<crate::resolution::ResolutionProgram> = None;
    for (index, segment) in program.segments.iter().enumerate() {
        if let Some(view) = presentation_view(&segment.default_effects) {
            shown.get_or_insert_with(|| program.clone()).segments[index].default_effects = view;
        }
    }
    shown
}

fn nested_view(effect: &Effect) -> Option<Effect> {
    macro_rules! lists {
        ($($ty:ty => [$($field:ident),+]),+ $(,)?) => {$(
            if let Some(model) = effect.downcast_ref::<$ty>() {
                let mut shown: Option<$ty> = None;
                $(if let Some(view) = presentation_view(&model.$field) {
                    shown.get_or_insert_with(|| model.clone()).$field = view;
                })+
                return shown.map(Effect::new);
            }
        )+};
    }
    lists! {
        SequenceEffect => [effects],
        MayEffect => [effects],
        ForPlayersEffect => [effects],
        ForEachObject => [effects],
        ForEachTaggedEffect => [effects],
        IfEffect => [then, else_],
        ConditionalEffect => [if_true, if_false],
    }
    if let Some(tagged) = effect.downcast_ref::<TaggedEffect>() {
        let mut shown = tagged.clone();
        shown.effect = Box::new(nested_view(&tagged.effect)?);
        return Some(Effect::new(shown));
    }
    if let Some(with_id) = effect.downcast_ref::<WithIdEffect>() {
        let mut shown = with_id.clone();
        shown.effect = Box::new(nested_view(&with_id.effect)?);
        return Some(Effect::new(shown));
    }
    None
}

fn permission(effect: &Effect) -> Option<&GrantPlayTaggedEffect> {
    effect.downcast_ref().or_else(|| {
        effect
            .downcast_ref::<WithIdEffect>()
            .and_then(|with_id| with_id.effect.downcast_ref())
    })
}

/// "You may cast noncreature spells from among those cards": the restriction
/// is checked on the proposed spell, while the text names a narrower pool.
fn restricted_cast_pools(effects: &[Effect]) -> Option<Vec<Effect>> {
    let mut view = Vec::with_capacity(effects.len() + 1);
    let mut pools: Vec<(TagKey, TagKey)> = Vec::new();
    for (index, effect) in effects.iter().enumerate() {
        if let Some(free) =
            effect.downcast_ref::<GrantTaggedSpellFreeCastUntilEndOfTurnEffect>()
            && let Some((_, pool)) = pools.iter().find(|(tag, _)| *tag == free.tag)
        {
            let mut free = free.clone();
            free.tag = pool.clone();
            view.push(Effect::new(free));
            continue;
        }
        let Some((grant, restriction)) =
            permission(effect).and_then(|grant| Some((grant, grant.spell_filter.as_ref()?)))
        else {
            view.push(effect.clone());
            continue;
        };
        let surface = grant.surface.as_ref().and_then(|surface| surface.object.as_ref());
        let names_pool = match surface {
            None => grant.surface.is_none() && grant.cast_pool_is_plural,
            Some(Surface::SpellsFromAmongThoseCards) => true,
            // A single typed spell already prints its own type here.
            Some(Surface::SpellsFromAmongThoseExiledCards) => grant.max_plays.is_none(),
            Some(Surface::SpellFromAmongCardsExiledWithSource { .. }) => true,
            Some(_) => false,
        };
        // One permission per card type states each type as its own slot.
        let shares_pool = effects
            .iter()
            .filter_map(permission)
            .filter(|other| other.tag == grant.tag)
            .count()
            > 1;
        if grant.allow_land || !names_pool || shares_pool {
            view.push(effect.clone());
            continue;
        }
        let pool = TagKey::from(format!("__sentence_helper_castable_view_{index}"));
        let mut filter = restriction.clone().in_zone(Zone::Exile);
        filter.tagged_constraints.insert(
            0,
            TaggedObjectConstraint {
                tag: grant.tag.clone(),
                relation: TaggedOpbjectRelation::IsTaggedObject,
            },
        );
        let mut shown = grant.clone();
        shown.tag = pool.clone();
        shown.spell_filter = None;
        shown.cast_pool_is_plural = matches!(surface, Some(Surface::SpellsFromAmongThoseCards));
        let shown = Effect::new(shown);
        view.push(Effect::new(
            TagMatchingObjectsEffect::new(filter, pool.clone()).in_zone(Zone::Exile),
        ));
        view.push(match effect.downcast_ref::<WithIdEffect>() {
            Some(with_id) => {
                let mut with_id = with_id.clone();
                with_id.effect = Box::new(shown);
                Effect::new(with_id)
            }
            None => shown,
        });
        pools.push((grant.tag.clone(), pool));
    }
    (!pools.is_empty()).then_some(view)
}

/// "Put a counter on each creature you control": the set is named first so
/// that all of its counters are placed together.
fn counters_on_named_set(effects: &[Effect]) -> Option<Vec<Effect>> {
    let mut view = Vec::with_capacity(effects.len());
    let mut index = 0;
    while index < effects.len() {
        if let Some(named) = effects[index].downcast_ref::<TagMatchingObjectsEffect>()
            && let Some(each) = effects
                .get(index + 1)
                .and_then(|next| next.downcast_ref::<ForEachObject>())
            && *named == TagMatchingObjectsEffect::new(each.filter.clone(), named.tag.clone())
            && matches!(each.effects.as_slice(), [put] if put
                .downcast_ref::<PutCountersEffect>()
                .is_some_and(|put| matches!(put.target.base(), ChooseSpec::Iterated)))
        {
            view.push(Effect::new(TaggedEffect {
                tag: named.tag.clone(),
                effect: Box::new(effects[index + 1].clone()),
                outcome_only: true,
                action: None,
            }));
            index += 2;
            continue;
        }
        view.push(effects[index].clone());
        index += 1;
    }
    (view.len() < effects.len()).then_some(view)
}

/// "Search ... for up to three cards and exile them": later references use
/// the cards as they exist in exile, which the text doesn't distinguish.
fn searched_cards_exiled(effects: &[Effect]) -> Option<Vec<Effect>> {
    let mut view: Option<Vec<Effect>> = None;
    for index in 1..effects.len() {
        let Some(choose) = effects[index - 1]
            .downcast_ref::<ChooseObjectsEffect>()
            .filter(|choose| choose.is_search)
        else {
            continue;
        };
        let Some(exiled) = effects[index]
            .downcast_ref::<TaggedEffect>()
            .filter(|tagged| !tagged.outcome_only)
        else {
            continue;
        };
        let Some(each) = exiled
            .effect
            .downcast_ref::<ForEachTaggedEffect>()
            .filter(|each| {
                each.tag == choose.tag
                    && matches!(each.effects.as_slice(), [moved] if moved
                        .downcast_ref::<MoveToZoneEffect>()
                        .is_some_and(|moved| moved.zone == Zone::Exile
                            && matches!(moved.target, ChooseSpec::Iterated)))
            })
        else {
            continue;
        };
        let (mut choose, mut each) = (choose.clone(), each.clone());
        choose.tag = exiled.tag.clone();
        each.tag = exiled.tag.clone();
        let view = view.get_or_insert_with(|| effects.to_vec());
        view[index - 1] = Effect::new(choose);
        view[index] = Effect::new(each);
    }
    view
}

/// "Any number of spells with total mana value 10 or less": the proposed
/// spells are checked again, which only restates the choice.
fn capped_cast_choice(effects: &[Effect]) -> Option<Vec<Effect>> {
    let mut view: Option<Vec<Effect>> = None;
    for index in 1..effects.len() {
        let Some(choose) = effects[index - 1].downcast_ref::<ChooseObjectsEffect>() else {
            continue;
        };
        let Some(each) = effects[index]
            .downcast_ref::<ForEachTaggedEffect>()
            .filter(|each| each.tag == choose.tag)
        else {
            continue;
        };
        let [cast] = each.effects.as_slice() else {
            continue;
        };
        let Some(cast) = cast.downcast_ref::<CastTaggedEffect>() else {
            continue;
        };
        let Some(required) = cast.required_spell.as_ref() else {
            continue;
        };
        let mut restated = required.clone();
        let cap = restated.target_set_aggregate_constraint.take();
        let mut chosen = choose.filter.clone();
        chosen.zone = None;
        chosen.tagged_constraints.clear();
        chosen.castable_face_match = false;
        chosen.set_prior_effect_action_surface(None);
        restated.set_prior_effect_action_surface(None);
        if cap.is_none()
            || cap.as_deref() != choose.aggregate_constraint.as_ref()
            || restated != chosen
        {
            continue;
        }
        let (mut choose, mut each, mut cast) = (choose.clone(), each.clone(), cast.clone());
        choose.filter.castable_face_match = false;
        cast.required_spell = None;
        each.effects = vec![Effect::new(cast)];
        let view = view.get_or_insert_with(|| effects.to_vec());
        view[index - 1] = Effect::new(choose);
        view[index] = Effect::new(each);
    }
    view
}

/// "You may cast a spell from among them" after a mill: the choice follows
/// the milled cards to any public zone (CR 701.17c), but the text speaks of
/// the graveyard they were put into.
fn milled_card_choice(effects: &[Effect]) -> Option<Vec<Effect>> {
    let mut view: Option<Vec<Effect>> = None;
    for index in 0..effects.len().saturating_sub(1) {
        let Some(choose) = effects[index]
            .downcast_ref::<ChooseObjectsEffect>()
            .filter(|choose| {
                choose.zone.is_none()
                    && choose.additional_zones.is_empty()
                    && choose.filter.zone.is_none()
                    && choose.filter.match_captured_public_destination
            })
        else {
            continue;
        };
        let casts_choice = effects[index + 1..].iter().any(|later| {
            structural_unwrap_render_wrappers(later)
                .downcast_ref::<CastTaggedEffect>()
                .is_some_and(|cast| cast.tag == choose.tag)
                || structural_unwrap_render_wrappers(later)
                    .downcast_ref::<ForEachTaggedEffect>()
                    .is_some_and(|each| {
                        each.tag == choose.tag
                            && matches!(each.effects.as_slice(), [cast]
                                if structural_unwrap_render_wrappers(cast)
                                    .downcast_ref::<CastTaggedEffect>()
                                    .is_some())
                    })
        });
        let milled = effects[..index].iter().any(|earlier| {
            earlier.downcast_ref::<TaggedEffect>().is_some_and(|tagged| {
                tagged.effect.downcast_ref::<MillEffect>().is_some()
                    && choose
                        .filter
                        .tagged_constraints
                        .iter()
                        .any(|constraint| constraint.tag == tagged.tag)
            })
        });
        if !casts_choice || !milled {
            continue;
        }
        let mut shown = choose.clone();
        shown.zone = Some(Zone::Graveyard);
        shown.filter.zone = Some(Zone::Graveyard);
        shown.filter.match_captured_public_destination = false;
        view.get_or_insert_with(|| effects.to_vec())[index] = Effect::new(shown);
    }
    view
}
