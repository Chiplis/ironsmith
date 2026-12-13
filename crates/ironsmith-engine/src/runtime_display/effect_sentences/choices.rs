//! Bind the current decision to its instruction, including repeated instructions.
//! Match quotes by authored position, but number only interactive choices.
use super::{candidate_lines, find_word, looks_like_compiled_structure, split_sentences};
use crate::decisions::context::{ChoiceStep, DecisionContext};
use crate::effect::Effect;
use crate::effects::{
    ChooseObjectsEffect, ChoosePlayerEffect, DiscardEffect, EffectKind, ExecutionContext,
    RevealTaggedEffect,
};
use crate::game_state::GameState;
use crate::ids::ObjectId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Objects,
    Offer,
    Number,
    Options,
}

#[derive(Clone, Debug)]
pub(crate) struct ActiveChoice {
    source: ObjectId,
    kind: Kind,
    step: ChoiceStep,
}

impl ActiveChoice {
    pub(crate) fn annotate(&self, ctx: &mut DecisionContext) {
        if ctx.source() != Some(self.source) {
            return;
        }
        let hints = match (self.kind, ctx) {
            (Kind::Objects, DecisionContext::SelectObjects(c)) => &mut c.ui_hints,
            (Kind::Offer, DecisionContext::Boolean(c)) => &mut c.ui_hints,
            (Kind::Number, DecisionContext::Number(c)) => &mut c.ui_hints,
            (Kind::Options, DecisionContext::SelectOptions(c)) => &mut c.ui_hints,
            _ => return,
        };
        hints.choice_step.get_or_insert_with(|| self.step.clone());
    }
}

fn unwrapped(mut effect: &Effect) -> &Effect {
    while let Some(child) = effect.0.transparent_child_effect() {
        effect = child;
    }
    effect
}

// Some instructions put different picks in different places in ONE sentence.
// Each deferred move names its own earlier selection, even when the moves
// happen in a different order. Require the destination in the compiled wording
// too, so an opponent's hand or library is never presented as the chooser's.
fn destination(effects: &[Effect], index: usize, lines: &[String]) -> Option<String> {
    use crate::effects::MoveToZoneEffect;
    use crate::target::{ChooseSpec, PlayerFilter};
    use crate::zone::Zone;
    let choice = unwrapped(&effects[index]).downcast_ref::<ChooseObjectsEffect>()?;
    if choice.chooser != PlayerFilter::You {
        return None;
    }
    for effect in effects[index + 1..].iter().map(unwrapped) {
        if effect
            .downcast_ref::<ChooseObjectsEffect>()
            .is_some_and(|other| other.tag == choice.tag)
        {
            break;
        }
        let Some(movement) = effect.downcast_ref::<MoveToZoneEffect>() else {
            continue;
        };
        if !matches!(movement.target.base(), ChooseSpec::Tagged(tag) if *tag == choice.tag) {
            continue;
        }
        let (phrase, label) = match movement.zone {
            Zone::Hand => ("into your hand", "Put into your hand"),
            Zone::Library if movement.to_top => {
                ("top of your library", "Put on top of your library")
            }
            Zone::Library => (
                "bottom of your library",
                "Put on the bottom of your library",
            ),
            Zone::Graveyard => ("into your graveyard", "Put into your graveyard"),
            _ => return None,
        };
        return lines
            .iter()
            .any(|line| {
                !looks_like_compiled_structure(line)
                    && split_sentences(line).iter().any(|sentence| {
                        let lower = sentence.to_ascii_lowercase();
                        find_word(&lower, "put").is_some() && lower.contains(phrase)
                    })
            })
            .then(|| label.to_owned());
    }
    None
}

