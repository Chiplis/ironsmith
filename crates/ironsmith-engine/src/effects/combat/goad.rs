//! Goad effect implementation.

use crate::effect::{EffectOutcome, Until};
use crate::effects::EffectExecutor;
use crate::effects::helpers::resolve_objects_for_effect;
use crate::effects::{ExecutionContext, ExecutionError};
use crate::filter::TaggedOpbjectRelation;
use crate::game_state::GameState;
use crate::tag::TagKey;
use crate::target::ChooseSpec;
use crate::zone::Zone;

/// Effect that goads creature(s).
#[derive(Debug, Clone, PartialEq)]
pub struct GoadEffect {
    /// Creature target specification.
    pub target: ChooseSpec,
    /// How long the goad designation lasts.
    pub duration: Until,
    /// The printed text spelled the requirement out ("attack each combat if
    /// able and attack a player other than you if able") rather than saying
    /// "goad". The requirements do not give the goaded designation.
    pub spelled_out_requirement: bool,
}

impl GoadEffect {
    /// Create a new goad effect.
    pub fn new(target: ChooseSpec) -> Self {
        Self::with_duration(target, Until::YourNextTurn)
    }

    /// Create a goad effect with an explicit duration.
    pub fn with_duration(target: ChooseSpec, duration: Until) -> Self {
        Self {
            target,
            duration,
            spelled_out_requirement: false,
        }
    }

    /// Impose attack requirements without goading creatures.
    pub fn spelled_out_requirement(mut self) -> Self {
        self.spelled_out_requirement = true;
        self
    }
}

crate::effect_defaults!(GoadEffect => GoadEffect;
    EffectStructure, CostCapability, PreparedActionCapability, ManaProductionCapability
);

impl crate::effects::TargetingCapability for GoadEffect {
    fn supports_additional_target_role(&self, spec: &ChooseSpec) -> bool { &self.target == spec }

    fn get_target_spec(&self) -> Option<&ChooseSpec> {
        Some(&self.target)
    }

    fn target_description(&self) -> &'static str {
        "creature to goad"
    }
}

impl crate::effects::EffectForecast for GoadEffect {
    fn result_action(&self) -> Option<crate::effect::PriorEffectAction> {
        (!self.spelled_out_requirement).then_some(crate::effect::PriorEffectAction::Goaded)
    }
}

impl EffectExecutor for GoadEffect {
    fn execute(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        restore_source_chosen_name_tags(game, ctx, &self.target);
        // CR 611.2c: this modifies combat rules, not characteristics.
        // A group requirement must include later arrivals and continue
        // to check control when attackers are declared.
        if self.spelled_out_requirement {
            use crate::effect::Restriction;
            let filters = match self.target.base() {
                ChooseSpec::All(filter) => vec![filter.clone()],
                _ => resolve_objects_for_effect(game, ctx, &self.target)?
                    .into_iter().map(crate::target::ObjectFilter::specific).collect(),
            };
            let restrictions = filters.into_iter().flat_map(|filter| [
                Restriction::must_attack(filter.clone()),
                Restriction::must_attack_player(filter, crate::target::PlayerFilter::NotYou),
            ]).collect();
            crate::effects::restrictions::ResolvedRestrictions::new(
                restrictions, self.duration.clone(),
            ).apply(game, ctx);
            return Ok(EffectOutcome::resolved());
        }
        let objects = resolve_objects_for_effect(game, ctx, &self.target)?;
        let mut count = 0_i32;
        let mut snapshots = Vec::new();
        for object_id in objects {
            let Some(object) = game.object(object_id) else {
                continue;
            };
            if object.zone != Zone::Battlefield || !game.current_is_creature(object_id) {
                continue;
            }
            if let Some(snapshot) = crate::snapshot::ObjectSnapshot::from_object_id(game, object_id)
            {
                snapshots.push(snapshot);
            }
            // "goaded for as long as they control it" (Vislor Turlough): a
            // predicate duration names this creature and the player who
            // controls it now (CR 611.2b).
            let duration = match &self.duration {
                Until::ForAsLongAs(predicate) => {
                    match crate::effects::continuous::materialize_duration_predicate(
                        predicate,
                        &crate::continuous::EffectTarget::Specific(object_id),
                        &None,
                        game,
                        ctx,
                    ) {
                        Some(predicate) => Until::ForAsLongAs(predicate),
                        None => continue,
                    }
                }
                other => other.clone(),
            };
            game.add_goad_effect(object_id, ctx.controller, duration, ctx.source);
            count += 1;
        }
        Ok(EffectOutcome::count(count)
            .with_action_objects(
                crate::effect::PriorEffectAction::Goaded,
                Some(ctx.controller),
                snapshots.clone(),
            )
            .with_affected_object_memory(snapshots))
    }
}

fn restore_source_chosen_name_tags(
    game: &GameState,
    ctx: &mut ExecutionContext,
    spec: &ChooseSpec,
) {
    let Some(chosen_names) = game
        .chosen_named_option(ctx.source)
        .map(crate::effects::player::split_chosen_card_names)
    else {
        return;
    };
    if chosen_names.is_empty() {
        return;
    }
    let Some(filter) = choose_spec_object_filter(spec) else {
        return;
    };
    let missing_chosen_name_tags = filter
        .tagged_constraints
        .iter()
        .filter(|constraint| {
            constraint.relation == TaggedOpbjectRelation::SameNameAsTagged
                && constraint.tag.as_str() == "__chosen_name__"
                && ctx.get_tagged_all(&constraint.tag).is_none()
        })
        .map(|constraint| constraint.tag.clone())
        .collect::<Vec<TagKey>>();

    if missing_chosen_name_tags.is_empty() {
        return;
    }

    let snapshots = chosen_names
        .into_iter()
        .map(|name| {
            crate::effects::player::synthetic_chosen_name_snapshot(ctx.source, ctx.controller, name)
        })
        .collect::<Vec<_>>();
    for tag in missing_chosen_name_tags {
        ctx.set_tagged_objects(tag, snapshots.clone());
    }
}