// An action word comes from the executor and its own tagged consumer. A
// reveal of some other collection must not label this choice.
fn instruction(effects: &[Effect], index: usize) -> Option<(Kind, &'static str)> {
    let effect = unwrapped(effects.get(index)?);
    match effect.0.effect_kind() {
        EffectKind::ChooseObjectsEffect => {
            let choice = effect.downcast_ref::<ChooseObjectsEffect>()?;
            if choice.count.is_random() || choice.filter.source {
                return None;
            }
            let verb = if choice.is_search {
                "search"
            } else if effects
                .get(index + 1)
                .map(unwrapped)
                .and_then(Effect::downcast_ref::<RevealTaggedEffect>)
                .is_some_and(|reveal| reveal.tag == choice.tag)
            {
                "reveal"
            } else {
                "choose"
            };
            Some((Kind::Objects, verb))
        }
        EffectKind::MayEffect => Some((Kind::Offer, "may")),
        EffectKind::ChooseNumberEffect => Some((Kind::Number, "number")),
        EffectKind::DiscardEffect if !effect.downcast_ref::<DiscardEffect>()?.random => {
            Some((Kind::Objects, "discard"))
        }
        EffectKind::SacrificeEffect => Some((Kind::Objects, "sacrifice")),
        EffectKind::ChooseColorEffect => Some((Kind::Options, "color")),
        EffectKind::ChooseCreatureTypeEffect => Some((Kind::Options, "creature type")),
        EffectKind::ChooseCardTypeEffect => Some((Kind::Options, "card type")),
        EffectKind::ChooseLandTypeEffect => Some((Kind::Options, "land type")),
        EffectKind::ChoosePlayerEffect if !effect.downcast_ref::<ChoosePlayerEffect>()?.random => {
            Some((Kind::Options, "player"))
        }
        _ => None,
    }
}

/// Work backwards through a sequence of disjoint picks. A later pick has
/// the same candidates as its predecessor minus that predecessor's answer.
/// Stop at the live choice: its filter already excludes the actual answers
/// from earlier steps. Never guess which objects the player will pick.
fn automatic_pick(
    game: &GameState,
    ctx: &ExecutionContext,
    effects: &[Effect],
    active: usize,
    index: usize,
) -> bool {
    use crate::effects::composition::choose_objects_runtime::known_choice_size;
    use crate::filter::TaggedOpbjectRelation;

    let pick = |i: usize| unwrapped(&effects[i]).downcast_ref::<ChooseObjectsEffect>();
    let Some(choice) = pick(index) else {
        return false;
    };
    if choice.is_search
        || choice.count.dynamic_x
        || choice.count_value.is_some()
        || choice.aggregate_constraint.is_some()
        || choice.top_only
        || choice.bottom_only
        || !choice.additional_zones.is_empty()
    {
        return false;
    }
    let mut base = choice;
    let mut taken = 0usize;
    for i in (active..index).rev() {
        let Some(previous) = pick(i) else {
            return false;
        };
        if previous.filter.clone().not_tagged(previous.tag.clone()) != base.filter
            || previous.zone != base.zone
            || previous.chooser != base.chooser
        {
            break;
        }
        if previous.is_search
            || previous.count.dynamic_x
            || previous.count_value.is_some()
            || previous.count.max != Some(previous.count.min)
            || previous.aggregate_constraint.is_some()
            || previous.top_only
            || previous.bottom_only
            || !previous.additional_zones.is_empty()
        {
            return false;
        }
        taken = taken.saturating_add(previous.count.min);
        base = previous;
    }

    // Only project a future hidden-zone choice over an already viewed pool.
    // Unbound tags can be populated by an intervening action.
    let constraints = &base.filter.tagged_constraints;
    if constraints
        .iter()
        .any(|c| ctx.get_tagged_all(c.tag.as_str()).is_none())
    {
        return false;
    }
    if index > active
        && base
            .filter
            .zone
            .or(base.zone)
            .is_none_or(|zone| zone.is_hidden())
        && !constraints
            .iter()
            .any(|c| c.relation == TaggedOpbjectRelation::IsTaggedObject)
    {
        return false;
    }
    let Some(size) = known_choice_size(base, game, ctx) else {
        return false;
    };
    let remaining = size.saturating_sub(taken);
    remaining == 0
        || choice.count.max == Some(0)
        || (remaining == 1 && choice.count.min > 0 && game.auto_choose_single_object_decisions())
}

// A trigger may have no ability index, and its source can change or leave
// play before it resolves. Prefer the ability captured with the stack entry.
fn captured_line(ctx: &ExecutionContext) -> Option<String> {
    let snapshot = ctx.source_snapshot.as_ref()?;
    let index = if let Some(identity) = ctx.trigger_identity {
        snapshot.abilities.iter().position(|ability| {
            matches!(&ability.kind, crate::ability::AbilityKind::Triggered(trigger)
                if crate::triggers::compute_trigger_identity(trigger) == identity)
        })?
    } else {
        ctx.ability_index?
    };
    if let Some(origin) = snapshot
        .ability_origins
        .as_ref()
        .and_then(|origins| origins.get(index))
    {
        let crate::continuous::AbilityOrigin::Printed(printed) = origin else {
            return None;
        };
        return snapshot
            .ability_labels
            .get(*printed)
            .filter(|label| !label.trim().is_empty())
            .cloned();
    }
    crate::runtime_display::aligned_ability_label(
        &snapshot.ability_labels,
        &snapshot.compiled_card_text,
        snapshot.abilities.len(),
        index,
    )
}

pub(crate) fn active_choice(
    game: &GameState,
    ctx: &ExecutionContext,
    effects: &[Effect],
    index: usize,
    mode: Option<&str>,
) -> Option<ActiveChoice> {
    let (kind, word) = instruction(effects, index)?;
    let mut current = 0;
    let mut total = 0;
    let mut occurrence = 0;
    let mut matching = 0;
    for i in 0..effects.len() {
        if let Some((_, other)) = instruction(effects, i) {
            if i == index || !automatic_pick(game, ctx, effects, index, i) {
                total += 1;
                if i <= index {
                    current += 1;
                }
            }
            if other == word {
                matching += 1;
                if i <= index {
                    occurrence += 1;
                }
            }
        }
    }
    // A standalone yes/no offer already has a dedicated formatter which
    // preserves its follow-up sentences and specific payment details.
    if total == 1 && kind == Kind::Offer {
        return None;
    }
    let lines = match mode
        .or_else(|| game.resolving_mode_context(ctx.source))
        .map(str::to_owned)
        .or_else(|| captured_line(ctx))
    {
        Some(label) => vec![label],
        None => candidate_lines(
            game,
            ctx.source,
            ctx.source_snapshot.as_ref(),
            ctx.ability_index,
        ),
    };
    let mut clauses = Vec::new();
    for line in &lines {
        if looks_like_compiled_structure(line) {
            continue;
        }
        for sentence in split_sentences(line) {
            for clause in sentence.split(", then ") {
                let lower = clause.to_ascii_lowercase();
                if find_word(&lower, word).is_none() {
                    continue;
                }
                if matches!(kind, Kind::Options | Kind::Number)
                    && find_word(&lower, "choose").is_none()
                {
                    continue;
                }
                if word == "choose"
                    && [
                        "a color",
                        "a number",
                        "a creature type",
                        "a card type",
                        "a basic land type",
                        "a player",
                        "an opponent",
                        "one —",
                    ]
                    .iter()
                    .any(|noun| lower.contains(&format!("choose {noun}")))
                {
                    continue;
                }
                clauses.push(clause.trim().to_owned());
            }
        }
    }
    // Never reuse the first sentence when the printed and executable
    // occurrences disagree. The live prompt still has the exact bounds.
    let text = if clauses.len() == matching {
        Some(clauses.swap_remove(occurrence - 1))
    } else if word == "choose" {
        destination(effects, index, &lines)
    } else {
        None
    };
    if text.is_none() && total == 1 {
        return None;
    }
    Some(ActiveChoice {
        source: ctx.source,
        kind,
        step: ChoiceStep {
            current,
            total,
            text,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::CardDefinitionBuilder;
    use crate::decisions::context::SelectObjectsContext;
    use crate::effect::ChoiceCount;
    use crate::filter::{ObjectFilter, PlayerFilter};
    use crate::ids::{CardId, PlayerId};
    use crate::types::{CardType, Subtype};
    use crate::zone::Zone;

    fn source(game: &mut GameState, text: &str) -> ObjectId {
        let mut definition = CardDefinitionBuilder::new(CardId::new(), "Choice source")
            .card_types(vec![CardType::Creature])
            .build();
        definition.canonical_text = text.to_owned();
        game.create_object_from_definition(&definition, PlayerId::from_index(0), Zone::Battlefield)
    }

    fn choose(filter: ObjectFilter, tag: &str) -> Effect {
        Effect::new(
            ChooseObjectsEffect::new(
                filter,
                ChoiceCount::up_to(1),
                PlayerFilter::You,
                tag.to_string(),
            )
            .in_zone(Zone::Library),
        )
    }

    #[derive(Default)]
    struct Capture(Vec<(String, ChoiceStep)>);
    impl crate::decision::DecisionMaker for Capture {
        fn decide_objects(&mut self, _: &GameState, ctx: &SelectObjectsContext) -> Vec<ObjectId> {
            self.0.push((
                ctx.description.clone(),
                ctx.ui_hints.choice_step.clone().unwrap(),
            ));
            Vec::new()
        }
    }

    #[test]
    fn compiled_reveal_choice_keeps_both_alternatives_and_destination() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let player = PlayerId::from_index(0);
        let text = "You may reveal a Dwarf card or Equipment card from among them and put it into your hand.";
        let id = source(
            &mut game,
            &format!(
                "Flying\nLook at the top four cards of your library. {text} Put the rest on the bottom of your library."
            ),
        );
        let card = crate::card::CardBuilder::new(CardId::new(), "Candidate")
            .card_types(vec![CardType::Creature])
            .subtypes(vec![Subtype::Dwarf])
            .build();
        game.create_object_from_card(&card, player, Zone::Library);
        let mut filter = ObjectFilter::default();
        filter.any_of = vec![
            ObjectFilter::default().with_subtype(Subtype::Dwarf),
            ObjectFilter::default().with_subtype(Subtype::Equipment),
        ];
        let program = crate::resolution::ResolutionProgram::from_effects(vec![
            choose(filter, "selected"),
            Effect::new(RevealTaggedEffect::new("selected")),
        ]);
        let mut dm = Capture::default();
        let mut ctx = ExecutionContext::new(id, player, &mut dm);
        crate::game_loop::execute_resolution_program(
            &mut game,
            &mut ctx,
            player,
            id,
            &program,
            None,
            &[],
        )
        .unwrap();
        assert_eq!(
            dm.0,
            vec![(
                "Choose up to 1 Dwarf card or Equipment card".into(),
                ChoiceStep {
                    current: 1,
                    total: 1,
                    text: Some(text.into())
                }
            )]
        );
        assert!(game.resolving_choice().is_none());
    }

    #[test]
    fn skipped_choice_and_intervening_actions_do_not_shift_repeated_prompts() {
        let mut game = crate::tests::test_helpers::setup_two_player_game();
        let player = PlayerId::from_index(0);
        let id = source(
            &mut game,
            "Choose a land card. Choose a card to keep. You gain 1 life. Choose a card to exile.",
        );
        let card = crate::card::CardBuilder::new(CardId::new(), "Candidate")
            .card_types(vec![CardType::Creature])
            .build();
        game.create_object_from_card(&card, player, Zone::Library);
        let effects = vec![
            choose(ObjectFilter::land(), "land"),
            choose(ObjectFilter::default(), "kept"),
            Effect::gain_life(1),
            choose(ObjectFilter::default(), "exiled_card"),
        ];
        let mut dm = Capture::default();
        let mut ctx = ExecutionContext::new(id, player, &mut dm);
        crate::effects::execute_effect(
            &mut game,
            &Effect::new(crate::effects::SequenceEffect::new(effects)),
            &mut ctx,
        )
        .unwrap();
        assert_eq!(
            dm.0.iter()
                .map(|(_, step)| (step.current, step.total, step.text.as_deref()))
                .collect::<Vec<_>>(),
            vec![
                (1, 2, Some("Choose a card to keep.")),
                (2, 2, Some("Choose a card to exile."))
            ]
        );
        assert!(game.resolving_choice().is_none());
    }

    #[test]
    fn ambiguous_or_structural_quotes_fall_back_to_the_live_prompt() {
        for text in [
            "Choose a land. Choose a creature.",
            "Choose TagKey(hidden).",
        ] {
            let mut game = crate::tests::test_helpers::setup_two_player_game();
            let id = source(&mut game, text);
            let ctx = ExecutionContext::new_default(id, PlayerId::from_index(0));
            let effects = [choose(ObjectFilter::default(), "chosen")];
            assert!(active_choice(&game, &ctx, &effects, 0, None).is_none());
        }
    }
}