fn choose_spec_object_filter(spec: &ChooseSpec) -> Option<&crate::target::ObjectFilter> {
    match spec.base() {
        ChooseSpec::Object(filter) | ChooseSpec::All(filter) => Some(filter),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{CardBuilder, PowerToughness};
    use crate::decision::AutoPassDecisionMaker;
    use crate::filter::{TaggedObjectConstraint, TaggedOpbjectRelation};
    use crate::ids::{CardId, ObjectId, PlayerId};
    use crate::object::Object;
    use crate::snapshot::ObjectSnapshot;
    use crate::tag::TagKey;
    use crate::target::ObjectFilter;
    use crate::types::CardType;

    fn battlefield_creature(
        id: u32,
        name: &str,
        owner: PlayerId,
        power: i32,
        toughness: i32,
    ) -> Object {
        let card = CardBuilder::new(CardId::from_raw(id), name)
            .card_types(vec![CardType::Creature])
            .power_toughness(PowerToughness::fixed(power, toughness))
            .build();
        Object::from_card(
            ObjectId::from_raw(u64::from(id)),
            &card,
            owner,
            Zone::Battlefield,
        )
    }

    #[test]
    fn goad_all_with_same_name_as_tagged_name_choice() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let source = ObjectId::from_raw(100);
        let memnite = battlefield_creature(1, "Memnite", bob, 1, 1);
        let vanguard = battlefield_creature(2, "Elite Vanguard", bob, 2, 1);
        game.add_object(memnite);
        game.add_object(vanguard);

        let mut filter = ObjectFilter::creature();
        filter.zone = Some(Zone::Battlefield);
        filter.tagged_constraints.push(TaggedObjectConstraint {
            tag: TagKey::from("__chosen_name__"),
            relation: TaggedOpbjectRelation::SameNameAsTagged,
        });
        let effect = GoadEffect::new(ChooseSpec::All(filter));

        let mut dm = AutoPassDecisionMaker;
        let mut ctx = ExecutionContext::new(source, alice, &mut dm);
        ctx.set_tagged_objects(
            "__chosen_name__",
            vec![ObjectSnapshot::from(crate::snapshot::ObjectSnapshotFields {
                discard_characteristics_undefined: false, custom_statuses: Vec::new(), named_action_history:None,
        text_addition_sources: Vec::new(),
        entry_action_objects: Default::default(),
        cast_controlled_objects: None,
                has_casting_ability: false,
                queued_ability_slot: None,
                ability_origins: None,
        source_definition_metadata: None,
                stack_kind: None,
                chosen_subtype: None,
                chosen_card_type: None,
                numeric_choice_memory: None,
                secret_chosen_subtype: None,
                noted_life_total: None,
                saddled: None,
                chosen_object: None,
                object_id: source,
                stable_id: crate::ids::StableId::from(source),
                kind: crate::object::ObjectKind::Card,
                card: None,
                controller: alice,
                owner: alice,
                name: "Memnite".to_string(),
                first_printed_set_name: None,
                mana_cost: None,
                colors: crate::color::ColorSet::default(),
                supertypes: Vec::new(),
                card_types: Vec::new(),
                subtypes: Vec::new(),
                compiled_card_text: String::new(),
                ability_labels: Vec::new(),
                other_face: None,
                other_face_name: None,
                linked_face_layout: crate::card::LinkedFaceLayout::None,
                linked_face_mana_value: None,
                power: None,
                toughness: None,
                base_power: None,
                base_toughness: None,
                loyalty: None,
                defense: None,
                abilities: std::sync::Arc::new(Vec::new()),
                aura_attach_filter: None,
                copiable_values: crate::snapshot::CopiableValues::default(),
                revealed_cast_definition: None,
                x_value: None,
                stack_cast: None,
                cast_order_this_turn: None,
                mana_spent_to_cast: crate::player::ManaPool::default(),
                caster_mana_spent_to_cast: None,
                mana_spent_on_x: None,
                snow_mana_spent_to_cast: crate::player::ManaPool::default(),
                mana_sources_spent_to_cast: Vec::new(),
        paid_optional_cost_objects: Default::default(),
                optional_costs_paid: crate::cost::OptionalCostsPaid::default(),
        named_payment_outcomes:Vec::new(),
                counters: std::collections::BTreeMap::new(),
                is_token: false,
                tapped: false,
                attacking: false,
                blocking: false,
                attacking_alone: false,
                blocking_alone: false,
                blocked_status: None,
                goaded: None,
                suspected: None,
                ring_bearer: None,
                flipped: false,
                face_down: false,
                transform_count: 0,
                attached_to: None,
                attachments: Vec::new(),
                all_nonlegendary_creature_names: false,
                attachment_snapshots: Vec::new(),
                    related_exiled_cards: Default::default(),
                was_enchanted: false,
                is_monstrous: false,
                class_level: 1,
                case_solved: false,
                is_prepared: false,
                is_commander: false,
                zone: Zone::Command,
            })],
        );

        effect
            .execute(&mut game, &mut ctx)
            .expect("goad should resolve against matching chosen names");

        assert!(game.is_goaded(ObjectId::from_raw(1)));
        assert!(!game.is_goaded(ObjectId::from_raw(2)));
    }

    #[test]
    fn clear_goad_executor_respects_controller_filter_and_all_mode() {
        let mut game = GameState::new(vec!["Alice".into(), "Bob".into()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let own = ObjectId::from_raw(1);
        let other = ObjectId::from_raw(2);
        game.add_object(battlefield_creature(1, "Own", alice, 1, 1));
        game.add_object(battlefield_creature(2, "Other", bob, 1, 1));
        let source = ObjectId::from_raw(100);
        game.add_goad_effect(own, bob, Until::Forever, source);
        game.add_goad_effect(other, alice, Until::Forever, source);
        let mut filter = ObjectFilter::creature();
        filter.controller = Some(crate::filter::PlayerFilter::You);
        let mut dm = AutoPassDecisionMaker;
        let mut ctx = ExecutionContext::new(source, alice, &mut dm);
        ClearGoadEffect::new(ChooseSpec::All(filter))
            .execute(&mut game, &mut ctx)
            .unwrap();
        assert!(!game.is_goaded(own));
        assert!(game.is_goaded(other));
        game.add_goad_effect(own, bob, Until::Forever, source);
        assert!(game.is_goaded(own));
        ClearGoadEffect::all().execute(&mut game, &mut ctx).unwrap();
        assert!(!game.is_goaded(own));
        assert!(!game.is_goaded(other));
    }

    #[test]
    fn forever_goad_survives_the_goading_players_next_turn() {
        let mut game = GameState::new(vec!["Alice".to_string(), "Bob".to_string()], 20);
        let alice = PlayerId::from_index(0);
        let bob = PlayerId::from_index(1);
        let creature = battlefield_creature(1, "Memnite", bob, 1, 1);
        game.add_object(creature);

        let mut filter = ObjectFilter::creature();
        filter.zone = Some(Zone::Battlefield);
        let effect = GoadEffect::with_duration(ChooseSpec::All(filter), Until::Forever);

        let mut dm = AutoPassDecisionMaker;
        let mut ctx = ExecutionContext::new(ObjectId::from_raw(100), alice, &mut dm);
        effect
            .execute(&mut game, &mut ctx)
            .expect("goad should resolve");

        assert_eq!(game.effect_store.goad_effects.len(), 1);
        assert_eq!(game.effect_store.goad_effects[0].duration, Until::Forever);
        game.next_turn();
        game.next_turn();
        assert!(
            game.is_goaded(ObjectId::from_raw(1)),
            "a rest-of-game goad designation must not expire on the goading player's next turn"
        );
    }
}

pub use ironsmith_core::ClearGoadEffect;

crate::effect_defaults!(ClearGoadEffect => ClearGoadEffect;
    EffectStructure, CostCapability, PreparedActionCapability, ManaProductionCapability, EffectForecast
);

impl crate::effects::TargetingCapability for ClearGoadEffect {
    fn get_target_spec(&self) -> Option<&ChooseSpec> {
        self.target.as_ref()
    }
}

impl EffectExecutor for ClearGoadEffect {
    fn execute(
        &self,
        game: &mut GameState,
        ctx: &mut ExecutionContext,
    ) -> Result<EffectOutcome, ExecutionError> {
        let objects = if let Some(target) = &self.target {
            resolve_objects_for_effect(game, ctx, target)?
        } else {
            game.battlefield.to_vec()
        };
        let mut count = 0;
        for id in objects {
            if game
                .object(id)
                .is_some_and(|object| object.zone == Zone::Battlefield)
                && game.current_is_creature(id)
            {
                game.clear_goad(id);
                count += 1;
            }
        }
        Ok(EffectOutcome::count(count))
    }
}
