{

fn describe_retained_snapshot_count(tag: &TagKey, filter: &ObjectFilter) -> String {
if filter.zone == Some(Zone::Hand)
            && filter.controller.is_none()
            && (tag.as_str().starts_with("searched")
                || tag.as_str().starts_with("exiled")
                || crate::cards::is_sentence_helper_tag(tag.as_str(), "exiled"))
        {
            match &filter.owner {
                Some(PlayerFilter::You) => "card exiled from your hand this way".to_string(),
                Some(PlayerFilter::NotYou) => {
                    "card exiled from your opponent's hand this way".to_string()
                }
                Some(PlayerFilter::Specific(_))
                | Some(PlayerFilter::Target(_))
                | Some(PlayerFilter::IteratedPlayer)
                | Some(PlayerFilter::ControllerOf(_)) => {
                    "card exiled from their hand this way".to_string()
                }
                Some(owner) => format!(
                    "card exiled from {} hand this way",
                    describe_possessive_player_filter(owner)
                ),
                None => "card exiled from hand this way".to_string(),
            }
        } else {
            describe_for_each_count_filter(&filter)
        }
}

    if let Some(trigger) = effect.downcast_ref::<crate::effects::TriggerAbilitiesByClassEffect>() {
        return format!("Trigger {}{} {} triggered {} of {}{}{}",if trigger.minimum==0 {"up to "} else {""}, trigger.maximum,trigger.class,if trigger.maximum==1 { "ability" } else { "abilities" },trigger.source_selector.as_ref().map(describe_choose_spec).unwrap_or_else(||describe_for_each_filter(&trigger.sources)),trigger.action_name.as_ref().map(|name|format!(" as the {name} action")).unwrap_or_default(),trigger.chooser.as_ref().map(|chooser|format!(", chosen by {}",describe_player_filter(chooser))).unwrap_or_default());
    }
    if let Some(activate) = effect.downcast_ref::<crate::effects::ActivateAbilityWithoutCostsEffect>() {
        if let Some(designation) = &activate.designation {
            let action = activate.invocation_action.as_ref().map(|action| format!(" during {action} actions")).unwrap_or_default();
            return format!("Activate an activated ability with designation {designation} of {} without paying its costs{action}", describe_choose_spec(&activate.source));
        }
        return format!("Activate one of {} activated abilities without paying its cost", if matches!(activate.source.base(), crate::target::ChooseSpec::Source) { "this permanent's" } else { "that permanent's" });
    }
    if let Some(change) = effect.downcast_ref::<crate::effects::ChangeTextEffect>() {
        use ironsmith_core::TextChangeSelection;
        let replacement = match &change.selection {
            TextChangeSelection::Color => "one color word with another".to_string(),
            TextChangeSelection::BasicLand => "one basic land type with another".to_string(),
            TextChangeSelection::ColorOrBasicLand => "one color word with another or one basic land type with another".to_string(),
            TextChangeSelection::Creature { .. } => "one creature type with another".to_string(),
            TextChangeSelection::CreatureTo(subtype) => format!("one creature type with {subtype}"),
        };
        let duration = if change.duration == Until::Forever { String::new() }
            else { format!(" {}", describe_until(&change.duration)) };
        let mut text = format!("Change the text of {} by replacing all instances of {replacement}{duration}",
            describe_choose_spec(&change.target));
        if let TextChangeSelection::Creature { excluded_new } = &change.selection {
            if !excluded_new.is_empty() {
                text.push_str(&format!(". The new creature type can't be {}",
                    excluded_new.iter().map(ToString::to_string).collect::<Vec<_>>().join(" or ")));
            }
        }
        return text;
    }
    if let Some(payments) = effect.downcast_ref::<crate::effects::CollectManaPaymentsEffect>() {
        let body = payments.effects.iter().map(describe_effect).collect::<Vec<_>>().join(". ");
        let body = body.trim_end_matches('.');
        const WHERE_X: &str = ", where X is the total amount of mana paid this way";
        // "Each player searches their library for up to X basic land cards,
        // where X is ..., puts them onto the battlefield tapped, then
        // shuffles." (Collective Voyage): the definition follows the clause
        // that introduces X when later comma clauses continue the sentence.
        if !body.contains(". ")
            && let Some(split) = body.find(", ")
            && body[..split].split(' ').any(|word| word == "X")
        {
            return format!(
                "Starting with you, each player may pay any amount of mana. {}{}{}",
                &body[..split],
                WHERE_X,
                &body[split..]
            );
        }
        return format!(
            "Starting with you, each player may pay any amount of mana. {}{}",
            body, WHERE_X
        );
    }
    if let Some(bind) = effect.downcast_ref::<crate::effects::BindXValueEffect>() {
        let render_body =
            || bind.effects.iter().map(describe_effect).collect::<Vec<_>>().join(". ");
        // "add an amount of {C} equal to the amount of mana that player lost
        // this way" (Pygmy Hippo): when the bound X is used exactly once, the
        // definition reads in place.
        let value_text = describe_value(&bind.value);
        let (body, uses) = with_bound_x(value_text.clone(), false, render_body);
        if uses == 1 && !value_text.is_empty() && !matches!(bind.value, Value::X) {
            let (inlined, _) = with_bound_x(value_text, true, render_body);
            return inlined.trim_end_matches('.').to_string();
        }
        return format!(
            "{}, where X is {}",
            body.trim_end_matches('.'),
            describe_value(&bind.value)
        );
    }
    if let Some(grant) = effect.downcast_ref::<
        crate::effects::GrantRepeatableManaPaymentActionUntilEndOfTurnEffect,
    >() && grant.player == PlayerFilter::You
        && let [effect] = grant.effects.as_slice()
        && let Some(prevention) = effect.downcast_ref::<crate::effects::PreventDamageEffect>()
        && prevention.amount.unhinted() == &Value::Fixed(1)
        && matches!(prevention.target.unhinted(), ChooseSpec::AnyTarget)
        && prevention.duration == Until::EndOfTurn
        && prevention.damage_filter == crate::prevention::DamageFilter::default()
        && prevention.follow_up_effects.is_empty()
        && !prevention.source_of_your_choice
        && !prevention.protect_you_and_permanents_you_control
        && !prevention.protect_all
    {
        return format!(
            "Until end of turn, you may pay {} any time you could cast an instant. If you do, prevent the next 1 damage that would be dealt to that permanent or player this turn",
            grant.cost.to_oracle()
        );
    }
    if let Some(cant) = effect.downcast_ref::<crate::effects::CantEffect>()
        && let Some(text) = describe_untap_restriction_oracle(cant)
    {
        return text;
    }
    if effect
        .downcast_ref::<crate::effects::TagTriggeringSourceEffect>()
        .is_some_and(|tag| is_implicit_reference_tag(tag.tag.as_str()))
    {
        return String::new();
    }
    if let Some(sequence) = effect.downcast_ref::<crate::effects::SequenceEffect>() {
        if let Some(text) = describe_battlefield_assimilate_sequence(&sequence.effects) {
            return text;
        }
        if let Some(text) =
            effect_lists::describe_target_returns_with_shared_entry_rider(&sequence.effects)
        {
            return text;
        }
        if let Some(text) = effect_lists::describe_face_down_pile_then_manifest(&sequence.effects) {
            return text;
        }
        if let Some(text) = effect_lists::describe_choose_one_counter_then_followups(sequence) {
            return text;
        }
        // "They choose a creature they control, then you choose a creature
        // you control" (Tunnel of Love): consecutive choices by different
        // players name each chooser, and a chooser's own controlled objects
        // read "they control".
        if sequence.surface == ironsmith_core::SequenceSurface::CommaThen
            && let [first, second] = sequence.effects.as_slice()
            && let Some(first) = first.downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(second) = second.downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && first.chooser != PlayerFilter::You
            && second.chooser == PlayerFilter::You
            && first.filter.controller.as_ref() == Some(&first.chooser)
            && !first.is_search
            && !second.is_search
            && !first.reveal
            && !second.reveal
        {
            let described = describe_player_filter(&first.chooser);
            let own = format!(" {described} controls");
            let first_selection = describe_choose_selection(first).replace(&own, " they control");
            // A player just chosen by the previous instruction is the
            // pronoun antecedent ("Choose an opponent. They choose ...").
            let chooser = if matches!(first.chooser, PlayerFilter::TaggedPlayer(_)) {
                "they".to_string()
            } else {
                described
            };
            return format!(
                "{} {} {first_selection}, then you choose {}",
                capitalize_first(&chooser),
                player_verb(&chooser, "choose", "chooses"),
                describe_choose_selection(second)
            );
        }
        if let Some(text) = effect_lists::describe_you_put_found_card_and_lose_its_mana_value(sequence) {
            return text;
        }
        if let Some(text) = effect_lists::describe_source_power_toughness_from_target_exchange(sequence) {
            return text;
        }
        if let Some(text) = describe_counter_duration_goad_attack_block_sequence(sequence) {
            return text;
        }
        // "target opponent exiles a nontoken creature they control, then they
        // exile a nonland card from their graveyard" (Azula, Cunning Usurper):
        // the targeted player picks and exiles each card.
        if let [target_effect, first_choice, first_exile, second_choice, second_exile] =
            sequence.effects.as_slice()
            && let Some(target_only) =
                target_effect.downcast_ref::<crate::effects::TargetOnlyEffect>()
            && target_only.chooser.is_none()
            && matches!(
                &target_only.target,
                ChooseSpec::Target(inner) if matches!(inner.as_ref(), ChooseSpec::Player(PlayerFilter::Opponent))
            )
            && let Some(first) = first_choice.downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(second) = second_choice.downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && first.count.is_single()
            && second.count.is_single()
            && !first.is_search
            && !second.is_search
            && matches!(&first.chooser, PlayerFilter::Target(inner) if **inner == PlayerFilter::Opponent)
            && matches!(&second.chooser, PlayerFilter::AliasedTarget(inner) if **inner == PlayerFilter::Opponent)
            && first.filter.zone == Some(Zone::Battlefield)
            && matches!(&first.filter.controller, Some(PlayerFilter::AliasedTarget(inner)) if **inner == PlayerFilter::Opponent)
            && second.filter.zone == Some(Zone::Graveyard)
            && matches!(&second.filter.owner, Some(PlayerFilter::AliasedTarget(inner)) if **inner == PlayerFilter::Opponent)
            && let Some(first_exile) = unwrap_basic_tag_wrappers(first_exile)
                .downcast_ref::<crate::effects::ExileEffect>()
            && let Some(second_exile) = unwrap_basic_tag_wrappers(second_exile)
                .downcast_ref::<crate::effects::ExileEffect>()
            && matches!(&first_exile.spec, ChooseSpec::Tagged(tag) if *tag == first.tag)
            && matches!(&second_exile.spec, ChooseSpec::Tagged(tag) if *tag == second.tag)
            && !first_exile.face_down
            && !second_exile.face_down
        {
            let mut creature = first.filter.clone();
            creature.zone = None;
            creature.controller = None;
            let mut card = second.filter.clone();
            card.zone = None;
            card.owner = None;
            let creature = creature.description();
            let card = card.description();
            return format!(
                "target opponent exiles {} they control, then they exile {} from their graveyard",
                with_indefinite_article(strip_leading_article(&creature)),
                with_indefinite_article(strip_leading_article(&card))
            );
        }
        // "reselect the targets at random for the spell and the copy. The new
        // targets can't be you or a permanent you control." (Chef's Kiss)
        if let [spell_effect, copy_effect] = sequence.effects.as_slice()
            && let Some(spell) =
                spell_effect.downcast_ref::<crate::effects::RetargetStackObjectEffect>()
            && let Some(copy) =
                copy_effect.downcast_ref::<crate::effects::RetargetStackObjectEffect>()
            && spell.random_targets
            && copy.random_targets
            && !spell.require_change
            && !copy.require_change
            && matches!(spell.mode, crate::effects::RetargetMode::All)
            && matches!(copy.mode, crate::effects::RetargetMode::All)
            && spell.chooser == copy.chooser
            && spell.new_target_restriction == copy.new_target_restriction
            && matches!(&copy.target, ChooseSpec::Tagged(tag) if tag.as_str() == "__copied_stack_object__")
            && matches!(&spell.target, ChooseSpec::Tagged(tag) if tag.as_str() != "__copied_stack_object__")
        {
            let restriction = match &spell.new_target_restriction {
                None => Some(String::new()),
                Some(crate::effects::NewTargetRestriction::PlayerOrObject { player, object })
                    if *player == PlayerFilter::NotYou
                        && object.controller == Some(PlayerFilter::NotYou) =>
                {
                    Some(". The new targets can't be you or a permanent you control".to_string())
                }
                Some(_) => None,
            };
            if let Some(restriction) = restriction {
                return format!(
                    "Reselect the targets at random for the spell and the copy{restriction}"
                );
            }
        }
        // "Put any number of those permanent cards onto the battlefield, then
        // put the rest of the revealed cards on the bottom of your library in
        // a random order." (Aurora Awakener): an any-number pick out of the
        // consulted matches, each put onto the battlefield.
        if let [choose_effect, for_each_effect, remainder_effect] = sequence.effects.as_slice()
            && let Some(choose) =
                choose_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && choose.chooser == PlayerFilter::You
            && choose.count.min == 0
            && choose.count.max.is_none()
            && !choose.count.dynamic_x
            && !choose.count.random
            && choose.count_value.is_none()
            && !choose.is_search
            && let [constraint] = choose.filter.tagged_constraints.as_slice()
            && constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
            && constraint.tag.as_str().contains("consult_match")
            && let Some(for_each) =
                for_each_effect.downcast_ref::<crate::effects::ForEachTaggedEffect>()
            && for_each.tag == choose.tag
            && let [move_effect] = for_each.effects.as_slice()
            && let Some(move_to_zone) =
                move_effect.downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
            && move_to_zone.zone == Zone::Battlefield
            && matches!(move_to_zone.target, ChooseSpec::Iterated)
            && !move_to_zone.enters_tapped
            && !move_to_zone.enters_attacking
            && move_to_zone.enters_with_counters.is_empty()
            && remainder_effect
                .downcast_ref::<crate::effects::PutTaggedRemainderOnLibraryBottomEffect>()
                .is_some()
        {
            let mut plain = choose.filter.clone();
            plain.zone = None;
            plain.tagged_constraints.clear();
            if plain == ObjectFilter::default() {
                let remainder = describe_effect(remainder_effect);
                let remainder = remainder.trim().trim_end_matches('.');
                return format!(
                    "Put any number of those cards onto the battlefield, then {}",
                    lowercase_first(remainder)
                );
            }
        }
        // "draw a card, then discard a card and put a plan counter on this
        // enchantment" (Rewrite History): the single authored ", then" is the
        // loot boundary; the trailing action joins the discard with "and".
        if sequence.surface == ironsmith_core::SequenceSurface::CommaThen
            && let [draw, discard, trailing] = sequence.effects.as_slice()
            && draw.downcast_ref::<crate::effects::DrawCardsEffect>().is_some()
            && discard.downcast_ref::<crate::effects::DiscardEffect>().is_some()
            && trailing.downcast_ref::<crate::effects::DrawCardsEffect>().is_none()
            && trailing.downcast_ref::<crate::effects::DiscardEffect>().is_none()
        {
            let loot = describe_effect_list(&sequence.effects[..2]);
            let loot = loot.trim().trim_end_matches('.');
            let tail = describe_effect(trailing);
            let tail = lowercase_first(tail.trim().trim_end_matches('.'));
            if loot.contains(", then discard")
                && !loot.contains(". ")
                && !tail.is_empty()
                && !tail.contains(". ")
            {
                return format!("{loot} and {tail}");
            }
        }
        // "Liquid Fire deals X damage to target creature and 5 minus X damage
        // to that creature's controller, where X is the chosen number": the
        // announced X chosen while casting carries its authored where-X
        // definition, which belongs after the whole coordinated sentence.
        if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
            && let Some(first) = sequence.effects.first()
            && let Some(tagged) = first.downcast_ref::<crate::effects::TaggedEffect>()
            && let Some(damage) = tagged.effect.downcast_ref::<crate::effects::DealDamageEffect>()
            && matches!(damage.amount.unhinted(), Value::X)
            && damage.amount.has_surface_hint(ValueSurfaceHint::WhereXIs)
            && sequence.effects.len() >= 2
        {
            let mut plain = damage.clone();
            plain.amount = damage
                .amount
                .clone()
                .without_surface_hint(ValueSurfaceHint::WhereXIs);
            let mut cloned = sequence.clone();
            cloned.effects[0] = Effect::new(plain).tag(tagged.tag.clone());
            let rendered = describe_effect(&Effect::new(cloned));
            let rendered = rendered.trim().trim_end_matches('.');
            if !rendered.contains("where X is") {
                return format!("{rendered}, where X is the chosen number");
            }
        }
        if let Some(text) = describe_target_then_same_name_search(sequence) {
            return text;
        }
        // "Until that player's next turn, they gain protection from
        // everything and their life total can't change." (Teferi's Reproach):
        // protection from everything for a player is lowered as untargetable
        // plus all damage prevented, alongside the life-total lock.
        if let [untargetable_effect, prevention_effect, life_lock_effect] =
            sequence.effects.as_slice()
            && let Some(untargetable) =
                untargetable_effect.downcast_ref::<crate::effects::CantEffect>()
            && let crate::effect::Restriction::BeTargetedPlayer(protected) =
                &untargetable.restriction
            && let Until::PlayersNextTurn { player: duration_player } = &untargetable.duration
            && let Some(prevention) = prevention_effect
                .downcast_ref::<crate::effects::PreventAllDamageToTargetEffect>()
            && prevention.duration == untargetable.duration
            && prevention.follow_up_effects.is_empty()
            && !prevention.source_color_of_your_choice
            && !prevention.source_of_your_choice
            && (prevention.damage_filter == crate::prevention::DamageFilter::all()
                || prevention.damage_filter == crate::prevention::DamageFilter::default())
            && let Some(life_lock) = life_lock_effect.downcast_ref::<crate::effects::CantEffect>()
            && let crate::effect::Restriction::ChangeLifeTotal(locked) = &life_lock.restriction
            && life_lock.duration == untargetable.duration
            && locked == protected
            && duration_player == protected
        {
            return "Until that player's next turn, they gain protection from everything and their life total can't change".to_string();
        }
        // "Draw a card. You may put a land card from your hand onto the
        // battlefield tapped. If you control eight or more lands, repeat this
        // process once." (Zimone and Dina): a gated second run of the same
        // instructions is the authored single repeat.
        if let [prefix @ .., gated] = sequence.effects.as_slice()
            && !prefix.is_empty()
            && let Some(conditional) = gated.downcast_ref::<crate::effects::ConditionalEffect>()
            && conditional.if_false.is_empty()
            && conditional.if_true.len() == prefix.len()
        {
            let first_run = describe_effect_list(prefix);
            // The repeat renders as the same instruction of yours.
            let second_run = with_implied_controller_clause(
                leading_controller_clause_leaf(&conditional.if_true),
                || describe_effect_list(&conditional.if_true),
            );
            let first_run = first_run.trim().trim_end_matches('.');
            if !first_run.is_empty() && first_run == second_run.trim().trim_end_matches('.') {
                return format!(
                    "{first_run}. If {}, repeat this process once",
                    describe_condition(&conditional.condition)
                );
            }
        }
        // "you draw X cards and you lose X life, where X is the number of
        // creature cards in target player's graveyard" (Corpse Augur): the
        // player declaration the where-X value reads is announced by that
        // value's own "target player" surface, not by a separate clause.
        if let [declaration, bind_effect] = sequence.effects.as_slice()
            && let Some(declaration) =
                declaration.downcast_ref::<crate::effects::TargetOnlyEffect>()
            && !declaration.explicit_declaration
            && declaration.chooser.is_none()
            && let ChooseSpec::Player(declared) = &declaration.target
            && let Some(bind) = bind_effect.downcast_ref::<crate::effects::BindXValueEffect>()
            && let Value::Count(filter) = bind.value.unhinted()
            && filter
                .owner
                .as_ref()
                .or(filter.controller.as_ref())
                .is_some_and(|player| {
                    matches!(player, PlayerFilter::Target(inner) if inner.as_ref() == declared)
                })
        {
            return describe_effect(bind_effect);
        }
        // "create a Food token, then create a 1/1 white Halfling creature
        // token and attach this Equipment to it" (Field-Tested Frying Pan):
        // the attachment belongs to the second creation's clause.
        if sequence.surface == ironsmith_core::SequenceSurface::CommaThen
            && sequence.result_label.is_none()
            && let [first, second, attach] = sequence.effects.as_slice()
            && unwrap_basic_tag_wrappers(first)
                .downcast_ref::<crate::effects::CreateTokenEffect>()
                .is_some()
            && let Some(second_tagged) = second.downcast_ref::<crate::effects::TaggedEffect>()
            && second_tagged
                .effect
                .downcast_ref::<crate::effects::CreateTokenEffect>()
                .is_some()
            && let Some(attach_effect) = attach.downcast_ref::<crate::effects::AttachObjectsEffect>()
            && matches!(attach_effect.objects.unhinted(), ChooseSpec::Source)
            && matches!(attach_effect.target.unhinted(), ChooseSpec::Tagged(tag) if *tag == second_tagged.tag)
        {
            let first_text = describe_effect(first);
            let second_text = describe_effect(second);
            let first_text = first_text.trim().trim_end_matches('.');
            let second_text = second_text.trim().trim_end_matches('.');
            if !first_text.is_empty()
                && !second_text.is_empty()
                && !first_text.contains(". ")
                && !second_text.contains(". ")
            {
                return format!(
                    "{first_text}, then {} and attach this Equipment to it",
                    lowercase_first(second_text)
                );
            }
        }
        // "remove all charge counters from it and create that many 3/1 red
        // Elemental creature tokens with haste. Exile them at the beginning
        // of the next end step." (Lightning Coils): the removed-counter
        // receipt counts one token batch with a shared delayed exile.
        if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
            && sequence.result_label.is_none()
            && let [remove_effect, create_effect] = sequence.effects.as_slice()
            && let Some(with_id) = remove_effect.downcast_ref::<crate::effects::WithIdEffect>()
            && let Some(remove) = with_id.effect.downcast_ref::<crate::effects::RemoveCountersEffect>()
            && remove.target == ChooseSpec::Source
            && remove.count == Value::CountersOnSource(remove.counter_type)
            && let Some(create) = create_effect.downcast_ref::<crate::effects::CreateTokenEffect>()
            && create.controller == PlayerFilter::You
            && create.exile_at_next_end_step
            && create.next_end_step_player == PlayerFilter::Any
            && !create.sacrifice_at_next_end_step
            && !create.exile_at_end_of_combat
            && !create.sacrifice_at_end_of_combat
            && !create.enters_attacking
            && matches!(create.count.unhinted(), Value::EffectValue(id) if *id == with_id.id)
        {
            let mut batch = create.clone();
            batch.count = Value::Fixed(2);
            batch.exile_at_next_end_step = false;
            let tokens = describe_effect(&Effect::new(batch));
            let tokens = tokens.trim().trim_end_matches('.');
            if let Some(tokens) = tokens
                .strip_prefix("Create two ")
                .or_else(|| tokens.strip_prefix("create two "))
                && !tokens.contains(". ")
            {
                return format!(
                    "remove all {} counters from it and create that many {tokens}. Exile them at the beginning of the next end step",
                    describe_counter_type(remove.counter_type)
                );
            }
        }
        // "choose target creature, then roll a d20. 1—9 | ... 10—20 | ..."
        // (Scion of Stygia, Spiked Pit Trap, Lae'zel's Acrobatics): a
        // comma-then setup whose members include the roll and its numeric
        // result rows is the die table, not a ", then if ..." chain.
        if sequence.surface == ironsmith_core::SequenceSurface::CommaThen
            && sequence.result_label.is_none()
            && sequence.effects.iter().any(|member| {
                member
                    .downcast_ref::<crate::effects::WithIdEffect>()
                    .is_some_and(|with_id| {
                        with_id
                            .effect
                            .downcast_ref::<crate::effects::RollDieEffect>()
                            .is_some()
                    })
            })
            && let Some(text) =
                effect_lists::describe_roll_die_with_numeric_result_table(&sequence.effects)
        {
            return text;
        }
        // A source can gain several additional loyalty activations in one
        // instruction. Lowering keeps one grant per activation; render their
        // exact repeated tail as one counted allowance.
        if sequence.surface == ironsmith_core::SequenceSurface::CommaThen
            && let [prefix, grants @ ..] = sequence.effects.as_slice()
            && (2..=10).contains(&grants.len())
            && let Some(first) = grants[0]
                .downcast_ref::<crate::effects::GrantLoyaltyActivationAllowanceEffect>()
            && first.scope == crate::effects::LoyaltyActivationScope::Source
            && first.allowance == crate::effects::LoyaltyActivationAllowance::ExtraActivation
            && grants.iter().all(|grant| {
                grant
                    .downcast_ref::<crate::effects::GrantLoyaltyActivationAllowanceEffect>()
                    == Some(first)
            })
        {
            let count = small_number_word(grants.len() as u32)
                .unwrap_or_else(|| grants.len().to_string());
            return format!(
                "{}, and you may activate this permanent's loyalty ability {count} more times this turn",
                describe_effect(prefix).trim_end_matches('.'),
            );
        }
        // "This turn and next turn, creatures can't attack, and players and
        // permanents can't be the targets of ..." (Peace Talks): coordinated
        // restrictions sharing one leading duration state it once.
        if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
            && sequence.effects.len() >= 2
            && sequence.effects.iter().all(|member| {
                member.downcast_ref::<crate::effects::CantEffect>().is_some_and(|cant| {
                    cant.start == crate::effect::RestrictionStart::Immediate
                        && cant.duration == Until::EndOfTurn
                        && cant.duration_surface
                            == crate::effect::RestrictionDurationSurface::ThisTurnAndNextTurn
                })
            })
        {
            let clauses = sequence
                .effects
                .iter()
                .filter_map(|member| member.downcast_ref::<crate::effects::CantEffect>())
                .map(|cant| lowercase_first(&describe_restriction(&cant.restriction)))
                .collect::<Vec<_>>();
            // Adjacent clauses with the same predicate share it ("players
            // and permanents can't be the targets of ...").
            let mut merged: Vec<String> = Vec::with_capacity(clauses.len());
            for clause in clauses {
                if let Some(previous) = merged.last_mut()
                    && let Some(split) = clause.find(" can't ")
                    && let Some(previous_split) = previous.find(" can't ")
                    && previous[previous_split..] == clause[split..]
                    && !previous[..previous_split].contains(" and ")
                {
                    let subject = clause[..split].to_string();
                    previous.insert_str(previous_split, &format!(" and {subject}"));
                    continue;
                }
                merged.push(clause);
            }
            return format!("This turn and next turn, {}", join_with_and(&merged));
        }
        if let Some(text) = effect_lists::describe_named_player_option_actions(&sequence.effects) {
            return text;
        }
        if let Some(text) = effect_lists::describe_hand_choice_discard_complement(&sequence.effects) {
            return text;
        }
        if let Some(text) = effect_lists::describe_where_x_commander_mana_value_choice(&sequence.effects) {
            return text;
        }
        let members: Vec<&Effect> = sequence.effects.iter().collect();
        if let [draw, reveal] = sequence.effects.as_slice()
            && let Some(text) = effect_lists::describe_draw_then_reveal_drawn(draw, reveal)
        {
            return text;
        }
        if let Some(text) = describe_single_hand_reveal_setup(&members)
            .or_else(|| describe_random_hand_look_setup(&members)) {
            return text;
        }
        if let Some(text) = effect_lists::describe_coordinated_keyword_grants(&sequence.effects) {
            return text;
        }
        if let Some(text) = effect_lists::describe_choose_then_sacrifice_rest(&sequence.effects) {
            return text;
        }
        if sequence.surface == ironsmith_core::SequenceSurface::CommaThen
            && let Some(text) =
                effect_lists::describe_mill_then_may_put_milled_on_top(&sequence.effects)
        {
            return text;
        }
        if matches!(sequence.surface,
            ironsmith_core::SequenceSurface::Coordinated
                | ironsmith_core::SequenceSurface::ResultConjunction { leading_duration: false })
            && let Some(text) = describe_lose_life_then_create_shared_dynamic_branch(&sequence.effects)
        {
            return text;
        }
        if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
            && let Some(text) = describe_targeted_pump_then_grant_same_objects(&sequence.effects)
        {
            return text;
        }
        // "that player sacrifices a creature and a planeswalker of their
        // choice" (To the Slaughter): two choose-then-sacrifice pairs by one
        // player form one coordinated sacrifice.
        if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
            && sequence.effects.len() == 4
            && let Some((text, 4)) = describe_two_choose_sacrifices_same_player(
                &sequence.effects.iter().collect::<Vec<_>>(),
            )
        {
            return text;
        }
        if let Some(text) = describe_choose_color_reveal_hand_and_discard(&sequence.effects) {
            return text;
        }
        // "creatures you control gain first strike and trample until end of
        // turn and can't be blocked by creature tokens this turn" (Legion
        // Loyalist): the restriction's attackers are the grant's result set,
        // bound by a choice-free synthetic declaration; one shared subject.
        if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
            && let [grant_effect, binding_effect, cant_effect] = sequence.effects.as_slice()
            && let Some(granted) = grant_effect.downcast_ref::<crate::effects::TaggedEffect>()
            && granted
                .effect
                .downcast_ref::<crate::effects::ApplyContinuousEffect>()
                .is_some()
            && let Some(binding) = unwrap_basic_tag_wrappers(binding_effect)
                .downcast_ref::<crate::effects::TargetOnlyEffect>()
            && !binding.explicit_declaration
            && binding.chooser.is_none()
            && matches!(binding.target.unhinted(), ChooseSpec::Tagged(tag) if *tag == granted.tag)
            && let Some(cant) = cant_effect.downcast_ref::<crate::effects::CantEffect>()
            && let crate::effect::Restriction::BlockSpecificAttacker { attacker, .. } =
                &cant.restriction
            && matches!(
                attacker.tagged_constraints.as_slice(),
                [constraint] if constraint.tag == granted.tag
                    && constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
            )
        {
            let grant_text = describe_effect(grant_effect);
            let grant_text = grant_text.trim().trim_end_matches('.');
            let cant_text = describe_effect(cant_effect);
            let cant_text = cant_text.trim().trim_end_matches('.');
            if let Some(tail) = cant_text
                .strip_prefix("It ")
                .or_else(|| cant_text.strip_prefix("it "))
                .or_else(|| cant_text.strip_prefix("They "))
                .or_else(|| cant_text.strip_prefix("they "))
            {
                return format!("{grant_text} and {tail}");
            }
        }
        // "you draw a card and create a Treasure token" (Seize the
        // Spotlight): the authored "you" leads the coordinated pair instead
        // of attaching to the second verb only.
        if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
            && let [draw_effect, create_effect] = sequence.effects.as_slice()
            && draw_effect
                .downcast_ref::<crate::effects::DrawCardsEffect>()
                .is_some_and(|draw| draw.player == PlayerFilter::You)
            && structural_unwrap_render_wrappers(create_effect)
                .downcast_ref::<crate::effects::CreateTokenEffect>()
                .is_some_and(|create| {
                    create.controller == PlayerFilter::You && create.actor_surface_explicit
                })
        {
            let draw_text = lowercase_first(describe_effect(draw_effect).trim().trim_end_matches('.'));
            let create_text = describe_effect(create_effect);
            let create_text = create_text.trim().trim_end_matches('.');
            let create_text = create_text
                .strip_prefix("you ")
                .or_else(|| create_text.strip_prefix("You "))
                .unwrap_or(create_text);
            if draw_text.starts_with("draw ") && !create_text.contains(". ") {
                return format!("You {draw_text} and {}", lowercase_first(create_text));
            }
        }
        if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
            && let Some(text) = describe_opponent_and_you_draw(&sequence.effects)
        { return text; }
        if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
            && let Some(text) = describe_hand_reveal_and_same_actor_exile(&sequence.effects)
        { return text; }
        if let Some(compact) = describe_exile_with_counters_then_gain_suspend(&sequence.effects) {
            return compact;
        }
        if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
            && let [exile, counters] = sequence.effects.as_slice()
            && describe_source_exile_with_counters_pair(exile, counters).is_some()
            && let Some(put) = put_counters_effect_for_source(counters)
        {
            return format!("{} and put {} on it", describe_effect(exile).trim_end_matches('.'),
                describe_put_counter_phrase(&put.amount, put.counter_type));
        }
        if let Some(compact) = describe_reciprocal_power_damage(&sequence.effects) {
            return compact;
        }
        // "reveal the top X cards of your library, put all Dwarf and Vehicle
        // cards from among them into your hand, then put the rest ..."
        // (Depala, Pilot Exemplar).
        if sequence.surface == ironsmith_core::SequenceSurface::CommaThen
            && let Some(compact) =
                super::describe_reveal_all_matching_to_hand_rest_bottom(&sequence.effects)
        {
            return compact;
        }
        if matches!(
            sequence.surface,
            ironsmith_core::SequenceSurface::CommaThen
                | ironsmith_core::SequenceSurface::RepeatedCommaThen
        ) {
            let refs = sequence.effects.iter().collect::<Vec<_>>();
            if let Some((compact, consumed)) = describe_looked_card_selected_partition(&refs)
                && consumed == refs.len()
            {
                return compact.to_string();
            }
        }
        // "Mill four cards, then return a creature card and a land card from
        // your graveyard to your hand": adjacent graveyard-to-hand returns of
        // independently chosen cards share one return clause.
        if sequence.surface == ironsmith_core::SequenceSurface::CommaThen
            && let [lead @ .., first_return, second_return] = sequence.effects.as_slice()
            && lead.len() <= 1
            && let Some(first) = structural_unwrap_render_wrappers(first_return)
                .downcast_ref::<crate::effects::ReturnFromGraveyardToHandEffect>()
            && let Some(second) = structural_unwrap_render_wrappers(second_return)
                .downcast_ref::<crate::effects::ReturnFromGraveyardToHandEffect>()
            && !first.target.is_target()
            && !second.target.is_target()
        {
            const SHARED_TAIL: &str = " from your graveyard to your hand";
            let first_text = describe_effect(first_return);
            let second_text = describe_effect(second_return);
            let selection = |text: &str| {
                text.trim_end_matches('.')
                    .strip_prefix("Return ")
                    .and_then(|rest| rest.strip_suffix(SHARED_TAIL))
                    .map(str::to_string)
            };
            if let (Some(first_selection), Some(second_selection)) =
                (selection(&first_text), selection(&second_text))
            {
                let joint =
                    format!("return {first_selection} and {second_selection}{SHARED_TAIL}");
                return match lead {
                    [] => capitalize_first(&joint),
                    [lead] => format!(
                        "{}, then {joint}",
                        describe_effect(lead).trim_end_matches('.')
                    ),
                    _ => unreachable!(),
                };
            }
        }
        if let Some(compact) =
            super::describe_sacrificed_source_damage_backreference(sequence)
        {
            return compact;
        }
        if let Some(text) = describe_repeated_comma_then_pair(sequence) {
            return text;
        }
        // "You look at the top two cards of their library, then exile them
        // face down." (Vulcan Mind-Meld): the exile names every looked card.
        if sequence.surface == ironsmith_core::SequenceSurface::CommaThen
            && let [look_effect, exile_effect] = sequence.effects.as_slice()
            && let Some(look) = look_effect.downcast_ref::<crate::effects::LookAtTopCardsEffect>()
            && let Some(exile) = exile_effect.downcast_ref::<crate::effects::ExileEffect>()
            && matches!(exile.spec.base(), ChooseSpec::Tagged(tag) if *tag == look.tag)
            && matches!(look.count, Value::Fixed(count) if count > 1)
        {
            let exile_text = lowercase_first(describe_effect(exile_effect).trim_end_matches('.'));
            if let Some(rest) = exile_text.strip_prefix("exile it")
                && (rest.is_empty() || rest.starts_with(' '))
            {
                return format!(
                    "{}, then exile them{rest}",
                    describe_effect(look_effect).trim_end_matches('.')
                );
            }
        }
        // "This Aura's controller sacrifices it" (Soul Ransom): the subject
        // helper names the source only so the sacrifice can name its
        // controller; it is not a separate choice.
        if let [subject, sacrifice] = sequence.effects.as_slice()
            && let Some(subject_tag) = subject.downcast_ref::<crate::effects::TaggedEffect>()
            && let Some(subject_only) =
                subject_tag.effect.downcast_ref::<crate::effects::TargetOnlyEffect>()
            && matches!(subject_only.target.base(), ChooseSpec::Source)
            && let Some(sacrifice_tag) = sacrifice.downcast_ref::<crate::effects::TaggedEffect>()
            && let Some(sacrifice_target) =
                sacrifice_tag.effect.downcast_ref::<crate::effects::SacrificeTargetEffect>()
            && matches!(
                sacrifice_target.player.as_ref(),
                Some(PlayerFilter::ControllerOf(crate::filter::ObjectRef::Tagged(tag)))
                    if *tag == subject_tag.tag
            )
            && matches!(
                sacrifice_target.target.base(),
                ChooseSpec::Object(filter)
                    if filter.tagged_constraints.iter().any(|constraint| constraint.tag == subject_tag.tag)
            )
        {
            return format!(
                "{}'s controller sacrifices it",
                capitalize_first(&describe_choose_spec(&subject_only.target))
            );
        }
        // "Put this creature and target creature on top of their owners'
        // libraries, then those players shuffle their libraries" (Void
        // Stalker): two put-on-top moves sharing one result tag, then the
        // owners of that tagged set shuffle.
        if matches!(sequence.surface, ironsmith_core::SequenceSurface::CommaThen)
            && let [first, second, shuffle] = sequence.effects.as_slice()
            && let (Some(first_tagged), Some(second_tagged)) = (
                first.downcast_ref::<crate::effects::TaggedEffect>(),
                second.downcast_ref::<crate::effects::TaggedEffect>(),
            )
            && first_tagged.tag == second_tagged.tag
            && let (Some(first_move), Some(second_move)) = (
                first_tagged.effect.downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move),
                second_tagged.effect.downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move),
            )
            && [first_move, second_move].iter().all(|movement| {
                movement.zone == Zone::Library
                    && movement.to_top
                    && movement.verb_surface == ironsmith_core::MoveToZoneVerbSurface::Put
            })
            && let Some(shuffle) = shuffle.downcast_ref::<crate::effects::ShuffleLibraryEffect>()
            && matches!(
                &shuffle.player,
                PlayerFilter::OwnerOf(crate::filter::ObjectRef::Tagged(tag))
                    if *tag == first_tagged.tag
            )
        {
            return format!(
                "Put {} and {} on top of their owners' libraries, then those players shuffle their libraries",
                describe_choose_spec(&first_move.target),
                describe_choose_spec(&second_move.target)
            );
        }
        if matches!(
            sequence.surface,
            ironsmith_core::SequenceSurface::CommaThen
                | ironsmith_core::SequenceSurface::RepeatedCommaThen
        ) && let Some(compact) =
            super::describe_sacrifice_any_number_then_add_that_much_mana(&sequence.effects)
        {
            return compact;
        }
        if matches!(
            sequence.surface,
            ironsmith_core::SequenceSurface::CommaThen
                | ironsmith_core::SequenceSurface::RepeatedCommaThen
        ) && let [first, second] = sequence.effects.as_slice()
            && let Some(tagged) = first.downcast_ref::<crate::effects::TaggedEffect>()
            && let Some(move_back) = structural_unwrap_render_wrappers(second)
                .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
            && let Some(compact) = describe_exile_then_return(tagged, move_back)
        {
            return compact;
        }
        if let Some(compact) =
            super::describe_delegated_partition_conditional_without_leading_then(sequence)
        {
            return compact;
        }
        if let Some(compact) = super::describe_delegated_collection_partition_moves(
            &sequence.effects,
        ) {
            return compact;
        }
        if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
            && let [sacrifice_effect, destroy_effect] = sequence.effects.as_slice()
            && sacrifice_effect
                .downcast_ref::<crate::effects::SacrificeTargetEffect>()
                .is_some_and(|sacrifice| matches!(sacrifice.target.base(), ChooseSpec::Source))
            && destroy_effect
                .downcast_ref::<crate::effects::DestroyNoRegenerationEffect>()
                .is_some()
        {
            let sacrifice = describe_effect(sacrifice_effect)
                .trim_end_matches('.')
                .to_string();
            let destroy = describe_effect(destroy_effect);
            if let Some((destroy_action, regeneration_followup)) = destroy.split_once(". ") {
                return format!(
                    "{sacrifice} and {}. {regeneration_followup}",
                    lowercase_first(destroy_action)
                );
            }
        }
        if sequence.surface == ironsmith_core::SequenceSurface::Coordinated
            && let Some(compact) = super::describe_fixed_counter_and_counter_choice_same_target(
                &sequence.effects,
            )
        {
            return compact;
        }
        if let Some(compact) = super::describe_shared_recipient_counter_pair(&sequence.effects) {
            return compact;
        }
        // "Another player of your choice may gain control of that
        // permanent" (Stardew Valley): your choice of another player who
        // then decides names the chosen player as the decider.
        if let [choose_effect, may_effect] = sequence.effects.as_slice()
            && let Some(choose) = choose_effect.downcast_ref::<crate::effects::ChoosePlayerEffect>()
            && choose.chooser == PlayerFilter::You
            && choose.filter == PlayerFilter::NotYou
            && !choose.random
            && !choose.secretly
            && choose.accumulate_into.is_none()
            && choose.excluded_tags.is_empty()
            && let Some(may) = may_effect.downcast_ref::<crate::effects::MayEffect>()
            && matches!(
                may.decider.as_ref(),
                Some(PlayerFilter::TaggedPlayer(tag))
                    if tag == &choose.tag || tag.as_str() == "__it__"
            )
        {
            return with_may_decider_subject("another player of your choice", || {
                describe_effect(may_effect)
            });
        }
        if sequence.surface == ironsmith_core::SequenceSurface::SentenceLeadingThen
            && your_library_searched()
            && let [only] = sequence.effects.as_slice()
            && structural_unwrap_render_wrappers(only)
                .downcast_ref::<crate::effects::ShuffleLibraryEffect>()
                .is_some_and(|shuffle| {
                    shuffle.player == PlayerFilter::You && shuffle.target_spec.is_none()
                })
        {
            // "Search your library for ... Then shuffle." (Sunforger): the
            // searched library needs no second mention.
            return "Then shuffle".to_string();
        }
        if sequence.surface == ironsmith_core::SequenceSurface::SentenceLeadingThen {
            // "Then" continues the controller's instructions: "Then discard
            // a card unless ...". After another player's action the
            // controller's subject is restated ("Each player discards a
            // card. Then you draw ...", Kefka, Court Mage).
            let leaf = (!another_player_acts())
                .then(|| leading_controller_consequence_leaf(&sequence.effects))
                .flatten();
            let body = {
                let _new_sentence =
                    ironsmith_core::filter_model::SourceDamageSubjectScope::for_new_sentence();
                with_implied_controller_clause(leaf, || describe_effect_list(&sequence.effects))
            };
            let body = body.trim().trim_end_matches('.');
            if body.is_empty() {
                return String::new();
            }
            // A nested sentence-leading "then" sequence already carries the
            // connective; never stack a second one ("Then then ...").
            let body = body
                .strip_prefix("Then ")
                .or_else(|| body.strip_prefix("then "))
                .unwrap_or(body);
            return format!("Then {}", lowercase_first(body));
        }
        if let [choose_effect, move_effect] = sequence.effects.as_slice()
            && let Some(choose) = structural_unwrap_render_wrappers(choose_effect)
                .downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(move_to_zone) = structural_unwrap_render_wrappers(move_effect)
                .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
            && let Some(compact) = describe_choose_then_move_to_graveyard(choose, move_to_zone)
        {
            return compact;
        }
        if let [choose_effect, for_each_effect] = sequence.effects.as_slice()
            && let Some(choose) =
                choose_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()
        {
            if let Some(for_each) =
                for_each_effect.downcast_ref::<crate::effects::ForEachObject>()
                && let Some(compact) = describe_choose_then_for_each_object_copy(choose, for_each)
            {
                return compact;
            }
            if let Some(for_each) =
                for_each_effect.downcast_ref::<crate::effects::ForEachTaggedEffect>()
                && let Some(compact) = describe_choose_then_for_each_copy(choose, for_each)
            {
                return compact;
            }
        }
        if let Some(compact) = describe_quantified_player_mill_discard_draw(sequence) {
            return compact;
        }
        if let Some(compact) = describe_quantified_life_loss_then_controller_scry(sequence) {
            return compact;
        }
        if let Some(compact) =
            describe_owner_subject_shuffle_with_shared_target(&sequence.effects)
        {
            return compact;
        }
        if let Some(compact) = describe_coordinated_sequence(sequence) {
            return compact;
        }
        // "You destroy four lands you control, then target opponent destroys
        // four lands they control" (Burning of Xinye).
        if sequence.surface == ironsmith_core::SequenceSurface::CommaThen
            && let [declaration, own_destroy, choose, chosen_destroy] = sequence.effects.as_slice()
            && declaration
                .downcast_ref::<crate::effects::TargetOnlyEffect>()
                .is_some_and(|target| !target.explicit_declaration && target.chooser.is_none())
            && let Some(own) = unwrap_basic_tag_wrappers(own_destroy)
                .downcast_ref::<crate::effects::DestroyEffect>()
            && let ChooseSpec::WithCount(own_inner, own_count) = own.spec.unhinted()
            && let ChooseSpec::Object(own_filter) = own_inner.as_ref()
            && own_filter.controller == Some(PlayerFilter::You)
            && let Some(choose) = choose.downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && choose.filter.controller.as_ref() == Some(&choose.chooser)
            && choose.count == *own_count
            && choose.count.max == Some(choose.count.min)
            && choose.count_value.is_none()
            && !choose.is_search
            && choose.filter.card_types == own_filter.card_types
            && let Some(destroy) = chosen_destroy.downcast_ref::<crate::effects::DestroyEffect>()
            && matches!(destroy.spec.unhinted(), ChooseSpec::Tagged(tag) if *tag == choose.tag)
            && let Some(count) = number_word(choose.count.min as i32)
        {
            let own_text = lowercase_first(describe_effect(own_destroy).trim().trim_end_matches('.'));
            let mut chosen = choose.filter.clone();
            chosen.controller = None;
            chosen.zone = None;
            let noun = pluralize_noun_phrase(strip_indefinite_article(&chosen.description()));
            let chooser = describe_player_filter(&choose.chooser);
            if let Some(own_rest) = own_text.strip_prefix("destroy ") {
                return format!(
                    "You destroy {own_rest}, then {chooser} {} {count} {noun} they control",
                    player_verb(&chooser, "destroy", "destroys")
                );
            }
        }
        // "Target player gains 5 life, Inspired Ultimatum deals 5 damage to any
        // target, then you draw five cards": one comma-then series of three
        // actions after the player declaration.
        if sequence.surface == ironsmith_core::SequenceSurface::CommaThen
            && let [declaration, gain, damage, draw] = sequence.effects.as_slice()
            && declaration
                .downcast_ref::<crate::effects::TargetOnlyEffect>()
                .is_some_and(|target| !target.explicit_declaration && target.chooser.is_none())
            && gain.downcast_ref::<crate::effects::GainLifeEffect>().is_some()
            && structural_unwrap_render_wrappers(damage)
                .downcast_ref::<crate::effects::DealDamageEffect>()
                .is_some()
            && draw
                .downcast_ref::<crate::effects::DrawCardsEffect>()
                .is_some_and(|draw| draw.player == PlayerFilter::You)
        {
            let first = describe_effect_list(&sequence.effects[..2]);
            let first = first.trim().trim_end_matches('.');
            let second = describe_effect(damage);
            let second = second.trim().trim_end_matches('.');
            let second = second
                .strip_prefix("Deal ")
                .map(|rest| format!("{} deals {rest}", crate::compiled_text::render_effects::self_deals_subject("this spell")))
                .unwrap_or_else(|| lowercase_first(second));
            let third = lowercase_first(describe_effect(draw).trim().trim_end_matches('.'));
            let third = if third.starts_with("draw ") {
                format!("you {third}")
            } else {
                third
            };
            if !first.is_empty()
                && [first, second.as_str(), third.as_str()]
                    .iter()
                    .all(|part| !part.contains(". ") && !part.contains(", then "))
            {
                return format!("{first}, {second}, then {third}");
            }
        }
        if let Some(compact) = describe_reveal_until_sequence(sequence) {
            return compact;
        }
        if let Some(compact) = describe_search_sequence(sequence) {
            return compact;
        }
        return describe_effect_list(&sequence.effects);
    }
    if let Some(create_emblem) = effect.downcast_ref::<crate::effects::CreateEmblemEffect>()
        && let Some(emblem_text) = stored_emblem_rules_text(&create_emblem.emblem)
    {
        return format!("You get an emblem with \"{emblem_text}\"");
    }
    if let Some(restricted) = effect.downcast_ref::<crate::effects::ManaRestrictedEffect>() {
        let mut parts = Vec::new();
        let effect_text = describe_effect_list(&restricted.effects);
        if !effect_text.trim().is_empty() {
            parts.push(effect_text);
        }
        parts.extend(
            restricted
                .restrictions
                .iter()
                .filter_map(|restriction| describe_mana_usage_restriction(restriction, None)),
        );
        return cleanup_decompiled_text(&parts.join(". "));
    }
    if let Some(retained) = effect.downcast_ref::<crate::effects::ManaRetainedEffect>() {
        let effect_text = describe_effect_list(&retained.effects);
        let duration = match retained.duration {
            ironsmith_core::ManaRetentionDuration::EndOfCombat => "Until end of combat",
            ironsmith_core::ManaRetentionDuration::EndOfTurn => "Until end of turn",
        };
        return cleanup_decompiled_text(&format!(
            "{effect_text}. {duration}, you don't lose this mana as steps and phases end"
        ));
    }
    if let Some(effect) = effect.downcast_ref::<crate::effects::CumulativeUpkeepEffect>()
        && let ironsmith_core::effect::UpkeepPaymentKind::PerSourceCounter(counter) = effect.kind {
        let payment = compile_effect_list(&effect.payment);
        return format!("Sacrifice this permanent unless you {} for each {} counter on it", lowercase_first(payment.trim_end_matches('.')), counter.description());
    }
    if let Some(effect) = effect.downcast_ref::<crate::effects::LearnEffect>() {
        if let Some(filter) = &effect.outside_card_filter {
            return format!("You may reveal {} you own from outside the game and put it into your hand, or discard a card to draw a card", describe_choose_spec(&ChooseSpec::Object(filter.clone())));
        }
        return "Learn".to_string();
    }
    if let Some(double_counters) = effect.downcast_ref::<crate::effects::DoubleCountersEffect>() {
        let counter_text = match double_counters.counter_type {
            Some(counter_type) => format!("{} counters", describe_counter_type(counter_type)),
            None => "each kind of counter".to_string(),
        };
        if let ChooseSpec::All(filter) = double_counters.target.base() {
            let filter_description = filter.description();
            let filter_text = strip_indefinite_article(&filter_description);
            let has_tagged_iterated_reference =
                filter.tagged_constraints.iter().any(|constraint| {
                    constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                });
            // The Aura's own attachment ("enchanted"/"equipped") is one
            // object: "on enchanted creature" (Hydra's Growth), not a set.
            if let [constraint] = filter.tagged_constraints.as_slice()
                && constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                && matches!(constraint.tag.as_str(), "enchanted" | "equipped")
                && let [card_type] = filter.card_types.as_slice()
                && (ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                    tagged_constraints: Vec::new(),
                    card_types: Vec::new(),
                    zone: None,
                    union_surface: Default::default(),
                    ..ironsmith_core::filter_model::ObjectFilterFields::from(filter.clone())
                })) == ObjectFilter::default()
            {
                return format!(
                    "Double the number of {counter_text} on {} {}",
                    constraint.tag.as_str(),
                    card_type.name().to_ascii_lowercase()
                );
            }
            if has_tagged_iterated_reference {
                return format!(
                    "Double the number of {counter_text} on each of those {}",
                    pluralize_noun_phrase(filter_text)
                );
            }
            return format!("Double the number of {counter_text} on each {filter_text}");
        }
        if matches!(
            double_counters.target.base(),
            ChooseSpec::Player(_)
                | ChooseSpec::SpecificPlayer(_)
                | ChooseSpec::EachPlayer(_)
                | ChooseSpec::SourceController
                | ChooseSpec::SourceOwner
        ) {
            let player_text = describe_choose_spec(&double_counters.target);
            let verb = if player_text == "you" { "have" } else { "has" };
            return format!("Double the number of {counter_text} {player_text} {verb}");
        }
        return format!(
            "Double the number of {counter_text} on {}",
            describe_choose_spec(&double_counters.target)
        );
    }
    if let Some(correlated) =
        effect.downcast_ref::<crate::effects::ForEachObjectCorrelatedResultEffect>()
        && let Some(text) = describe_correlated_created_token_fight(correlated)
    {
        return text;
    }
    if let Some(apply) = effect.downcast_ref::<crate::effects::ApplyContinuousEffect>()
        && let crate::continuous::EffectTarget::Filter(filter) = &apply.target
        && filtered_exiled_collection_ability(filter, true) == Some("suspend")
        && apply.until == Until::Forever && apply.condition.is_none()
        && apply.runtime_modifications.is_empty() && apply.target_spec.is_none()
    {
        let modifications = apply.modification.iter().chain(apply.additional_modifications.iter()).collect::<Vec<_>>();
        if modifications.len() == 2 && modifications.into_iter().all(modification_adds_suspend_exile_trigger) {
            return "Each card exiled this way that doesn't have suspend gains suspend".to_string();
        }
    }
    if let Some(for_each) = effect.downcast_ref::<crate::effects::ForEachObject>() {
        // "For each -1/-1 counter you put on a creature this way, remove a
        // -1/-1 counter from that creature at the beginning of the next end
        // step." (Shambling Swarm): each recipient repeats its delayed
        // removal once per counter the earlier placement put on it.
        if let [tag_effect, repeat_effect] = for_each.effects.as_slice()
            && let Some(tag_matching) =
                tag_effect.downcast_ref::<crate::effects::TagMatchingObjectsEffect>()
            && let Some(repeat) =
                repeat_effect.downcast_ref::<crate::effects::RepeatEffectsEffect>()
            && let Value::PriorEffectMetric { query, .. } = repeat.count.unhinted()
            && query.metric == crate::effect::EffectMetric::CountersPut
            && query.player.is_none()
            && let Some(kind) = query.counter_type
            && query.filter.as_ref().is_some_and(|filter| {
                filter
                    .tagged_constraints
                    .iter()
                    .any(|constraint| constraint.tag == tag_matching.tag)
            })
            && let [repeated] = repeat.effects.as_slice()
        {
            let mut recipient = for_each.filter.clone();
            if recipient.zone == Some(Zone::Battlefield) {
                recipient.zone = None;
            }
            let recipient_text =
                with_indefinite_article(&describe_for_each_count_filter(&recipient));
            let body = describe_effect(repeated);
            let body = lowercase_first(body.trim().trim_end_matches('.'));
            if !body.is_empty() {
                return format!(
                    "For each {} counter you put on {recipient_text} this way, {body}",
                    describe_counter_type(kind)
                );
            }
        }
        // "Flip a coin for each creature that isn't a Demon, Devil, or Imp.
        // Destroy each creature whose coin comes up tails." (Rakdos, the
        // Showstopper): one face-only flip per object, read back per object.
        if let [flip_effect, gate_effect] = for_each.effects.as_slice()
            && let Some(flip_id) = flip_effect.downcast_ref::<crate::effects::WithIdEffect>()
            && let Some(flip) = flip_id.effect.downcast_ref::<crate::effects::FlipCoinEffect>()
            && flip.count == 1
            && flip.player == PlayerFilter::You
            && flip.kind == ironsmith_core::CoinFlipKind::FaceOnly
            && flip.forced_face.is_none()
            && flip.forced_winner.is_none()
            && let Some(gate) = gate_effect.downcast_ref::<crate::effects::IfEffect>()
            && gate.condition == flip_id.id
            && gate.else_.is_empty()
            && !gate.per_player_result
            && let crate::effect::EffectPredicate::Value(crate::effect::Comparison::Equal(
                heads @ (0 | 1),
            )) = &gate.predicate
            && let [destroy_effect] = gate.then.as_slice()
            && let Some(destroy) = destroy_effect.downcast_ref::<crate::effects::DestroyEffect>()
            && matches!(destroy.spec, ChooseSpec::Iterated)
        {
            let noun = match for_each.filter.card_types.as_slice() {
                [card_type] => card_type.name().to_string(),
                _ => "permanent".to_string(),
            };
            let face = if *heads == 0 { "tails" } else { "heads" };
            return format!(
                "Flip a coin for each {}. Destroy each {noun} whose coin comes up {face}",
                strip_indefinite_article(&for_each.filter.description())
            );
        }
        // "Transform all Incubator tokens you control." (The Argent Etchings,
        // Moonmist): a per-object transform over the whole matching set.
        if let [inner] = for_each.effects.as_slice()
            && let Some(transform) =
                unwrap_basic_tag_wrappers(inner).downcast_ref::<crate::effects::TransformEffect>()
            && matches!(transform.target, ChooseSpec::Iterated)
            && for_each.filter.tagged_constraints.is_empty()
        {
            let description = for_each.filter.description();
            let set = crate::compiled_text::pluralize_noun_phrase(
                strip_indefinite_article(&description).trim(),
            );
            if !set.is_empty() {
                return format!("Transform all {set}");
            }
        }
        if let [inner] = for_each.effects.as_slice()
            && let Some(put) = unwrap_basic_tag_wrappers(inner).downcast_ref::<crate::effects::PutCountersEffect>()
            && matches!(put.target.base(), ChooseSpec::Iterated)
            && !put.distributed && put.target_count.is_none()
            && let Some(marker) = filtered_exiled_collection_ability(&for_each.filter, false)
        {
            return format!("Put {} on each of those cards that has {marker}",
                describe_put_counter_phrase(&put.amount, put.counter_type));
        }
        // "For each nonland permanent, choose a player at random. Then each
        // player gains control of each permanent for which they were chosen."
        // (Scrambleverse): a per-object random player choice whose chosen
        // player takes that permanent.
        if let [choose_effect, apply_effect] = for_each.effects.as_slice()
            && let Some(choose) = choose_effect.downcast_ref::<crate::effects::ChoosePlayerEffect>()
            && choose.random
            && choose.chooser == PlayerFilter::You
            && choose.filter == PlayerFilter::Any
            && choose.excluded_tags.is_empty()
            && let Some(apply) = apply_effect.downcast_ref::<crate::effects::ApplyContinuousEffect>()
            && apply.until == Until::Forever
            && apply.condition.is_none()
            && apply.modification.is_none()
            && apply.additional_modifications.is_empty()
            && matches!(apply.target_spec, Some(ChooseSpec::Iterated))
            && matches!(
                apply.runtime_modifications.as_slice(),
                [crate::effects::continuous::RuntimeModification::ChangeControllerToPlayer(
                    PlayerFilter::TaggedPlayer(tag)
                )] if *tag == choose.tag
            )
        {
            return format!(
                "For each {}, choose a player at random. Then each player gains control of each permanent for which they were chosen",
                strip_leading_article(&for_each.filter.description())
            );
        }
        if let Some(compact) = describe_for_each_optional_free_cast_any_number(for_each) {
            return compact;
        }
        if let Some(compact) = describe_for_each_optional_free_copy_cast(for_each) {
            return compact;
        }
        // "Each nontoken permanent ... is sacrificed by its controller"
        // (Golgothian Sylex): every matching permanent, sacrificed by whoever
        // controls that permanent.
        if let [inner] = for_each.effects.as_slice()
            && let Some(sacrifice) =
                unwrap_basic_tag_wrappers(inner).downcast_ref::<crate::effects::SacrificeTargetEffect>()
            && for_each.filter.zone == Some(Zone::Battlefield)
            && let ChooseSpec::Object(target) = sacrifice.target.unhinted()
            && let [constraint] = target.tagged_constraints.as_slice()
            && constraint.relation == crate::filter::TaggedOpbjectRelation::SameObjectId
            && is_implicit_reference_tag(constraint.tag.as_str())
            && (ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                tagged_constraints: Vec::new(),
                ..ironsmith_core::filter_model::ObjectFilterFields::from(target.clone())
            })) == ObjectFilter::default()
            && matches!(
                &sacrifice.player,
                Some(PlayerFilter::ControllerOf(crate::target::ObjectRef::Tagged(tag)))
                    if *tag == constraint.tag
            )
        {
            let mut filter = for_each.filter.clone();
            filter.zone = None;
            return format!(
                "Each {} is sacrificed by its controller",
                describe_for_each_filter(&filter)
            );
        }
        if let [inner] = for_each.effects.as_slice()
            && let Some(remove) = unwrap_basic_tag_wrappers(inner).downcast_ref::<crate::effects::RemoveCountersEffect>()
            && matches!(remove.target.base(), ChooseSpec::Iterated)
        {
            let phrase = describe_remove_counter_phrase(&remove.count, remove.counter_type, &remove.target);
            if let Value::CountersOn(spec, Some(counter)) = remove.count.unhinted()
                && matches!(spec.base(), ChooseSpec::Iterated) && *counter == remove.counter_type
                && for_each.filter.zone == Some(Zone::Battlefield)
            {
                let mut filter = for_each.filter.clone();
                filter.zone = None;
                return format!("Remove {phrase} from all {}", pluralize_noun_phrase(&describe_for_each_filter(&filter)));
            }
            let mut filter = for_each.filter.clone();
            let noun = if filter.zone == Some(Zone::Exile) && filter.owner == Some(PlayerFilter::You) {
                filter.zone = None;
                filter.owner = None;
                format!("{} you own in exile", describe_for_each_filter(&filter))
            } else { describe_for_each_filter(&filter) };
            return format!("Remove {phrase} from each {noun}");
        }
        // Some plural copy statements lower through a ForEach wrapper even
        // though the contained continuous effect already targets the same
        // complete filter. Rendering both levels produces the redundant
        // "For each ..., each ..." surface.
        if let [inner] = for_each.effects.as_slice() {
            let inner = unwrap_basic_tag_wrappers(inner);
            if let Some(remove) =
                inner.downcast_ref::<crate::effects::RemoveUpToAnyCountersEffect>()
                && matches!(remove.target.unhinted(), ChooseSpec::Iterated)
                && matches!(
                    &remove.max_count,
                    Value::CountersOn(spec, None)
                        if matches!(spec.unhinted(), ChooseSpec::Iterated)
                )
            {
                let mut subject_filter = for_each.filter.clone();
                subject_filter.zone = None;
                let subject = describe_count_filter_value_subject(&subject_filter);
                return format!("Remove all counters from all {subject}");
            }
            if let Some(apply) = inner.downcast_ref::<crate::effects::ApplyContinuousEffect>()
                && apply.runtime_modifications.iter().any(|modification| {
                    matches!(
                        modification,
                        crate::effects::continuous::RuntimeModification::CopyOf { .. } | crate::effects::continuous::RuntimeModification::CopyOfWithAbilities { .. }
                    )
                })
                && matches!(
                    &apply.target,
                    crate::continuous::EffectTarget::Filter(filter) if filter == &for_each.filter
                )
            {
                return describe_effect(inner);
            }
        }
        if let Some(compact) = describe_for_each_double_stat(for_each) {
            return compact;
        }
        if let Some(compact) =
            describe_divided_evenly_x_damage_to_target_opponent_creatures(for_each)
        {
            return compact;
        }
        if let Some(compact) = describe_for_each_iterated_source_damage(for_each) {
            return compact;
        }
        if let Some(compact) = describe_for_each_iterated_damage(for_each, None) {
            return compact;
        }
        if let Some(compact) = describe_for_each_double_counters(for_each) {
            return compact;
        }
        if let Some(compact) = describe_for_each_put_counters_then_untap(for_each) {
            return compact;
        }
        if let Some(compact) = describe_for_each_created_token_attachment(for_each) {
            return compact;
        }
        if let Some(compact) = describe_for_each_created_token_copy_attachment(for_each) {
            return compact;
        }
        if let Some(compact) = describe_for_each_devotion_damage(for_each) {
            return compact;
        }
        if let Some(compact) = describe_for_each_sacrifice_by_controller(for_each) {
            return compact;
        }
        if let Some(compact) = describe_for_each_prevent_combat_damage_unless_pays(for_each) {
            return compact;
        }
        if let Some(compact) = describe_source_and_blocked_creatures_top_library_shuffle(for_each) {
            return compact;
        }
        if let Some(compact) = describe_optional_basic_land_search_effects(&for_each.effects) {
            return compact;
        }
        if let [copy_effect] = for_each.effects.as_slice()
            && let Some(create_copy) = unwrap_tag_wrapped_effect(copy_effect)
                .downcast_ref::<crate::effects::CreateTokenCopyEffect>()
            && (create_copy.exile_at_end_of_combat
                || create_copy.sacrifice_at_next_end_step
                || create_copy.exile_at_next_end_step)
        {
            let mut creation_only = create_copy.clone();
            creation_only.exile_at_end_of_combat = false;
            creation_only.sacrifice_at_next_end_step = false;
            creation_only.exile_at_next_end_step = false;
            let creation = lowercase_first(&describe_effect(&Effect::new(creation_only)));
            let filter_text = describe_for_each_filter(&for_each.filter);
            let distributive_prefix = if for_each.filter.has_for_each_leading_then_surface() {
                "Then for each"
            } else {
                "For each"
            };
            let mut text = format!("{distributive_prefix} {filter_text}, {creation}");
            if create_copy.exile_at_end_of_combat {
                let reference = create_copy
                    .exile_at_end_of_combat_reference_surface
                    .map(|surface| token_copy_reference_text(surface, false))
                    .unwrap_or("those tokens");
                text.push_str(&format!(". Exile {reference} at end of combat"));
            }
            if create_copy.sacrifice_at_next_end_step {
                let reference = create_copy
                    .sacrifice_at_next_end_step_reference_surface
                    .map(|surface| token_copy_reference_text(surface, false))
                    .unwrap_or("those tokens");
                let timing =
                    describe_next_end_step_cleanup_timing(&create_copy.next_end_step_player);
                text.push_str(&format!(
                    ". Sacrifice {reference} at the beginning of {timing}"
                ));
            }
            if create_copy.exile_at_next_end_step {
                let reference = create_copy
                    .exile_at_next_end_step_reference_surface
                    .map(|surface| token_copy_reference_text(surface, false))
                    .unwrap_or("those tokens");
                let timing =
                    describe_next_end_step_cleanup_timing(&create_copy.next_end_step_player);
                text.push_str(&format!(
                    ". Exile {reference} at the beginning of {timing}"
                ));
            }
            return text;
        }
        if let [create_effect] = for_each.effects.as_slice()
            && let Some(create) = unwrap_tag_wrapped_effect(create_effect)
                .downcast_ref::<crate::effects::CreateTokenEffect>()
            && (create.exile_at_end_of_combat
                || create.sacrifice_at_end_of_combat
                || create.sacrifice_at_next_end_step
                || create.exile_at_next_end_step)
        {
            let mut creation_only = create.clone();
            creation_only.exile_at_end_of_combat = false;
            creation_only.sacrifice_at_end_of_combat = false;
            creation_only.sacrifice_at_next_end_step = false;
            creation_only.exile_at_next_end_step = false;
            let creation = lowercase_first(&describe_effect(&Effect::new(creation_only)));
            let filter_text = describe_for_each_filter(&for_each.filter);
            let distributive_prefix = if for_each.filter.has_for_each_leading_then_surface() {
                "Then for each"
            } else {
                "For each"
            };
            let mut text = format!("{distributive_prefix} {filter_text}, {creation}");
            if create.exile_at_end_of_combat {
                text.push_str(". Exile those tokens at end of combat");
            }
            if create.sacrifice_at_end_of_combat {
                text.push_str(". Sacrifice those tokens at end of combat");
            }
            if create.sacrifice_at_next_end_step {
                let timing =
                    describe_next_end_step_cleanup_timing(&create.next_end_step_player);
                text.push_str(&format!(
                    ". Sacrifice those tokens at the beginning of {timing}"
                ));
            }
            if create.exile_at_next_end_step {
                let timing =
                    describe_next_end_step_cleanup_timing(&create.next_end_step_player);
                text.push_str(&format!(
                    ". Exile those tokens at the beginning of {timing}"
                ));
            }
            return text;
        }
        if for_each.effects.len() == 1
            && let Some(put) =
                for_each.effects[0].downcast_ref::<crate::effects::PutCountersEffect>()
            && matches!(put.target, ChooseSpec::Iterated)
            && put.target_count.is_none()
            && !put.distributed
        {
            // A set defined only by a "<verbed> this way" tag back-references
            // the objects the previous sentence just acted on; oracle uses the
            // partitive pronoun ("Put a stun counter on each of them").
            let animated_result = for_each.filter.tagged_constraints.iter().any(|constraint| {
                constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                    && constraint
                        .tag
                        .as_str()
                        .starts_with("animated_creature")
            });
            let captured_attacking_group =
                for_each.filter.tagged_constraints.iter().any(|constraint| {
                    constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                        && constraint.tag.as_str() == ironsmith_core::ATTACKING_GROUP_TAG
                });
            // "Tap up to one target creature ... Put a stun counter on each
            // of those creatures" (Hapatra): the plural-noun surface marks
            // the authored demonstrative, while "each creature tapped this
            // way" keeps the singular noun.
            // "Whenever you attack with two or more creatures, put a +1/+1
            // counter on each of those creatures" (Gideon, the Oathsworn):
            // the iterated set is the triggering event's matched group.
            let triggering_group = matches!(
                for_each.filter.tagged_constraints.as_slice(),
                [constraint] if constraint.tag.as_str() == "triggering"
                    && constraint.relation
                        == crate::filter::TaggedOpbjectRelation::IsTaggedObject
            );
            let those_plural_noun = if !animated_result
                && for_each.filter.has_plural_object_noun_surface()
                && for_each.filter.tagged_constraints.len() == 1
                && (triggering_group
                    || describe_tagged_this_way_action(&for_each.filter) == Some("tapped"))
            {
                let mut noun_filter = for_each.filter.clone();
                noun_filter.zone = None;
                noun_filter.tagged_constraints.clear();
                noun_filter.set_prior_effect_action_surface(None);
                noun_filter.set_plural_object_noun_surface(false);
                let noun = strip_indefinite_article(&noun_filter.description())
                    .trim()
                    .to_string();
                (!noun.is_empty()).then(|| pluralize_noun_phrase(&noun))
            } else {
                None
            };
            let filter_text = if captured_attacking_group {
                "of those creatures".to_string()
            } else if let Some(noun) = those_plural_noun {
                format!("of those {noun}")
            } else if animated_result {
                let mut antecedent = for_each.filter.clone();
                antecedent.zone = None;
                antecedent
                    .card_types
                    .retain(|card_type| *card_type != CardType::Creature);
                antecedent
                    .all_card_types
                    .retain(|card_type| *card_type != CardType::Creature);
                antecedent.tagged_constraints.clear();
                format!(
                    "{} that became a creature this way",
                    describe_for_each_filter(&antecedent)
                )
            } else if this_way_back_reference_filter(&for_each.filter)
                || matches!(&for_each.filter.source_surface, Some(crate::target::SourceReferenceSurface::ThisPermanentType(noun)) if noun == "them")
                // The objects just chosen ("choose up to that many creatures
                // ... Put a stun counter on each of them").
                || matches!(
                    for_each.filter.tagged_constraints.as_slice(),
                    [constraint] if constraint.tag.as_str() == "__it__"
                        && constraint.relation
                            == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                        && (ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                            tagged_constraints: Vec::new(),
                            union_surface: Default::default(),
                            ..ironsmith_core::filter_model::ObjectFilterFields::from(for_each.filter.clone())
                        })) == ObjectFilter::default()
                )
            {
                "of them".to_string()
            } else {
                describe_for_each_filter(&for_each.filter)
            };
            // "a +1/+1 counter on each of them for every three cards in
            // your graveyard" (Recursive Recruitment).
            if let Value::DividedRoundedDown(counted, divisor) = put.amount.unhinted()
                && let Value::Count(counted_filter) = counted.unhinted()
                && *divisor >= 2
                && let Some(divisor_word) = number_word(*divisor)
            {
                return format!(
                    "Put {} on each {filter_text} for every {divisor_word} {}",
                    describe_put_counter_phrase(&Value::Fixed(1), put.counter_type),
                    describe_count_filter_value_subject(counted_filter)
                );
            }
            // "For each creature you control with power greater than that
            // creature's base power, put a number of +1/+1 counters on that
            // creature equal to the difference." (Sovereign Okinec Ahau): the
            // amount is |power - base power| of the iterated object.
            if let Value::Scaled(inner, -1) = put.amount.unhinted()
                && let Value::Min(left, right) = inner.unhinted()
                && let Value::Add(power, negated_base) = left.unhinted()
                && let Value::Add(base, negated_power) = right.unhinted()
                && matches!(power.unhinted(), Value::PowerOf(spec) if matches!(**spec, ChooseSpec::Iterated))
                && matches!(base.unhinted(), Value::BasePowerOf(spec) if matches!(**spec, ChooseSpec::Iterated))
                && matches!(negated_base.unhinted(), Value::Scaled(value, -1) if value.unhinted() == base.unhinted())
                && matches!(negated_power.unhinted(), Value::Scaled(value, -1) if value.unhinted() == power.unhinted())
                && for_each.filter.card_types.as_slice() == [CardType::Creature]
            {
                // The base-power comparison names the iterand ("that
                // creature's base power"), so it is built here from the
                // filter's flag rather than the filter's own "its".
                let mut without_base = for_each.filter.clone();
                let mut compares_base =
                    std::mem::take(&mut without_base.power_greater_than_base_power);
                if without_base.power_comparison_to_base
                    == Some(crate::effect::ValueComparisonOperator::GreaterThan)
                {
                    without_base.power_comparison_to_base = None;
                    compares_base = true;
                }
                let mut subject = describe_for_each_filter(&without_base);
                if compares_base {
                    subject.push_str(" with power greater than that creature's base power");
                }
                return format!(
                    "For each {subject}, put a number of {} counters on that creature equal to the difference",
                    describe_counter_type(put.counter_type)
                );
            }
            if let Some((counter_text, where_x)) =
                describe_counter_count_with_where_x(&put.amount, put.counter_type)
            {
                return format!(
                    "Put {counter_text} on each {filter_text}, where X is {where_x}"
                );
            }
            return format!(
                "Put {} on each {}",
                describe_put_counter_phrase(&put.amount, put.counter_type),
                filter_text
            );
        }
        // "Look at the top five cards of your library. For each card, put
        // that card into your graveyard unless ..." (Moonlight Bargain): the
        // iteration covers exactly the looked-at cards still in the library.
        if let [constraint] = for_each.filter.tagged_constraints.as_slice()
            && constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
            && (crate::cards::is_sentence_helper_tag(constraint.tag.as_str(), "revealed")
                || crate::cards::is_sentence_helper_tag(constraint.tag.as_str(), "looked"))
            && for_each.filter.zone == Some(Zone::Library)
            && {
                let mut bare = for_each.filter.clone();
                bare.tagged_constraints.clear();
                bare.zone = None;
                bare == ObjectFilter::default()
            }
        {
            let effect_text = describe_effect_list(&for_each.effects);
            let effect_text = lowercase_first(effect_text.trim());
            let effect_text = effect_text
                .strip_prefix("put it ")
                .map(|rest| format!("put that card {rest}"))
                .unwrap_or(effect_text);
            return format!("For each card, {effect_text}");
        }
        if let Some(subject) = describe_for_each_tagged_this_way_subject(&for_each.filter) {
            let mut effect_text = describe_effect_list(&for_each.effects);
            if for_each.filter.set_quantifier_surface()
                == Some(ironsmith_core::SetQuantifierSurface::Those)
                && for_each.filter.has_explicit_card_noun()
                && let Some(rest) = effect_text
                    .strip_prefix("Put it ")
                    .or_else(|| effect_text.strip_prefix("put it "))
            {
                effect_text = format!("put that card {rest}");
            }
            if subject.ends_with(" tapped this way")
                && let Some(action) = effect_text.strip_prefix("that object ")
                && let Some(iterated_subject) = subject.strip_prefix("For each ")
            {
                return format!("Each {iterated_subject} {action}");
            }
            if subject == "For each land destroyed this way"
                && effect_text.contains("basic land card")
                && effect_text.contains("For each tagged 'searched' object")
                && effect_text.contains("put them onto the battlefield")
            {
                return "For each land destroyed this way, its controller may search their library for a basic land card and put it onto the battlefield".to_string();
            }
            return format!("{subject}, {effect_text}");
        }
        if for_each.effects.len() == 1
            && let Some(gain_control) =
                for_each.effects[0].downcast_ref::<crate::effects::GainControlEffect>()
            && matches!(gain_control.target, ChooseSpec::Iterated)
        {
            let filter_text = describe_for_each_filter(&for_each.filter);
            return format!(
                "Gain control of each {} {}",
                filter_text,
                describe_until(&gain_control.duration)
            );
        }
        if for_each.effects.len() == 1 {
            let deal = if let Some(deal) =
                for_each.effects[0].downcast_ref::<crate::effects::DealDamageEffect>()
            {
                Some(deal)
            } else if let Some(tagged) =
                for_each.effects[0].downcast_ref::<crate::effects::TaggedEffect>()
            {
                tagged
                    .effect
                    .downcast_ref::<crate::effects::DealDamageEffect>()
            } else {
                None
            };
            if let Some(deal) = deal
                && matches!(deal.target, ChooseSpec::Iterated)
            {
                let effect_text = describe_effect_list(&for_each.effects);
                let replacements = [
                    " to that object",
                    " to that creature",
                    " to that permanent",
                    " to that artifact",
                    " to that enchantment",
                    " to that land",
                    " to that spell",
                    " to that card",
                ];
                if let Some(suffix) = replacements
                    .iter()
                    .find(|suffix| effect_text.ends_with(**suffix))
                {
                    let subject_text = effect_text.trim_end_matches(*suffix);
                    let filter_text = strip_battlefield_zone_suffix(describe_for_each_filter(
                        &for_each.filter,
                    ));
                    return format!("{subject_text} to each {filter_text}");
                }
            }
        }
        // Battlefield is the implicit zone for an iterated permanent noun
        // ("For each land, ..."); the explicit suffix belongs to count
        // surfaces ("for each creature on the battlefield").
        let filter_text =
            strip_battlefield_zone_suffix(describe_for_each_filter(&for_each.filter));
        // Inside an explicit per-object loop, the generic object reference is
        // unambiguously the current iterand. Keep this scoped to ForEachObject:
        // outside a loop, "that object" can be the only clear antecedent.
        let opens_with_flip = for_each.effects.first().is_some_and(|first| {
            structural_unwrap_render_wrappers(first)
                .downcast_ref::<crate::effects::FlipCoinEffect>()
                .is_some()
        });
        let effect_text = with_iterand_pronoun(|| {
            if opens_with_flip {
                with_iterand_reference_noun(
                    describe_iterated_object_reference_noun(&for_each.filter),
                    || describe_effect_list(&for_each.effects),
                )
            } else {
                describe_effect_list(&for_each.effects)
            }
        });
        // "each blocking creature is sacrificed by its controller" (Tide of
        // War): every iterand is sacrificed by its own controller.
        if effect_text
            .trim_end_matches('.')
            .eq_ignore_ascii_case("its controller sacrifices it")
        {
            return format!("Each {filter_text} is sacrificed by its controller");
        }
        // A loop over exactly a previously named set (the tokens just
        // created, the objects that triggered the ability) with no further
        // qualification: "For each of them, ..." (Invoke the Ancients,
        // Kambal). The bare filter has no noun of its own.
        if let [constraint] = for_each.filter.tagged_constraints.as_slice()
            && constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
            // The generic "it" back-reference keeps its noun ("For each
            // card", Sylvan Library).
            && constraint.tag.as_str() != "__it__"
            // "for each card exiled with it" (Unidentified Hovership) names
            // the source's exile pool, not a just-named set.
            && constraint.tag.as_str() != crate::tag::SOURCE_EXILED_TAG
            && {
                let mut bare = for_each.filter.clone();
                bare.tagged_constraints.clear();
                // CR 110.4c: a battlefield zone is the authored noun
                // "permanent" ("For each permanent chosen this way").
                if bare.zone != Some(Zone::Battlefield) {
                    bare.zone = None;
                }
                bare == ObjectFilter::default()
            }
        {
            return format!("For each of them, {}", lowercase_first(&effect_text));
        }
        return format!(
            "For each {}, {}",
            filter_text,
            lowercase_first(&effect_text)
        );
    }
    if let Some(for_each_tagged) = effect.downcast_ref::<crate::effects::ForEachTaggedEffect>() {
        if exiled_this_way_suspend_grant_base(effect).is_some() {
            return "Each card exiled this way that doesn't have suspend gains suspend".to_string();
        }
        // "... until they reveal a creature card. Put that card onto the
        // battlefield under your control." (Curse of Unbinding): the loop over
        // a consult's single matched card names that card, not a collection.
        if crate::cards::is_sentence_helper_tag(for_each_tagged.tag.as_str(), "consult_match")
            && !is_plural_reference_tag(&for_each_tagged.tag)
            && let [moved] = for_each_tagged.effects.as_slice()
            && let Some(move_to_zone) = moved.downcast_ref::<crate::effects::MoveToZoneEffect>()
            && move_to_zone.zone == Zone::Battlefield
            && matches!(move_to_zone.target, ChooseSpec::Iterated)
        {
            return describe_effect(moved);
        }
        // "For each of those permanents, choose a different opponent. Each
        // opponent gains control of the permanent for which they were
        // chosen." (Dack Fayden, Helping Hand): the per-object choice
        // accumulates its picks, so every opponent is chosen at most once.
        if let [choose_effect, control_effect] = for_each_tagged.effects.as_slice()
            && let Some(choose) = structural_unwrap_render_wrappers(choose_effect)
                .downcast_ref::<crate::effects::ChoosePlayerEffect>()
            && choose.chooser == PlayerFilter::You
            && choose.filter == PlayerFilter::Opponent
            && choose.accumulate_into.is_some()
            && !choose.random
            && choose.excluded_tags.is_empty()
            && let Some(apply) = structural_unwrap_render_wrappers(control_effect)
                .downcast_ref::<crate::effects::ApplyContinuousEffect>()
            && apply.until == Until::Forever
            && apply.condition.is_none()
            && apply.modification.is_none()
            && apply.additional_modifications.is_empty()
            && matches!(apply.target_spec.as_ref().map(ChooseSpec::base), Some(ChooseSpec::Iterated))
            && matches!(
                apply.runtime_modifications.as_slice(),
                [crate::effects::continuous::RuntimeModification::ChangeControllerToPlayer(
                    PlayerFilter::TaggedPlayer(tag)
                )] if *tag == choose.tag
            )
        {
            return "For each of those permanents, choose a different opponent. Each opponent gains control of the permanent for which they were chosen".to_string();
        }
        // A result-set loop may keep a last-known-information predicate in its
        // executable body so that, for example, tokens destroyed alongside
        // nontoken creatures are still destroyed but do not contribute to the
        // follow-up action.  When that predicate is the sole gate on the
        // current iterand, fold its typed filter into the Oracle subject rather
        // than exposing the implementation as "for each ..., if it was ...".
        if let [conditional_effect] = for_each_tagged.effects.as_slice()
            && let Some(conditional) = structural_unwrap_render_wrappers(conditional_effect)
                .downcast_ref::<crate::effects::ConditionalEffect>()
            && conditional.surface == ironsmith_core::ConditionalSurface::LeadingIf
            && conditional.if_false.is_empty()
            && let Condition::TaggedObjectMatchedLastKnown(iterated_tag, filter) =
                &conditional.condition
            && iterated_tag.as_str() == "__it__"
            && !conditional.if_true.is_empty()
        {
            let qualified_filter = filter.clone().match_tagged(
                for_each_tagged.tag.clone(),
                crate::filter::TaggedOpbjectRelation::IsTaggedObject,
            );
            if let Some(subject) = describe_for_each_tagged_this_way_subject(&qualified_filter) {
                if let Some(rendered) = describe_for_each_exiled_controller_search_put_shuffle(
                    &subject,
                    &conditional.if_true,
                ) {
                    return rendered;
                }
                let body = describe_effect_list(&conditional.if_true);
                let mut rendered = format!("{subject}, {}", lowercase_first(&body));
                if subject == "For each creature card put into a graveyard this way"
                {
                    rendered.push_str(
                        ". (To mill a card, a player puts the top card of their library into their graveyard.)",
                    );
                }
                return rendered;
            }
            // "For each nonland card revealed this way" (Parley): the public
            // reveal tag carries no tagged-constraint provenance, so fold the
            // gate's typed card filter into the "revealed this way" subject.
            if this_way_action_from_tag(&for_each_tagged.tag) == Some("revealed") {
                let mut noun_filter = filter.clone();
                noun_filter.zone = None;
                let description = noun_filter.description();
                let noun = strip_indefinite_article(description.trim()).trim().to_string();
                if noun.ends_with("card")
                    && !noun.contains("this way")
                    && !noun.contains(" that ")
                    && !noun.contains(" it")
                {
                    let body = describe_effect_list(&conditional.if_true);
                    return format!(
                        "For each {noun} revealed this way, {}",
                        lowercase_first(&body)
                    );
                }
            }
        }
        if for_each_tagged.tag.as_str().starts_with("searched")
            && for_each_tagged.effects.len() == 1
            && let Some(put) = for_each_tagged.effects[0]
                .downcast_ref::<crate::effects::PutOntoBattlefieldEffect>()
            && matches!(&put.target, ChooseSpec::Tagged(tag) if tag == &for_each_tagged.tag)
            && !put.tapped
        {
            return "put it onto the battlefield".to_string();
        }
        if let Some(compact) = describe_for_each_tagged_optional_basic_land_search(for_each_tagged)
        {
            return compact;
        }
        if let Some(compact) = describe_for_each_tagged_shuffle_into_owner_library(for_each_tagged)
        {
            return compact;
        }
        if let Some(compact) = describe_for_each_tagged_created_token_attachment(for_each_tagged) {
            return compact;
        }
        // "Put all land cards revealed this way into your hand and the rest
        // into your graveyard." (Mulch): a revealed-set loop whose sole body
        // routes each matching iterand to hand and every other to graveyard.
        {
            let tag = for_each_tagged.tag.as_str();
            let plain_iterated_move = |effect: &Effect, zone: Zone| {
                structural_unwrap_render_wrappers(effect)
                    .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
                    .is_some_and(|moved| {
                        (matches!(moved.target.base(), ChooseSpec::Iterated)
                            || matches!(moved.target.base(), ChooseSpec::Tagged(t) if t.as_str() == "__it__"))
                            && moved.zone == zone
                            && !moved.to_top
                            && moved.library_order.is_none()
                    })
            };
            if (tag.starts_with("revealed_")
                || tag.contains("revealed_this_way")
                || crate::cards::is_sentence_helper_tag(tag, "revealed"))
                && let [conditional_effect] = for_each_tagged.effects.as_slice()
                && let Some(conditional) = structural_unwrap_render_wrappers(conditional_effect)
                    .downcast_ref::<crate::effects::ConditionalEffect>()
                && let Condition::TaggedObjectMatches(iterated_tag, filter) = &conditional.condition
                && iterated_tag.as_str() == "__it__"
                && let [to_hand] = conditional.if_true.as_slice()
                && let [to_graveyard] = conditional.if_false.as_slice()
                && plain_iterated_move(to_hand, Zone::Hand)
                && plain_iterated_move(to_graveyard, Zone::Graveyard)
            {
                let mut card = filter.clone();
                card.zone = None;
                let description = card.description();
                let description = strip_indefinite_article(description.trim());
                let description = match description.strip_prefix("permanent ") {
                    Some(rest) => format!("card {rest}"),
                    None => describe_revealed_selection_with_cards(description),
                };
                let plural = pluralize_noun_phrase(&description);
                if !plural.is_empty() && !plural.contains("this way") {
                    return format!(
                        "Put all {plural} revealed this way into your hand and the rest into your graveyard"
                    );
                }
            }
        }
        // "That player puts the rest of the revealed cards into their
        // graveyard" (Curse of Unbinding, Thought Dissector): every revealed
        // card except the one identified by another tag (the consulted
        // match) moves; the exclusion is identity, not a type check. The
        // revealed cards come from one player's library, so their owner's
        // graveyard is that player's.
        if crate::cards::is_sentence_helper_tag(for_each_tagged.tag.as_str(), "revealed")
            && let [conditional_effect] = for_each_tagged.effects.as_slice()
            && let Some(conditional) = structural_unwrap_render_wrappers(conditional_effect)
                .downcast_ref::<crate::effects::ConditionalEffect>()
            && let Condition::TaggedObjectMatches(iterated_tag, filter) = &conditional.condition
            && iterated_tag.as_str() == "__it__"
            && let [constraint] = filter.tagged_constraints.as_slice()
            && constraint.relation == crate::filter::TaggedOpbjectRelation::SameStableId
            && (ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                tagged_constraints: Vec::new(),
                ..ironsmith_core::filter_model::ObjectFilterFields::from(filter.clone())
            })) == ObjectFilter::default()
            && conditional.if_true.is_empty()
            && let [rest_move] = conditional.if_false.as_slice()
            && let Some(moved) = structural_unwrap_render_wrappers(rest_move)
                .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
            && matches!(moved.target.base(), ChooseSpec::Iterated)
            && moved.remainder_surface == Some(ironsmith_core::LibraryRemainderSurface::Rest)
            && moved.zone == Zone::Graveyard
        {
            return "Put the rest of the revealed cards into their graveyard".to_string();
        }
        // "reveals cards ... until they reveal a creature card. Put that card
        // onto the battlefield" (Curse of Unbinding): the consulted match is
        // one card, so its move needs no per-object loop surface.
        if crate::cards::is_sentence_helper_tag(for_each_tagged.tag.as_str(), "consult_match")
            && let [moved_effect] = for_each_tagged.effects.as_slice()
            && let Some(moved) = structural_unwrap_render_wrappers(moved_effect)
                .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
            && matches!(moved.target.base(), ChooseSpec::Iterated)
        {
            let rendered = describe_effect_list(&for_each_tagged.effects);
            if rendered.to_ascii_lowercase().contains("that card") {
                return capitalize_first(rendered.trim().trim_end_matches('.'));
            }
        }
        if for_each_tagged.tag.as_str().starts_with("targeted_")
            && for_each_tagged.effects.len() == 1
            && let Some(villainous) =
                for_each_tagged.effects[0].downcast_ref::<crate::effects::VillainousChoiceEffect>()
        {
            return format!(
                "For each of them, {}",
                describe_villainous_choice(villainous)
            );
        }
        let tag = for_each_tagged.tag.as_str();
        // "... and copy them. You may cast any number of the copies without
        // paying their mana costs": one optional free copy-cast per card of
        // the exiled set.
        // "Copy those cards. Cast the copies if able without paying their
        // mana costs": a mandatory free copy-cast of every card of a
        // coordinated multi-target exile.
        if tag
            .strip_prefix("__sentence_helper_exiled_aggregate_")
            .is_some_and(|suffix| {
                !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit())
            })
            && let [cast_effect] = for_each_tagged.effects.as_slice()
            && let Some(cast) = cast_effect.downcast_ref::<crate::effects::CastTaggedEffect>()
            && *cast
                == crate::effects::CastTaggedEffect::new("__it__", PlayerFilter::You)
                    .as_copy()
                    .without_paying_mana_cost()
        {
            return "Copy those cards. Cast the copies if able without paying their mana costs"
                .to_string();
        }
        if crate::cards::is_sentence_helper_tag(tag, "exiled")
            && is_optional_free_copy_cast_of_iterated(&for_each_tagged.effects)
        {
            return "Copy them. You may cast any number of the copies without paying their mana costs".to_string();
        }
        // "When you cycle this card, shuffle it into your library from your
        // graveyard." (Yidaro, Wandering Monster): the triggering card moves
        // into its owner's library, which is then shuffled.
        if tag == "triggering"
            && let [move_effect, shuffle_effect] = for_each_tagged.effects.as_slice()
            && let Some(moved) = structural_unwrap_render_wrappers(move_effect)
                .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
            && matches!(moved.target, ChooseSpec::Iterated)
            && moved.zone == Zone::Library
            && !moved.to_top
            && moved.library_order.is_none()
            && let Some(shuffle) = shuffle_effect.downcast_ref::<crate::effects::ShuffleLibraryEffect>()
            && shuffle.player == PlayerFilter::You
            && shuffle.target_spec.is_none()
        {
            return "Shuffle it into your library".to_string();
        }
        // "The owners of those cards shuffle them into their libraries."
        // (Those Old Scientists): each target moves into its owner's
        // library, which is then shuffled (CR 701.24).
        if tag.starts_with("targeted")
            && let [move_effect, shuffle_effect] = for_each_tagged.effects.as_slice()
            && let Some(moved) = structural_unwrap_render_wrappers(move_effect)
                .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
            && matches!(moved.target, ChooseSpec::Iterated)
            && moved.zone == Zone::Library
            && !moved.to_top
            && moved.library_order.is_none()
            && moved.entry_modifications.is_empty()
            && let Some(shuffle) = structural_unwrap_render_wrappers(shuffle_effect)
                .downcast_ref::<crate::effects::ShuffleLibraryEffect>()
            && matches!(shuffle.player, PlayerFilter::OwnerOf(_))
            && shuffle.target_spec.is_none()
        {
            return "The owners of those cards shuffle them into their libraries".to_string();
        }
        // One searched card: the loop has a single iterand, so its body is
        // the plain instruction coordinated with the search, whose subject
        // it shares ("you may search ... for a Shrine card and put it onto
        // the battlefield").
        if let Some(searcher) = single_card_search_chooser(&for_each_tagged.tag) {
            let body = for_each_tagged
                .effects
                .iter()
                .map(|effect| {
                    match effect.downcast_ref::<crate::effects::MoveToZoneEffect>() {
                        Some(moved) if moved.actor_surface.as_ref() == Some(&searcher) => {
                            let mut shared = moved.clone();
                            shared.actor_surface = None;
                            Effect::new(shared)
                        }
                        _ => effect.clone(),
                    }
                })
                .collect::<Vec<_>>();
            return describe_effect_list(&body);
        }
        let subject = if tag == crate::tag::SURVEIL_KEPT_ON_TOP_TAG {
            "For each card you put on top of your library".to_string()
        } else if tag.starts_with("destroyed_")
            || crate::cards::is_sentence_helper_tag(tag, "destroyed")
        {
            "For each object destroyed this way".to_string()
        } else if tag.starts_with("exiled_") || crate::cards::is_sentence_helper_tag(tag, "exiled")
        {
            "For each object exiled this way".to_string()
        } else if tag.starts_with("revealed_")
            || tag.contains("revealed_this_way")
            || crate::cards::is_sentence_helper_tag(tag, "revealed")
        {
            "For each card revealed this way".to_string()
        } else if tag.starts_with("looked_")
            || tag.contains("looked_this_way")
            || crate::cards::is_sentence_helper_tag(tag, "looked")
        {
            "For each card looked at this way".to_string()
        } else if tag.starts_with("chosen_")
            || tag.contains("chosen_this_way")
            || crate::cards::is_sentence_helper_tag(tag, "chosen")
        {
            "For each card chosen this way".to_string()
        } else if tag.starts_with("searched_")
            || tag.contains("searched_this_way")
            || crate::cards::is_sentence_helper_tag(tag, "searched")
        {
            "For each card searched for this way".to_string()
        } else if tag.starts_with("sacrificed_")
            || crate::cards::is_sentence_helper_tag(tag, "sacrificed")
        {
            "For each object sacrificed this way".to_string()
        } else if tag == crate::tag::SOURCE_EXILED_TAG
            || tag.starts_with("exiled_")
            || crate::cards::is_sentence_helper_tag(tag, "exiled")
        {
            let noun = source_exiled_this_way_noun().unwrap_or_else(|| "card".to_string());
            format!("For each {noun} exiled this way")
        } else if tag == crate::effects::VOTED_OBJECTS_TAG {
            "For each object with one or more votes".to_string()
        } else if let Some(action) = this_way_action_from_tag(&for_each_tagged.tag) {
            let noun = if matches!(action, "milled" | "revealed" | "discarded" | "exiled") {
                "card"
            } else {
                "object"
            };
            format!("For each {noun} {action} this way")
        } else {
            // Tags are internal referents, never an oracle-text surface. When
            // no action provenance is available, retain the collection
            // relationship without exposing the implementation marker.
            "For each of those objects".to_string()
        };
        return format!(
            "{subject}, {}",
            lowercase_first(&describe_effect_list(&for_each_tagged.effects))
        );
    }
    if let Some(designation) = effect.downcast_ref::<crate::effects::AscendEffect>() {
        if !designation.descriptive { return "Ascend".to_string(); }
        if !designation.history_requirements.is_empty() { return format!("If you {}, you are in your {} for the rest of the game", designation.history_requirements.iter().map(|requirement| requirement.clause()).collect::<Vec<_>>().join(", "), designation.named_designation.as_deref().unwrap_or("designation")); }
        return format!("If you control {} or more {}, you {} for the rest of the game", designation.minimum, if designation.historic_only { "artifacts, legendaries, and/or Sagas" } else if designation.tapped_only { "tapped permanents" } else { "permanents" }, if let Some(name) = &designation.named_designation { format!("are in your {name}") } else if designation.enduring_story { "have an enduring story".into() } else { "get the city's blessing".into() });
    }
    if effect.downcast_ref::<crate::effects::ForPlayersEffect>().is_some()
        && let Some(text) = super::effect_lists::describe_each_player_blights(
            std::slice::from_ref(effect),
        )
    {
        return text;
    }
    // "each creature you control attacking a player gets +1/+0 until end of
    // turn for each creature that player controls" (Jurin, Leading the
    // Charge): a per-attacked-player pump reads as one sentence over the
    // creatures attacking "a player", with "that player" bound per attacker.
    if let Some(for_players) = effect.downcast_ref::<crate::effects::ForPlayersEffect>()
        && for_players.filter == PlayerFilter::Any
        && !for_players.starting_with_controller
        && !for_players.stop_after_first_happened
        && let [inner] = for_players.effects.as_slice()
    {
        let rebind = |apply: &crate::effects::ApplyContinuousEffect| {
            let crate::continuous::EffectTarget::Filter(filter) = &apply.target else {
                return None;
            };
            if !filter.attacking_player_only
                || filter.attacking_player_or_planeswalker_controlled_by
                    != Some(PlayerFilter::IteratedPlayer)
            {
                return None;
            }
            let mut apply = apply.clone();
            if let crate::continuous::EffectTarget::Filter(filter) = &mut apply.target {
                filter.attacking_player_or_planeswalker_controlled_by = Some(PlayerFilter::Any);
            }
            Some(apply)
        };
        if let Some(tagged) = inner.downcast_ref::<crate::effects::TaggedEffect>()
            && let Some(apply) = tagged.effect.downcast_ref::<crate::effects::ApplyContinuousEffect>()
            && let Some(apply) = rebind(apply)
        {
            let mut tagged = tagged.clone();
            tagged.effect = Box::new(Effect::new(apply));
            return describe_effect(&Effect::new(tagged));
        }
        if let Some(apply) = inner.downcast_ref::<crate::effects::ApplyContinuousEffect>()
            && let Some(apply) = rebind(apply)
        {
            return describe_effect(&Effect::new(apply));
        }
    }
    if let Some(for_players) = effect.downcast_ref::<crate::effects::ForPlayersEffect>() {
        if let Some(text) = describe_each_player_returns_owned_source_exiled_cards(for_players) {
            return text;
        }
        // "you may cast a spell from each opponent's graveyard without paying
        // its mana cost. If a spell cast this way would be put into a
        // graveyard, exile it instead." (Jetsam): per opponent, an optional
        // nonland card chosen from that player's graveyard, cast, and its
        // spell's graveyard destination replaced.
        if for_players.filter == PlayerFilter::Opponent
            && !for_players.starting_with_controller
            && !for_players.stop_after_first_happened
            && let [choose, cast, rider] = for_players.effects.as_slice()
            && let Some(choose) = choose.downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && choose.chooser == PlayerFilter::You
            && choose.count.min == 0
            && choose.count.max == Some(1)
            && !choose.is_search
            && {
                let mut pool = crate::target::ObjectFilter::default();
                pool.zone = Some(Zone::Graveyard);
                pool.owner = Some(PlayerFilter::IteratedPlayer);
                pool.excluded_card_types = vec![CardType::Land];
                choose.filter == pool
            }
            && let Some(cast) = cast
                .downcast_ref::<crate::effects::WithIdEffect>()
                .map(|with_id| &*with_id.effect)
                .or(Some(cast))
            && let Some(may) = cast.downcast_ref::<crate::effects::MayEffect>()
            && matches!(may.decider, None | Some(PlayerFilter::You))
            && let [tagged_cast] = may.effects.as_slice()
            && let Some(tagged_cast) = tagged_cast
                .downcast_ref::<crate::effects::TaggedEffect>()
                .map(|tagged| &*tagged.effect)
                .or(Some(tagged_cast))
            && let Some(cast) = tagged_cast.downcast_ref::<crate::effects::CastTaggedEffect>()
            && cast.tag == choose.tag
            && cast.player == PlayerFilter::You
            && !cast.allow_land
            && !cast.as_copy
            && cast.additional_mana_cost.is_none()
            && cast.alternative_cost.is_none()
            && let Some(rider) = rider.downcast_ref::<crate::effects::IfEffect>()
            && rider.else_.is_empty()
            && let [replacement] = rider.then.as_slice()
            && let Some(replacement) =
                replacement.downcast_ref::<crate::effects::RegisterFutureZoneReplacementEffect>()
            && replacement.cast_this_way_surface
            && replacement.to_zone == Some(Zone::Graveyard)
            && replacement.replacement_zone == Zone::Exile
        {
            let free = if cast.without_paying_mana_cost {
                " without paying its mana cost"
            } else {
                ""
            };
            return format!(
                "you may cast a spell from each opponent's graveyard{free}. If a spell cast this way would be put into a graveyard, exile it instead"
            );
        }
        // "they lose life equal to the number they guessed and you draw a
        // card" (The Toymaker's Trap): the iteration ranges over the players
        // whose guess the preceding condition named, so they are "they".
        if let PlayerFilter::TaggedPlayer(tag) = &for_players.filter
            && (*tag == ironsmith_core::player_guess_tag(false)
                || *tag == ironsmith_core::player_guess_tag(true))
            && !for_players.starting_with_controller
            && !for_players.stop_after_first_happened
            && let [body] = for_players.effects.as_slice()
            && let Some(sequence) = body.downcast_ref::<crate::effects::SequenceEffect>()
            && sequence.surface == ironsmith_core::SequenceSurface::Coordinated
            && sequence.result_label.is_none()
            && let [lose, rest @ ..] = sequence.effects.as_slice()
            && let Some(lose) = lose.downcast_ref::<crate::effects::LoseLifeEffect>()
            && matches!(lose.player, ChooseSpec::Player(PlayerFilter::IteratedPlayer))
            && matches!(
                lose.amount.unhinted(),
                Value::PlayersChosenNumberExtreme { highest: true, guess: true }
            )
        {
            let mut clauses = vec!["they lose life equal to the number they guessed".to_string()];
            for effect in rest {
                let text = describe_effect(effect);
                let text = text.trim().trim_end_matches('.');
                if text.is_empty() || text.contains(". ") {
                    clauses.clear();
                    break;
                }
                let text = lowercase_first(text);
                // The subject changes from "they" back to you.
                let text = if effect
                    .downcast_ref::<crate::effects::DrawCardsEffect>()
                    .is_some_and(|draw| draw.player == PlayerFilter::You)
                    && !text.starts_with("you ")
                {
                    format!("you {text}")
                } else {
                    text
                };
                clauses.push(text);
            }
            if !clauses.is_empty() {
                return join_with_and(&clauses);
            }
        }
        // "Each opponent loses all counters" (Final Act): each iterated
        // player loses every counter they have (CR 122.1).
        if !for_players.starting_with_controller
            && !for_players.stop_after_first_happened
            && let [body] = for_players.effects.as_slice()
            && let Some(remove) = structural_unwrap_render_wrappers(body)
                .downcast_ref::<crate::effects::RemoveUpToAnyCountersEffect>()
            && !remove.up_to
            && matches!(remove.target.unhinted(), ChooseSpec::Player(PlayerFilter::IteratedPlayer))
            && let Value::CountersOn(counted, None) = remove.max_count.unhinted()
            && matches!(counted.unhinted(), ChooseSpec::EachPlayer(PlayerFilter::IteratedPlayer))
        {
            return format!(
                "Each {} loses all counters",
                strip_leading_article(&describe_for_each_player_filter(&for_players.filter))
            );
        }
        if let Some(compact) = describe_turn_order_opponent_unchosen_choice(for_players) {
            return compact;
        }
        if let Some(compact) = describe_for_players_exile_top_then_play_own(for_players) {
            return compact;
        }
        // "Each player who received no votes may put ..." (Círdan the
        // Shipwright): a per-player branch gated on that player's own tally
        // being zero names the qualifying players directly.
        if for_players.filter == PlayerFilter::Any
            && !for_players.starting_with_controller
            && !for_players.stop_after_first_happened
            && let [conditional_effect] = for_players.effects.as_slice()
            && let Some(conditional) =
                conditional_effect.downcast_ref::<crate::effects::ConditionalEffect>()
            && conditional.if_false.is_empty()
            && let crate::effect::Condition::ValueComparison {
                left: Value::PlayerVoteCount(PlayerFilter::IteratedPlayer),
                operator: crate::effect::ValueComparisonOperator::Equal,
                right: Value::Fixed(0),
            } = &conditional.condition
            && let [action] = conditional.if_true.as_slice()
        {
            let action_text = describe_effect(action);
            let action_text = action_text.trim().trim_end_matches('.');
            if let Some(predicate) = action_text
                .strip_prefix("that player ")
                .or_else(|| action_text.strip_prefix("That player "))
            {
                return format!("Each player who received no votes {predicate}");
            }
        }
        // "exile a creature or planeswalker card from each graveyard" (King
        // Narfi's Betrayal): one untargeted card from every player's graveyard.
        if for_players.filter == PlayerFilter::Any
            && !for_players.starting_with_controller
            && !for_players.stop_after_first_happened
            && let [exile_effect] = for_players.effects.as_slice()
            && let Some(exile) = exile_effect.downcast_ref::<crate::effects::ExileEffect>()
            && !exile.face_down
            && !exile.turn_face_up
            && let ChooseSpec::WithCount(inner, count) = &exile.spec
            && count.is_single()
            && count.min == 1
            && !count.random
            && let ChooseSpec::Object(filter) = inner.as_ref()
            && filter.zone == Some(Zone::Graveyard)
            && filter.owner == Some(PlayerFilter::IteratedPlayer)
            && filter.controller.is_none()
            && filter.tagged_constraints.is_empty()
        {
            let mut card_filter = filter.clone();
            card_filter.zone = None;
            card_filter.owner = None;
            let description = card_filter.description();
            let noun = strip_leading_article(&description);
            return format!("exile {} from each graveyard", with_indefinite_article(noun));
        }
        // "for each graveyard with an instant or sorcery card in it, exile
        // target instant or sorcery card from that graveyard" (Mysterious
        // Stranger): one target per graveyard holding a qualifying card.
        if let PlayerFilter::OwnsMatchingObject { filter: held } = &for_players.filter
            && held.zone == Some(Zone::Graveyard)
            && held.owner.is_none()
            && held.controller.is_none()
            && held.tagged_constraints.is_empty()
            && !for_players.starting_with_controller
            && !for_players.stop_after_first_happened
            && let [exile_effect] = for_players.effects.as_slice()
            && let Some(exile) = unwrap_basic_tag_wrappers(exile_effect)
                .downcast_ref::<crate::effects::ExileEffect>()
            && !exile.face_down
            && !exile.turn_face_up
            && let ChooseSpec::Target(inner) = &exile.spec
            && let ChooseSpec::Object(target_filter) = inner.as_ref()
            && target_filter.zone == Some(Zone::Graveyard)
            && target_filter.owner == Some(PlayerFilter::IteratedPlayer)
            && target_filter.controller.is_none()
            && target_filter.tagged_constraints.is_empty()
        {
            let mut held_card = held.as_ref().clone();
            held_card.zone = None;
            let held_text = held_card.description();
            let mut target_card = target_filter.clone();
            target_card.zone = None;
            target_card.owner = None;
            let target_text = target_card.description();
            return format!(
                "for each graveyard with {} in it, exile target {} from that graveyard",
                with_indefinite_article(strip_leading_article(&held_text)),
                strip_leading_article(&target_text)
            );
        }
        // "each opponent who didn't discard a nonland card this way loses 3
        // life" (Kroxa): a per-player gate on that player's own result.
        if !for_players.starting_with_controller
            && !for_players.stop_after_first_happened
            && let [gated] = for_players.effects.as_slice()
            && let Some(gated) = gated.downcast_ref::<crate::effects::ConditionalEffect>()
            && matches!(
                &gated.condition,
                crate::effect::Condition::PlayerTaggedObjectMatches {
                    player: PlayerFilter::IteratedPlayer,
                    ..
                }
            )
            && gated.if_true.is_empty()
            && !gated.if_false.is_empty()
        {
            let negated = describe_condition(&crate::effect::Condition::Not(Box::new(
                gated.condition.clone(),
            )));
            let followup = describe_effect_list(&gated.if_false);
            let each_player =
                strip_leading_article(&describe_for_each_player_filter(&for_players.filter))
                    .to_string();
            let positive = describe_condition(&gated.condition);
            let state = negated
                .strip_prefix("that player ")
                .map(str::to_string)
                .or_else(|| {
                    positive
                        .strip_prefix("that player discarded ")
                        .map(|rest| format!("didn't discard {rest}"))
                });
            if let (Some(state), Some(action)) = (
                state,
                followup
                    .strip_prefix("that player ")
                    .or_else(|| followup.strip_prefix("That player ")),
            ) && !action.contains(". ")
            {
                return format!(
                    "Each {each_player} who {state} {}",
                    action.trim_end_matches('.')
                );
            }
        }
        // "any number of target opponents each discard a card. For each of
        // those opponents who didn't discard a card with mana value 4 or
        // greater, draw a card" (Hollow Marauder): each player's discard is
        // followed by a gate on that same player's discarded card.
        if !for_players.starting_with_controller
            && !for_players.stop_after_first_happened
            && matches!(for_players.filter, PlayerFilter::Target(_))
            && let [discard_effect, gated] = for_players.effects.as_slice()
            && let Some(discard) = discard_effect.downcast_ref::<crate::effects::DiscardEffect>()
            && discard.player == PlayerFilter::IteratedPlayer
            && let Some(discard_tag) = discard.tag.as_ref()
            && let Some(gated) = gated.downcast_ref::<crate::effects::ConditionalEffect>()
            && gated.if_false.is_empty()
            && !gated.if_true.is_empty()
            && let crate::effect::Condition::Not(inner) = &gated.condition
            && let crate::effect::Condition::PlayerTaggedObjectMatches {
                player: PlayerFilter::IteratedPlayer,
                tag,
                ..
            } = inner.as_ref()
            && tag == discard_tag
        {
            let mut discard_only = for_players.clone();
            discard_only.effects = vec![discard_effect.clone()];
            let first = describe_effect(&Effect::new(discard_only));
            let positive = describe_condition(inner);
            let followup = describe_effect_list(&gated.if_true);
            let group = match &for_players.filter {
                PlayerFilter::Target(inner_filter) if **inner_filter == PlayerFilter::Opponent => {
                    "those opponents"
                }
                _ => "those players",
            };
            if let Some(discarded) = positive
                .strip_prefix("that player discarded ")
                .map(|rest| rest.trim_end_matches(" this way"))
                && !first.contains(". ")
                && !followup.contains(". ")
            {
                return format!(
                    "{}. For each of {group} who didn't discard {discarded}, {}",
                    first.trim_end_matches('.'),
                    lowercase_first(followup.trim_end_matches('.'))
                );
            }
        }
        // "each defending player divides all creatures without flying they
        // control into a "left" pile and a "right" pile" (Raging River): the
        // pile program chooses the left pile and tags the remainder right.
        if !for_players.starting_with_controller
            && !for_players.stop_after_first_happened
            && let [choose_effect, _, _] = for_players.effects.as_slice()
            && let Some(choose) = choose_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && choose.chooser == PlayerFilter::IteratedPlayer
            && choose.count.min == 0
            && choose.tag.as_str().contains("pile_program_left_pile")
            && choose.filter.controller == Some(PlayerFilter::IteratedPlayer)
            && for_players.effects[1..].iter().all(|effect| {
                effect
                    .downcast_ref::<crate::effects::TagMatchingObjectsEffect>()
                    .is_some()
            })
        {
            let mut divided = choose.filter.clone();
            divided.controller = None;
            divided.zone = None;
            let divided = pluralize_noun_phrase(strip_leading_article(&divided.description()));
            let players = strip_leading_article(&describe_for_each_player_filter(&for_players.filter))
                .to_string();
            return format!(
                "each {players} divides all {divided} they control into a \"left\" pile and a \"right\" pile"
            );
        }
        // "For each opponent who didn't discard two nonland cards this way,
        // you draw a card" (Garruk, Veiled Butcher): a per-player gate on how
        // many of that player's own discarded cards match.
        if !for_players.starting_with_controller
            && !for_players.stop_after_first_happened
            && let [gated] = for_players.effects.as_slice()
            && let Some(gated) = gated.downcast_ref::<crate::effects::ConditionalEffect>()
            && gated.if_true.is_empty()
            && !gated.if_false.is_empty()
            && let crate::effect::Condition::ValueComparison {
                left,
                operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
                right,
            } = &gated.condition
            && let Value::Fixed(count) = right.unhinted()
            && *count >= 2
            && let Value::TaggedSnapshotCount { tag, filter } = left.unhinted()
            && tag.as_str().starts_with("discarded")
            && filter.owner == Some(PlayerFilter::IteratedPlayer)
        {
            let mut noun = filter.clone();
            noun.owner = None;
            noun.zone = None;
            let noun = pluralize_noun_phrase(strip_leading_article(&noun.description()));
            let count_word =
                small_number_word(*count as u32).unwrap_or_else(|| count.to_string());
            let each_player =
                strip_leading_article(&describe_for_each_player_filter(&for_players.filter))
                    .to_string();
            let followup = describe_effect_list(&gated.if_false);
            let followup = followup.trim_end_matches('.');
            let followup = if followup.starts_with("draw ") {
                format!("you {followup}")
            } else {
                followup.to_string()
            };
            return format!(
                "For each {each_player} who didn't discard {count_word} {noun} this way, {followup}"
            );
        }
        // "For each opponent who controlled a creature returned this way, you
        // create ..." (Faerie Slumber Party): a per-player gate on how many of
        // that player's objects the earlier move returned.
        if !for_players.starting_with_controller
            && !for_players.stop_after_first_happened
            && let [gated] = for_players.effects.as_slice()
            && let Some(gated) = gated.downcast_ref::<crate::effects::ConditionalEffect>()
            && gated.if_false.is_empty()
            && !gated.if_true.is_empty()
            && let crate::effect::Condition::ValueComparison {
                left,
                operator: crate::effect::ValueComparisonOperator::GreaterThan,
                right,
            } = &gated.condition
            && matches!(right.unhinted(), Value::Fixed(0))
            && let Value::PriorEffectMetric { query, .. } = left.unhinted()
            && matches!(query.metric, crate::effect::EffectMetric::Count)
            && matches!(query.action, Some(crate::effect::PriorEffectAction::Returned))
            && let Some(filter) = query.filter.as_ref()
            && filter.controller == Some(PlayerFilter::IteratedPlayer)
        {
            let mut noun = filter.clone();
            noun.controller = None;
            noun.zone = None;
            let noun = with_indefinite_article(strip_leading_article(&noun.description()));
            let body = describe_effect_list(&gated.if_true);
            let body = lowercase_first(body.trim().trim_end_matches('.'));
            let each_player =
                strip_leading_article(&describe_for_each_player_filter(&for_players.filter))
                    .to_string();
            if noun.split(' ').count() == 2 {
                return format!(
                    "For each {each_player} who controlled {noun} returned this way, {body}"
                );
            }
        }
        // "each player may pay any amount of mana. Then each player creates a
        // number of 1/1 green Squirrel creature tokens equal to the amount of
        // mana they paid this way" (Liege of the Hollows): each player's own
        // optional X payment counts that player's own tokens.
        if for_players.filter == PlayerFilter::Any
            && !for_players.starting_with_controller
            && !for_players.stop_after_first_happened
            && let [pay_effect, create_effect] = for_players.effects.as_slice()
            && let Some(with_id) = pay_effect.downcast_ref::<crate::effects::WithIdEffect>()
            && let Some(may) = with_id.effect.downcast_ref::<crate::effects::MayEffect>()
            && may.decider == Some(PlayerFilter::IteratedPlayer)
            && let [pay] = may.effects.as_slice()
            && let Some(pay) = pay.downcast_ref::<crate::effects::PayManaEffect>()
            && pay.player == ChooseSpec::Player(PlayerFilter::IteratedPlayer)
            && let Some(create) = create_effect.downcast_ref::<crate::effects::CreateTokenEffect>()
            && create.controller == PlayerFilter::IteratedPlayer
            && matches!(create.count.unhinted(), Value::EffectValue(id) if *id == with_id.id)
        {
            let payment = describe_effect(pay_effect);
            let created = describe_effect(create_effect);
            let created = created.trim().trim_end_matches('.');
            let created = created
                .strip_prefix("that player ")
                .or_else(|| created.strip_prefix("That player "))
                .unwrap_or(created);
            if payment.contains("any amount of mana")
                && let Some(created) = created.strip_suffix(" equal to X")
                && let Some(created) = created
                    .strip_prefix("creates ")
                    .or_else(|| created.strip_prefix("create "))
            {
                return format!(
                    "Each player may pay any amount of mana. Then each player creates {created} equal to the amount of mana they paid this way"
                );
            }
        }
        // "the other chosen player also loses that much life" (Sower of
        // Discord): every chosen player except the damaged one.
        if let PlayerFilter::Excluding { base, excluded } = &for_players.filter
            && matches!(
                base.as_ref(),
                PlayerFilter::TaggedPlayer(tag)
                    if tag.as_str() == crate::tag::SOURCE_CHOSEN_PLAYERS_TAG
            )
            && matches!(excluded.as_ref(), PlayerFilter::DamagedPlayer)
            && let [lose] = for_players.effects.as_slice()
            && let Some(lose) = lose.downcast_ref::<crate::effects::LoseLifeEffect>()
            && matches!(lose.player.unhinted(), ChooseSpec::Player(PlayerFilter::IteratedPlayer))
            && matches!(lose.amount.unhinted(), Value::EventValue(EventValueSpec::Amount))
        {
            return "the other chosen player also loses that much life".to_string();
        }
        // "For each player who chose money, you and that player each create a
        // Treasure token" (Master of Ceremonies): the same token created once
        // by you and once by the iterated player.
        if !for_players.starting_with_controller
            && !for_players.stop_after_first_happened
            && let [yours, theirs] = for_players.effects.as_slice()
            && let Some(yours) = yours.downcast_ref::<crate::effects::CreateTokenEffect>()
            && let Some(theirs) = theirs.downcast_ref::<crate::effects::CreateTokenEffect>()
            && yours.controller == PlayerFilter::You
            && theirs.controller == PlayerFilter::IteratedPlayer
            && {
                // Token blueprints carry per-instance ability ids, so compare
                // the rendered creation with the creator normalized.
                let mut same = theirs.clone();
                same.controller = PlayerFilter::You;
                describe_effect(&Effect::new(same)) == describe_effect(&Effect::new(yours.clone()))
            }
        {
            let token = describe_effect(&Effect::new(yours.clone()));
            let token = token.trim().trim_end_matches('.');
            if let Some(token) = token
                .strip_prefix("Create ")
                .or_else(|| token.strip_prefix("create "))
                && !token.contains(". ")
            {
                let player_filter_text = describe_for_each_player_filter(&for_players.filter);
                let each_player = strip_leading_article(&player_filter_text);
                return format!("For each {each_player}, you and that player each create {token}");
            }
        }
        // "Starting with you, each player chooses an artifact, a creature, and
        // a land from among the permanents controlled by the player to their
        // left" (Grenzo's Rebuttal): one exact single-type choice per type,
        // all from the left neighbor's battlefield permanents.
        if for_players.filter == PlayerFilter::Any
            && !for_players.stop_after_first_happened
            && for_players.effects.len() >= 2
        {
            let nouns = for_players
                .effects
                .iter()
                .map(|effect| {
                    let choose = effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()?;
                    let left_of_iterated = matches!(
                        &choose.filter.controller,
                        Some(PlayerFilter::PlayerToLeftOf(base))
                            if **base == PlayerFilter::IteratedPlayer
                    );
                    if choose.chooser != PlayerFilter::IteratedPlayer
                        || !left_of_iterated
                        || choose.count.min != 1
                        || choose.count.max != Some(1)
                        || choose.count_value.is_some()
                        || choose.is_search
                        || choose.reveal
                        || choose.filter.zone != Some(Zone::Battlefield)
                        || choose.filter.card_types.len() != 1
                        || !choose.filter.subtypes.is_empty()
                        || !choose.filter.tagged_constraints.is_empty()
                    {
                        return None;
                    }
                    let mut plain = choose.filter.clone();
                    plain.controller = None;
                    let noun = plain.description();
                    let noun = strip_leading_article(&noun).to_string();
                    (!noun.contains(' ')).then(|| with_indefinite_article(&noun))
                })
                .collect::<Option<Vec<_>>>();
            if let Some(nouns) = nouns {
                let lead = if for_players.starting_with_controller {
                    "Starting with you, each player"
                } else {
                    "Each player"
                };
                return format!(
                    "{lead} chooses {} from among the permanents controlled by the player to their left",
                    join_with_and(&nouns)
                );
            }
        }
        // "Starting with you, each player chooses a creature." (The Horus
        // Heresy): an ordered choice loop keeps its turn-order lead-in.
        if for_players.starting_with_controller
            && !for_players.stop_after_first_happened
            && for_players.filter == PlayerFilter::Any
        {
            let mut unordered = for_players.clone();
            unordered.starting_with_controller = false;
            let rendered = describe_effect(&Effect::new(unordered));
            if let Some(rest) = rendered.strip_prefix("Each player chooses ") {
                return format!("Starting with you, each player chooses {rest}");
            }
        }
        // "repeat the following process for each opponent in turn order.
        // Reveal the top card of your library. That player may ..."
        // (Protection Racket): an ordered opponent loop whose body is a
        // multi-sentence process.
        if for_players.starting_with_controller
            && !for_players.stop_after_first_happened
            && for_players.filter == PlayerFilter::Opponent
        {
            let mut unordered = for_players.clone();
            unordered.starting_with_controller = false;
            let rendered = describe_effect(&Effect::new(unordered));
            if let Some(body) = rendered
                .strip_prefix("For each opponent, ")
                .or_else(|| rendered.strip_prefix("for each opponent, "))
                && body.contains(". ")
            {
                return format!(
                    "Repeat the following process for each opponent in turn order. {}",
                    capitalize_first(body)
                );
            }
        }
        // "Each player with fewer cards in hand than the player with the most
        // cards in hand draws cards equal to the difference." (Tales of the
        // Ancestors)
        if for_players.filter == PlayerFilter::Any
            && !for_players.starting_with_controller
            && !for_players.stop_after_first_happened
            && let [conditional_effect] = for_players.effects.as_slice()
            && let Some(conditional) =
                conditional_effect.downcast_ref::<crate::effects::ConditionalEffect>()
            && conditional.if_false.is_empty()
            && let Condition::ValueComparison {
                left: Value::CardsInHand(PlayerFilter::IteratedPlayer),
                operator: ironsmith_core::ValueComparisonOperator::LessThan,
                right: Value::MaxCardsInHand(_),
            } = &conditional.condition
            && let [draw_effect] = conditional.if_true.as_slice()
            && let Some(draw) = draw_effect.downcast_ref::<crate::effects::DrawCardsEffect>()
            && draw.player == PlayerFilter::IteratedPlayer
            && {
                let mut layer = &draw.count;
                let mut difference = false;
                while let Value::SurfaceHinted { value, hints } = layer {
                    difference |= hints
                        .contains(&ironsmith_core::ValueSurfaceHint::ComparisonDifferenceReference);
                    layer = value.as_ref();
                }
                difference
            }
        {
            return "Each player with fewer cards in hand than the player with the most cards in hand draws cards equal to the difference".to_string();
        }
        if let Some(text) = effect_lists::describe_each_player_color_hand_complement(for_players) {
            return text;
        }
        if let Some(compact) = describe_for_players_choose_then_sacrifice_chosen(for_players) {
            return compact;
        }
        // "each other player copies that spell. Each of those players may
        // choose new targets for their copy": every player except the
        // triggering spell's controller copies that exact spell.
        if let PlayerFilter::Excluding { base, excluded } = &for_players.filter
            && **base == PlayerFilter::Any
            && let PlayerFilter::AliasedControllerOf(crate::target::ObjectRef::Tagged(
                controller_tag,
            )) = excluded.as_ref()
            && let [copy_effect, retarget_effect] = for_players.effects.as_slice()
            && let Some(copy_tagged) = copy_effect.downcast_ref::<crate::effects::TaggedEffect>()
            && let Some(with_id) = copy_tagged
                .effect
                .downcast_ref::<crate::effects::WithIdEffect>()
            && let Some(copy) = with_id.effect.downcast_ref::<crate::effects::CopySpellEffect>()
            && let Some(retarget) =
                retarget_effect.downcast_ref::<crate::effects::ChooseNewTargetsEffect>()
            && matches!(copy.target.unhinted(), ChooseSpec::Tagged(tag) if tag == controller_tag)
            && copy.copier == PlayerFilter::IteratedPlayer
            && copy.count == Value::Fixed(1)
            && retarget.from_effect == with_id.id
            && retarget.may
            && retarget.chooser == Some(PlayerFilter::IteratedPlayer)
        {
            return "Each other player copies that spell. Each of those players may choose new targets for their copy".to_string();
        }
        if let Some(compact) = describe_for_players_counter_on_chosen_sacrifice_rest(for_players) {
            return compact;
        }
        // "each of your teammates creates a token that's a copy of this
        // enchantment": every iterated player creates the copy themselves.
        if for_players.filter == PlayerFilter::Teammate
            && let [create] = for_players.effects.as_slice()
            && let Some(create) = create.downcast_ref::<crate::effects::CreateTokenCopyEffect>()
            && create.controller == PlayerFilter::IteratedPlayer
        {
            let mut own = create.clone();
            own.controller = PlayerFilter::You;
            let rendered = describe_effect(&Effect::new(own));
            if let Some(rest) = rendered.strip_prefix("Create ") {
                return format!("Each of your teammates creates {rest}");
            }
        }
        if for_players.filter != PlayerFilter::You
            && let Some(compact) = describe_choose_number_then_draw_that_many(&for_players.effects)
            && let Some(rest) = compact.strip_prefix("that player draws ")
        {
            let player_filter_text = describe_for_each_player_filter(&for_players.filter);
            let each_player = strip_leading_article(&player_filter_text);
            return format!("Each {each_player} draws {rest}");
        }
        if let Some(compact) = describe_joint_player_sacrifice_loop(for_players) { return compact; }
        if let Some(compact) = describe_sequential_mill_return_unless_payment(for_players) { return compact; }
        if let Some(compact) = describe_for_players_choose_types_then_sacrifice_rest(for_players)
            .or_else(|| describe_for_players_choice_complement(for_players)) {
            return compact;
        }
        if for_players.filter == PlayerFilter::Opponent
            && !for_players.starting_with_controller
            && !for_players.stop_after_first_happened
            && let [conditional_effect] = for_players.effects.as_slice()
            && let Some(conditional) =
                conditional_effect.downcast_ref::<crate::effects::ConditionalEffect>()
            && conditional.if_false.is_empty()
            && let Condition::ValueComparison {
                left: Value::LifeLostThisTurn(PlayerFilter::IteratedPlayer),
                operator: ironsmith_core::ValueComparisonOperator::GreaterThanOrEqual,
                right: Value::Fixed(minimum),
            } = &conditional.condition
            && *minimum > 0
            && let [choice_effect] = conditional.if_true.as_slice()
            && let Some(choice) =
                choice_effect.downcast_ref::<crate::effects::VillainousChoiceEffect>()
            && choice.player == PlayerFilter::IteratedPlayer
            && let Some(choice_suffix) = describe_villainous_choice(choice)
                .strip_prefix("that player")
                .map(str::to_string)
        {
            return format!(
                "Each opponent who lost {minimum} or more life this turn{choice_suffix}"
            );
        }
        // "defending player faces a villainous choice — ..." (Midnight
        // Crusader Shuttle): the choice already names the iterated defending
        // player, so the per-player wrapper adds nothing.
        if for_players.filter == PlayerFilter::Defending
            && !for_players.starting_with_controller
            && !for_players.stop_after_first_happened
            && let [choice_effect] = for_players.effects.as_slice()
            && let Some(choice) =
                choice_effect.downcast_ref::<crate::effects::VillainousChoiceEffect>()
            && choice.player == PlayerFilter::IteratedPlayer
            && choice.player_surface.as_deref() == Some("defending player")
        {
            return describe_villainous_choice(choice);
        }
        if matches!(
            for_players.effects.as_slice(),
            [effect]
                if effect
                    .downcast_ref::<crate::effects::SequenceEffect>()
                    .is_some_and(|sequence| sequence.surface == ironsmith_core::SequenceSurface::RepeatedCommaThen)
        ) && let Some(compact) = describe_for_players_iterated_action_sequence(for_players)
        {
            return compact;
        }
        // "Each player may draw a card, then each player who drew a card this
        // way gains N life." — must run before the broad may-clause arms,
        // which would expose the WithId/If scaffolding.
        if let Some(compact) =
            describe_for_players_may_draw_then_gain_if_drew(std::slice::from_ref(effect))
        {
            return compact;
        }
        // A relative player predicate plus a subtraction-valued damage action
        // has a precise Oracle surface. Keep it ahead of broad quantified-loop
        // renderers, which otherwise expose the implementation as
        // "for each ..., if ..." and describe the amount as "difference
        // damage."
        if !for_players.starting_with_controller
            && !for_players.stop_after_first_happened
            && let [conditional_effect] = for_players.effects.as_slice()
            && let Some(conditional) =
                conditional_effect.downcast_ref::<crate::effects::ConditionalEffect>()
            && conditional.if_false.is_empty()
            && let Some(relative) = relative_iterated_player_condition(&conditional.condition)
            && let [damage_effect] = conditional.if_true.as_slice()
            && let damage_effect = unwrap_basic_tag_wrappers(damage_effect)
            && let Some(damage) = damage_effect
                .downcast_ref::<crate::effects::DealDamageEffect>()
                .or_else(|| {
                    damage_effect
                        .downcast_ref::<crate::effects::ExecuteWithSourceEffect>()
                        .and_then(|with_source| {
                            with_source
                                .effect
                                .downcast_ref::<crate::effects::DealDamageEffect>()
                        })
                })
            && matches!(
                damage.target,
                ChooseSpec::Player(PlayerFilter::IteratedPlayer)
            )
            && (damage.amount.has_surface_hint(ValueSurfaceHint::Difference)
                || is_positive_comparison_difference_damage(&conditional.condition, &damage.amount))
        {
            let player_filter_text = describe_for_each_player_filter(&for_players.filter);
            let each_player = strip_leading_article(&player_filter_text);
            let subject = if damage.amount.has_surface_hint(ValueSurfaceHint::Difference) {
                crate::compiled_text::render_effects::deal_lead()
            } else {
                format!("{} deals", crate::compiled_text::render_effects::self_deals_subject("This"))
            };
            return format!(
                "{subject} damage to each {each_player} who {relative} equal to the difference"
            );
        }
        if let Some(compact) = describe_for_players_keep_hand_then_shuffle_remainder(for_players) {
            return compact;
        }
        if let Some(compact) =
            describe_for_players_choose_each_graveyard_then_owner_shuffle(for_players)
        {
            return compact;
        }
        if let Some(compact) = describe_for_players_unless_pays(for_players) {
            return compact;
        }
        if let [inner] = for_players.effects.as_slice()
            && let Some(create_emblem) = inner.downcast_ref::<crate::effects::CreateEmblemEffect>()
        {
            let subject = match &for_players.filter {
                PlayerFilter::Target(inner) if **inner == PlayerFilter::Any => {
                    "Target player".to_string()
                }
                // "Each opponent gets an emblem" (Chandra, Awakened Inferno):
                // the iteration covers every matching player.
                PlayerFilter::Opponent => "Each opponent".to_string(),
                PlayerFilter::Any => "Each player".to_string(),
                filter => capitalize_first(&describe_player_filter(filter)),
            };
            if let Some(emblem_text) = stored_emblem_rules_text(&create_emblem.emblem) {
                return format!("{subject} gets an emblem with \"{emblem_text}\"");
            }
            return format!(
                "{subject} gets an emblem named {}",
                create_emblem.emblem.name
            );
        }
        if let Some(compact) = describe_each_player_return_from_graveyard_to_hand(for_players) {
            return compact;
        }
        if let Some(compact) =
            describe_each_player_choose_type_return_from_graveyard_to_hand(for_players)
        {
            return compact;
        }
        if let Some(compact) =
            describe_each_player_may_discard_hand_draw_commander_value(for_players)
        {
            return compact;
        }
        if let Some(compact) = describe_each_player_may_discard_hand_draw(for_players) {
            return compact;
        }
        if let Some(compact) = describe_each_player_may_discard_card_then_draw(for_players) {
            return compact;
        }
        if let Some(compact) =
            describe_each_player_shuffle_hand_and_graveyard_then_draw(for_players)
        {
            return compact;
        }
        if let Some(compact) = describe_each_player_shuffle_hand_then_draw(for_players) {
            return compact;
        }
        // Preserve the explicit searched-card partition before the generic
        // correlated-loop renderers flatten the per-player collection into
        // independent choose and move sentences.
        if let Some(compact) =
            describe_for_players_optional_search_battlefield_partition(for_players)
        {
            return compact;
        }
        // The reveal/lose-life/put-in-hand bundle has a dedicated surface;
        // check it before the generic correlated-loop renderer flattens it.
        if let Some(compact) =
            describe_for_players_reveal_top_mana_value_life_then_put_into_hand(for_players)
        {
            return compact;
        }
        // Keep exact multi-slot choice bundles ahead of broader per-player
        // renderers that can truthfully, but noisily, spell out each slot.
        if let Some(compact) = describe_for_players_choose_types_then_sacrifice_rest(for_players) {
            return compact;
        }
        if let Some(compact) =
            describe_for_players_choose_creature_then_destroy_rest(for_players)
        {
            return compact;
        }
        if let Some(compact) =
            describe_for_players_choose_graveyard_then_exile_rest(for_players)
        {
            return compact;
        }
        if let Some(compact) = describe_for_players_correlated_result_loop(for_players) {
            return compact;
        }
        // Search procedures carry a shared searched-card collection and an
        // authored sentence boundary before a conditional shuffle. Preserve
        // that structure before the broad May/Happened renderer reduces the
        // pair to independent player actions.
        if let Some(compact) = describe_for_players_may_search_library_then_shuffle(for_players) {
            return compact;
        }
        if let Some(compact) = describe_for_players_search_library_then_shuffle(for_players) {
            return compact;
        }
        if let Some(compact) = describe_for_players_may_happened_sequence(for_players) {
            return compact;
        }
        if let Some(compact) = describe_sequential_any_player_may_action(for_players) {
            return compact;
        }
        if let Some(compact) = describe_for_players_choose_nonland_put_counter(for_players) {
            return compact;
        }
        if let Some(compact) = describe_for_players_look_reveal_to_hand_rest_bottom(for_players) {
            return compact;
        }
        if let Some(compact) =
            describe_for_players_choose_land_of_each_basic_land_type_then_rest(for_players)
        {
            return compact;
        }
        if let Some(compact) = describe_for_players_bend_or_break(for_players) {
            return compact;
        }
        if let Some(compact) = describe_for_players_shuffle_then_conditional_consult(for_players) {
            return compact;
        }
        if let Some(compact) =
            describe_for_players_shuffle_reveal_permanents_put_rest_bottom(for_players)
        {
            return compact;
        }
        if let Some(compact) =
            describe_for_players_reveal_top_mana_value_life_then_put_into_hand(for_players)
        {
            return compact;
        }
        if let Some(compact) = describe_for_players_split_piles_then_choose_sacrifice(for_players) {
            return compact;
        }
        if let Some(compact) = describe_for_players_split_piles_then_choose_restriction(for_players)
        {
            return compact;
        }
        if let Some(compact) = describe_for_players_choose_then_sacrifice(for_players) {
            return compact;
        }
        if let Some(compact) = describe_for_players_choose_then_exile(for_players) {
            return compact;
        }
        if let Some(compact) = describe_for_players_choose_then_untap_chosen(for_players) {
            return compact;
        }
        if let Some(compact) = describe_for_players_controls_no_lose_game(for_players) {
            return compact;
        }
        if let Some(compact) = describe_for_players_may_choose_then_move_to_battlefield(for_players)
        {
            return compact;
        }
        if let Some(compact) =
            describe_for_players_history_damage_and_controlled_damage(for_players)
        {
            return compact;
        }
        if let Some(compact) = describe_for_players_damage_and_controlled_damage(for_players) {
            return compact;
        }
        if let Some(compact) = describe_for_players_target_return_unless_draw(for_players) {
            return compact;
        }
        if let Some(compact) = describe_for_players_vote_received_repeat(for_players) {
            return compact;
        }
        if let Some(compact) =
            describe_each_player_return_all_from_their_graveyard_with_counters(for_players)
        {
            return compact;
        }
        if let Some(compact) = describe_each_player_return_all_from_their_graveyard(for_players) {
            return compact;
        }
        if let Some(compact) = describe_for_players_single_iterated_animation(for_players) {
            return compact;
        }
        if let Some(compact) = describe_for_players_coordinated_actions(for_players) {
            return compact;
        }
        // A single ForPlayersEffect reaches this renderer directly when it is
        // the complete body of an ability. Reuse the same structural
        // quantified-player compactor before the broad iterated-sequence
        // fallback so qualified searches and choose/sacrifice complements
        // retain their authored "Each player who ..." surface.
        if for_players.filter == PlayerFilter::Any
            && for_players.effects.len() == 1
            && let Some(cant) = for_players.effects[0].downcast_ref::<crate::effects::CantEffect>()
            && matches!(
                cant.restriction,
                crate::effect::Restriction::CastMoreThanOneSpellEachTurn(PlayerFilter::Any, _)
            )
        {
            let restriction_text = describe_restriction(&cant.restriction);
            if let Some(rest) = restriction_text
                .strip_prefix("players can't")
                .or_else(|| restriction_text.strip_prefix("Players can't"))
            {
                return format!("Each player can't{rest}");
            }
        }
        if for_players.filter == PlayerFilter::Any
            && for_players.effects.len() == 1
            && let Some(return_to_battlefield) =
                for_players.effects[0]
                    .downcast_ref::<crate::effects::MoveToZoneEffect>().and_then(crate::effect_text_shared::GraveyardReturn::from_move)
            && graveyard_owner_from_spec(&return_to_battlefield.target)
                == Some(Some(PlayerFilter::IteratedPlayer))
        {
            let mut target_text =
                describe_choose_spec_without_graveyard_zone(&return_to_battlefield.target);
            if target_text.starts_with("all ")
                && let Some(base) = target_text.strip_suffix(" card")
            {
                target_text = format!("{base} cards");
            }
            return format!(
                "Each player returns {target_text} from their graveyard to the battlefield{}",
                if return_to_battlefield.tapped {
                    " tapped"
                } else {
                    ""
                }
            );
        }
        // Prefer the structural quantified-player renderers before the broad
        // relative-condition fallback below. A qualified action can still be
        // a coordinated procedure (for example, choose objects and sacrifice
        // the complement), and flattening it first loses that relationship.
        // The dedicated relative-difference-damage branch above remains
        // earlier because it proves a narrower Oracle surface.
        if let Some(compact) = describe_quantified_player_effect(for_players) {
            return compact;
        }
        if for_players.effects.len() == 1
            && let Some(conditional) =
                for_players.effects[0].downcast_ref::<crate::effects::ConditionalEffect>()
            && conditional.if_false.is_empty()
            && let Some(relative) = relative_iterated_player_condition(&conditional.condition)
        {
            let player_filter_text = describe_for_each_player_filter(&for_players.filter);
            let each_player = strip_leading_article(&player_filter_text);
            // A SequenceEffect preserves source punctuation, but the
            // per-player relative-condition surface already supplies that
            // context. Expose its members to the typed action compactors.
            let inner_effects = if let [effect] = conditional.if_true.as_slice()
                && let Some(sequence) =
                    effect.downcast_ref::<crate::effects::SequenceEffect>()
            {
                sequence.effects.as_slice()
            } else {
                conditional.if_true.as_slice()
            };
            if let [draw_effect] = inner_effects
                && let Some(draw) = unwrap_basic_tag_wrappers(draw_effect)
                    .downcast_ref::<crate::effects::DrawCardsEffect>()
                && draw.player == PlayerFilter::You
                && draw.count == Value::Fixed(1)
            {
                let lead = player_clause_lead(draw, &draw.player, "draw", "draws");
                return format!("{lead} a card for each {each_player} who {relative}");
            }
            if let [create_effect] = inner_effects
                && let Some(create) = unwrap_basic_tag_wrappers(create_effect)
                    .downcast_ref::<crate::effects::CreateTokenEffect>()
                && create.controller == PlayerFilter::You
                && create.count == Value::Fixed(1)
            {
                let token_text = describe_effect(create_effect);
                return format!("{token_text} for each {each_player} who {relative}");
            }
            if let [damage_effect] = inner_effects
                && let damage_effect = unwrap_basic_tag_wrappers(damage_effect)
                && let Some(damage) = damage_effect
                    .downcast_ref::<crate::effects::DealDamageEffect>()
                    .or_else(|| {
                        damage_effect
                            .downcast_ref::<crate::effects::ExecuteWithSourceEffect>()
                            .and_then(|with_source| {
                                with_source
                                    .effect
                                    .downcast_ref::<crate::effects::DealDamageEffect>()
                            })
                    })
                && matches!(
                    damage.target,
                    ChooseSpec::Player(PlayerFilter::IteratedPlayer)
                )
            {
                if damage
                    .amount
                    .has_surface_hint(ValueSurfaceHint::Difference)
                {
                    return format!(
                        "{} damage to each {each_player} who {relative} equal to the difference", crate::compiled_text::render_effects::deal_lead()
                    );
                }
                let amount_text = describe_value(&damage.amount);
                return format!("{} {amount_text} damage to each {each_player} who {relative}", crate::compiled_text::render_effects::deal_lead());
            }
            // "each player who controls fewer lands than ... searches their
            // library for ..., puts those cards onto the battlefield tapped,
            // then shuffles" (Scholarship Sponsor).
            if let Some(search_text) = describe_iterated_player_search_effects(inner_effects)
                && let Some(rest) = search_text.strip_prefix("Search ")
            {
                return format!("Each {each_player} who {relative} searches {rest}");
            }
            let mut inner = describe_effect_list(inner_effects);
            if let Some(rest) = inner.strip_prefix("that player ") {
                inner = rest.to_string();
            }
            if let Some(rest) = inner.strip_prefix("you ") {
                inner = rest.to_string();
            }
            inner = normalize_third_person_verb_phrase(&inner);
            // "Each player with exactly 13 life loses the game"
            // (Triskaidekaphobia): an exact life-total gate reads as "with".
            if let Condition::ValueComparison {
                left: Value::LifeTotal(PlayerFilter::IteratedPlayer),
                operator: crate::effect::ValueComparisonOperator::Equal,
                right: Value::Fixed(life),
            } = &conditional.condition
            {
                return format!("Each {each_player} with exactly {life} life {inner}");
            }
            return format!("Each {each_player} who {relative} {inner}");
        }
        if let Some(compact) = describe_for_players_simple_iterated_action(for_players) {
            return compact;
        }
        if for_players.effects.len() == 1
            && let Some(may) = for_players.effects[0].downcast_ref::<crate::effects::MayEffect>()
            && may.decider.is_none()
        {
            let player_filter_text = describe_for_each_player_filter(&for_players.filter);
            let each_player = strip_leading_article(&player_filter_text);
            if may.effects.len() == 1
                && let Some(create_copy) =
                    may.effects[0].downcast_ref::<crate::effects::CreateTokenCopyEffect>()
                && create_copy.controller == PlayerFilter::You
                && create_copy.enters_attacking
                && matches!(
                    create_copy.attack_target_mode,
                    Some(
                        crate::effects::CopyAttackTargetMode::PlayerOrPlaneswalkerControlledBy(
                            PlayerFilter::IteratedPlayer
                        )
                    )
                )
            {
                let inner = normalize_you_verb_phrase(&describe_effect_list(&may.effects));
                return format!("For each {each_player}, you may {inner}");
            }
            let mut inner = describe_effect_list(&may.effects);
            if let Some(rest) = inner.strip_prefix("that player ") {
                inner = rest.to_string();
            }
            if let Some(rest) = inner.strip_prefix("you ") {
                inner = rest.to_string();
            }
            inner = normalize_you_verb_phrase(&inner);
            inner = lowercase_first(&inner);
            return format!("For each {each_player}, that player may {inner}");
        }
        // "it deals that much damage to each other opponent": one damage
        // instruction fanned out over the remaining opponents.
        if let [inner] = for_players.effects.as_slice()
            && let PlayerFilter::Excluding { base, excluded } = &for_players.filter
            && matches!(base.as_ref(), PlayerFilter::Opponent)
            && !matches!(excluded.as_ref(), PlayerFilter::You)
        {
            let inner = unwrap_basic_tag_wrappers(inner);
            let (source, damage) = match inner
                .downcast_ref::<crate::effects::ExecuteWithSourceEffect>()
            {
                Some(with_source) => (
                    Some(&with_source.source),
                    unwrap_basic_tag_wrappers(&with_source.effect)
                        .downcast_ref::<crate::effects::DealDamageEffect>(),
                ),
                None => (None, inner.downcast_ref::<crate::effects::DealDamageEffect>()),
            };
            if let Some(damage) = damage
                && matches!(
                    damage.target,
                    ChooseSpec::Player(PlayerFilter::IteratedPlayer)
                )
            {
                let (amount, where_x) = describe_damage_amount_clause(&damage.amount);
                let mut text = match source {
                    Some(source) => format!(
                        "{} deals {amount} to each other opponent",
                        capitalize_first(&describe_choose_spec(source))
                    ),
                    None => format!("{} {amount} to each other opponent", crate::compiled_text::render_effects::deal_lead()),
                };
                if let Some(where_x) = where_x {
                    text.push_str(&format!(", where X is {where_x}"));
                }
                return text;
            }
        }
        if let Some(text) = describe_for_each_player_who_does_player_protection(for_players) {
            return text;
        }
        // "Each opponent who does can't attack you or planeswalkers you
        // control during their next turn" (The Second Doctor): a per-player
        // readback of the earlier option, restricting that player's
        // creatures.
        if let [inner] = for_players.effects.as_slice()
            && let Some(if_effect) =
                unwrap_basic_tag_wrappers(inner).downcast_ref::<crate::effects::IfEffect>()
            && matches!(
                if_effect.predicate,
                EffectPredicate::Chosen | EffectPredicate::Happened
            )
            && if_effect.else_.is_empty()
            && let [then] = if_effect.then.as_slice()
            && then.downcast_ref::<crate::effects::CantEffect>().is_some()
        {
            let rendered = with_subject_player(&PlayerFilter::IteratedPlayer, || describe_effect(then));
            let rendered = rendered.trim().trim_end_matches('.');
            if let Some(rest) = rendered
                .strip_prefix("Creatures that player controls ")
                .or_else(|| rendered.strip_prefix("creatures that player controls "))
            {
                let player_filter_text = describe_for_each_player_filter(&for_players.filter);
                let each_player = strip_leading_article(&player_filter_text);
                return format!(
                    "Each {each_player} who does {rest}"
                );
            }
        }
        let player_filter_text = describe_for_each_player_filter(&for_players.filter);
        let each_player = strip_leading_article(&player_filter_text);
        let inner = if let [only] = for_players.effects.as_slice()
            && let Some(sequence) = only.downcast_ref::<crate::effects::SequenceEffect>()
            && let Some(text) = describe_you_draw_and_create_coordinated(sequence)
        {
            lowercase_first(&text)
        } else {
            // The per-player instruction is still yours: "For each opponent,
            // choose a land card that player owns exiled this way".
            let leaf = leading_controller_clause_leaf(&for_players.effects);
            lowercase_first(&with_implied_controller_clause(leaf, || {
                describe_effect_list(&for_players.effects)
            }))
        };
        // "For each opponent who has three or more poison counters as you
        // cast this spell, put ..." (Geth's Summons): the participant gate
        // fixed on casting reads as a relative clause on the quantified player.
        if let Some(condition) = &for_players.announcement_condition {
            let condition_text = describe_condition(condition);
            let relative = condition_text
                .strip_prefix("that player has ")
                .map(|rest| format!("who has {rest}"))
                .or_else(|| condition_text.strip_prefix("that player ").map(|rest| format!("who {rest}")))
                .unwrap_or_else(|| format!("for whom {condition_text}"));
            return format!("For each {each_player} {relative} as you cast this spell, {inner}");
        }
        // "For each opponent who has three or more poison counters, put ..."
        // (Geth's Summons): a per-player state gate reads as a relative
        // clause on the quantified player rather than "if that player has".
        if for_players.effects.iter().any(|effect| {
            unwrap_basic_tag_wrappers(effect)
                .downcast_ref::<crate::effects::ConditionalEffect>()
                .is_some()
        }) && let Some(rest) = inner.strip_prefix("if that player has ")
            && let Some((condition, action)) = rest.split_once(", ")
            && !condition.contains(" and ")
        {
            return format!("For each {each_player} who has {condition}, {action}");
        }
        return format!("For each {}, {}", each_player, inner);
    }
    if let Some(choose) = effect.downcast_ref::<crate::effects::ChooseObjectsEffect>() {
        let may_names_chooser = choose.chooser == PlayerFilter::You && take_may_decider_you();
        if choose.chooser == PlayerFilter::You && choose.count.is_single()
            && choose.filter.has_one_of_tagged_set_surface() && !choose.is_search && !choose.reveal
        {
            let referent = match &choose.filter.source_surface {
                Some(crate::target::SourceReferenceSurface::ThisPermanentType(noun)) if noun.starts_with("those ") => noun.as_str(),
                _ => "them",
            };
            return format!("Choose one of {referent}");
        }
        let chooser = describe_player_filter(&choose.chooser);
        let choose_verb = player_verb(&chooser, "choose", "chooses");
        let search_like = choose.is_search
            || (choose_primary_zone(choose) == Some(Zone::Library)
                && choose.tag.as_str().starts_with("searched"));
        let filter_text = choose.filter.description();
        let search_origin = if search_like {
            describe_search_origin_zones(choose)
        } else {
            None
        };
        // "Defending player chooses an untapped creature they control": the
        // chooser owns the controller scope.
        let chooser_controls_choice = choose.chooser == PlayerFilter::Defending
            && choose.filter.controller == Some(PlayerFilter::Defending);
        let select = |choose: &crate::effects::ChooseObjectsEffect| {
            if chooser_controls_choice {
                ironsmith_core::filter_model::with_clause_subject_player(&choose.chooser, || {
                    describe_choose_selection(choose)
                })
            } else {
                describe_choose_selection(choose)
            }
        };
        let choice_text = if search_like
            && choose.search_mode == SearchSelectionMode::Exact
            && choose.count.min == 0
            && choose.count.max == Some(1)
        {
            select(&crate::effects::ChooseObjectsEffect {
                count: ChoiceCount::exactly(1),
                ..choose.clone()
            })
        } else if choose.top_only {
            if let Some(exact) = choose_exact_count(choose) {
                if exact > 1 {
                    let count_text = number_word(exact as i32).unwrap_or_else(|| exact.to_string());
                    format!(
                        "the top {count_text} {}",
                        pluralize_noun_phrase(&filter_text)
                    )
                } else {
                    format!("the top {filter_text}")
                }
            } else {
                format!("the top {filter_text}")
            }
        } else {
            select(choose)
        };
        // "Search that player's graveyard, hand, and library for all cards
        // with that name" (Thought Hemorrhage): an all-matching search keyed
        // only to the chosen card name.
        if search_like
            && choose.chooser == PlayerFilter::You
            && choose.search_mode == SearchSelectionMode::AllMatching
            && !choose.reveal
            && let Some(search_origin) = search_origin.as_ref()
            && matches!(
                choose.filter.tagged_constraints.as_slice(),
                [constraint] if constraint.relation
                    == crate::filter::TaggedOpbjectRelation::SameNameAsTagged
                    && constraint.tag.as_str() == "__chosen_name__"
            )
            && {
                let mut residual = choose.filter.clone();
                residual.tagged_constraints.clear();
                residual.owner = None;
                residual.zone = None;
                residual == ObjectFilter::default()
            }
        {
            return format!("Search {search_origin} for all cards with that name");
        }
        if search_like && let Some(search_origin) = search_origin {
            let pronoun = if choose.count.max == Some(1) {
                "it"
            } else {
                "them"
            };
            let reveal_clause = if choose.reveal {
                format!(", reveal {pronoun}")
            } else {
                String::new()
            };
            return capitalize_first(&format!(
                "{} {} {} for {}{}",
                chooser,
                player_verb(&chooser, "search", "searches"),
                search_origin,
                choice_text,
                reveal_clause
            ));
        }
        if choose.reveal
            && choose_primary_zone(choose) == Some(Zone::Hand)
            && choose.filter.tagged_constraints.is_empty()
        {
            let choice_text = if let Some((selection, where_clause)) = choice_text.split_once(", where ") {
                format!("{selection} from their hand, where {where_clause}")
            } else {
                format!("{choice_text} from their hand")
            };
            return capitalize_first(&format!(
                "{} {} {}",
                chooser,
                player_verb(&chooser, "reveal", "reveals"),
                choice_text
            ));
        }
        let zone_location = |zone| match zone {
            Zone::Battlefield => ("on the battlefield", "battlefield"),
            Zone::Hand => ("in a hand", "hand"),
            Zone::Graveyard => ("in a graveyard", "graveyard"),
            Zone::Library => ("in a library", "library"),
            Zone::Stack => ("on the stack", "stack"),
            Zone::Exile => ("in exile", "exile"),
            Zone::Command => ("in the command zone", "command zone"),
            Zone::Ante => ("in ante", "ante"),
            Zone::OutsideGame => ("outside the game", "outside"),
        };
        let filter_lower = filter_text.to_ascii_lowercase();
        // Oracle leaves the battlefield implicit for permanent choices
        // regardless of a controller constraint ("Choose up to one
        // creature", not "... on the battlefield").
        let controlled_battlefield_choice = choose_primary_zone(choose) == Some(Zone::Battlefield)
            && choose.filter.zone.or(choose.zone) == Some(Zone::Battlefield)
            && choose.additional_zones.is_empty()
            && !choose.count.random;
        // "permanents you control that had a counter put on them this way"
        // (Ripples of Potential): a permanent noun already names the
        // battlefield, whatever other zones the tagged lookup may scan.
        let permanent_noun_choice = filter_lower.contains("permanent")
            && !filter_lower.contains("permanent card")
            && choose_search_zones(choose).is_some_and(|zones| zones.contains(&Zone::Battlefield));
        let suppress_location_suffix = revealed_keyword_choice_label(choose).is_some()
            || controlled_battlefield_choice
            || permanent_noun_choice;
        // A choice scoped to a tagged collection ("choose a creature card
        // from among them", Kaya, Spirits' Justice) scans every zone only so
        // the tagged objects can be found wherever they now are; the
        // collection, not the zone list, is the authored scope.
        let tagged_pool_choice = choose.filter.tagged_constraints.iter().any(|constraint| {
            constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
        }) && choose_search_zones(choose).is_some_and(|zones| zones.len() >= 5);
        let location_suffix = if suppress_location_suffix {
            String::new()
        } else if tagged_pool_choice {
            let choice_lower = choice_text.to_ascii_lowercase();
            if choice_lower.contains("among") || choice_lower.contains("of them") {
                String::new()
            } else {
                " from among them".to_string()
            }
        } else if let Some(zones) = choose_search_zones(choose)
            && zones.len() > 1
        {
            let parts = zones
                .iter()
                .filter_map(|zone| {
                    let (phrase, keyword) = zone_location(*zone);
                    (!filter_lower.contains(keyword)).then(|| phrase.to_string())
                })
                .collect::<Vec<_>>();
            if parts.is_empty() {
                String::new()
            } else {
                format!(" {}", join_with_or(&parts))
            }
        } else {
            let (zone_phrase, zone_keyword) = choose_primary_zone(choose)
                .map(zone_location)
                .unwrap_or(("in an unspecified zone", ""));
            // Selection rendering may remove zone/owner scaffolding. Inspect
            // the emitted selection, not the unrendered filter description.
            let choice_lower = choice_text.to_ascii_lowercase();
            let includes_zone_already = zone_keyword.is_empty()
                || choice_lower.contains(zone_keyword)
                || choice_lower.contains("from it")
                || choice_lower.contains("from among")
                || choice_lower.contains("revealed this way")
                || choice_lower.contains("of them")
                || choice_lower.contains("of those cards")
                || choice_lower.contains("in it")
                // A suspended card is a card in exile (CR 702.62b).
                || (zone_keyword == "exile" && choice_lower.contains("suspended card"));
            if includes_zone_already {
                String::new()
            } else {
                let location = match choose_primary_zone(choose) {
                    Some(Zone::Hand) => describe_choose_zone_origin(choose, "hand"),
                    Some(Zone::Graveyard) => describe_choose_zone_location(choose, "graveyard"),
                    Some(Zone::Library) => describe_choose_zone_origin(choose, "library"),
                    _ => zone_phrase.to_string(),
                };
                format!(" {location}")
            }
        };
        // Inside "you may", your own choice drops its subject: "you may
        // choose a card you own outside the game"; so does the clause that
        // opens or continues your own instructions ("{1}: Choose a card
        // exiled with this artifact").
        let implied_chooser =
            choose.chooser == PlayerFilter::You && is_implied_controller_clause(choose);
        if (may_names_chooser || implied_chooser) && !search_like {
            return format!("Choose {choice_text}{location_suffix}");
        }
        let verb = if search_like {
            "searches for".to_string()
        } else if let Some((plain, third_person)) =
            crate::compiled_text::render_effects::take_choice_action_verb()
        {
            player_verb(&chooser, plain, third_person).to_string()
        } else {
            choose_verb.to_string()
        };
        return capitalize_first(&format!(
            "{} {} {}{}",
            chooser, verb, choice_text, location_suffix
        ));
    }
    if let Some(choose_name) = effect.downcast_ref::<crate::effects::ChooseCardNameEffect>() {
        let chooser = describe_player_filter(&choose_name.chooser);
        let choose_verb = player_verb(&chooser, "choose", "chooses");
        // "Choose a card name" (Conjurer's Ban): the controller's own choice
        // is imperative.
        let lead = if choose_name.chooser == PlayerFilter::You {
            "choose".to_string()
        } else {
            format!("{chooser} {choose_verb}")
        };
        if !choose_name.options.is_empty() {
            let history = if choose_name.exclude_source_history { " that hasn't been chosen" } else { "" };
            // The parser lowercases the authored names ("Shivan Dragon",
            // Garth One-Eye); restore card-name capitalization.
            let names = choose_name
                .options
                .iter()
                .map(|name| {
                    name.split(' ')
                        .enumerate()
                        .map(|(idx, word)| {
                            if idx > 0
                                && matches!(word, "of" | "the" | "a" | "an" | "and" | "to" | "in" | "on")
                            {
                                word.to_string()
                            } else {
                                capitalize_first(word)
                            }
                        })
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .collect::<Vec<_>>();
            let names = join_with_and(&names);
            return format!("{lead} a card name{history} from among {names}");
        }
        if choose_name
            .filter
            .as_ref()
            .is_some_and(choose_card_name_excludes_only_basic_lands)
        {
            return format!(
                "{lead} a card name other than a basic land card name"
            );
        }
        let selection = describe_choose_card_name_selection(choose_name);
        return format!("{lead} {selection} name");
    }
    if effect
        .downcast_ref::<crate::effects::ChooseFriendsOrFoesEffect>()
        .is_some()
    {
        return "For each player, choose friend or foe".to_string();
    }
    if let Some(choose_player) = effect.downcast_ref::<crate::effects::ChoosePlayerEffect>() {
        let chooser = describe_player_filter(&choose_player.chooser);
        let choose_verb = player_verb(&chooser, "choose", "chooses");
        let random_suffix = if choose_player.random { " at random" } else { "" };
        // "choose an opponent at random that this creature didn't attack
        // during your last combat" (Territorial Hellkite).
        if choose_player.chooser == PlayerFilter::You
            && let PlayerFilter::Excluding { base, excluded } = &choose_player.filter
            && **base == PlayerFilter::Opponent
            && matches!(
                excluded.as_ref(),
                PlayerFilter::TaggedPlayer(tag)
                    if tag.as_str()
                        == ironsmith_core::tag::SOURCE_ATTACKED_DURING_YOUR_LAST_COMBAT_TAG
            )
        {
            return format!(
                "choose an opponent{random_suffix} that this creature didn't attack during your last combat"
            );
        }
        let filtered = describe_player_filter(&choose_player.filter);
        // "secretly choose an opponent" (Stalking Leonin).
        let secretly = if choose_player.secretly { "secretly " } else { "" };
        // Oracle states the controller's own choice imperatively: "choose an
        // opponent" (Faramir, Gluntch), never "you choose an opponent".
        if choose_player.chooser == PlayerFilter::You {
            return format!(
                "{secretly}choose {}{random_suffix}",
                with_indefinite_article(strip_leading_article(&filtered))
            );
        }
        return format!(
            "{chooser} {secretly}{choose_verb} {}{random_suffix}",
            with_indefinite_article(strip_leading_article(&filtered))
        );
    }
    if let Some(put_sticker) = effect.downcast_ref::<crate::effects::PutStickerEffect>() {
        // "put an ability sticker with ticket cost X or less on it without
        // paying that sticker's ticket cost" (Pin Collection).
        let ticket_limit = put_sticker
            .max_ticket_cost
            .as_ref()
            .map(|cost| format!(" with ticket cost {} or less", describe_value(cost)))
            .unwrap_or_default();
        let free = if put_sticker.without_paying_ticket_cost {
            " without paying that sticker's ticket cost"
        } else {
            ""
        };
        return format!(
            "Put {}{ticket_limit} on {}{free}",
            match put_sticker.action {
                crate::events::KeywordActionKind::Sticker => "a sticker",
                crate::events::KeywordActionKind::NameSticker => "a name sticker",
                crate::events::KeywordActionKind::ArtSticker => "an art sticker",
                crate::events::KeywordActionKind::AbilitySticker => "an ability sticker",
                crate::events::KeywordActionKind::PowerToughnessSticker => {
                    "a power and toughness sticker"
                }
                _ => "a sticker",
            },
            describe_choose_spec(&put_sticker.target)
        );
    }
    if let Some(unlock) = effect.downcast_ref::<crate::effects::UnlockRoomDoorEffect>() {
        if unlock.allow_lock && unlock.player == PlayerFilter::You {
            return "Lock or unlock a door of target Room you control".to_string();
        }
        if unlock.player == PlayerFilter::You && unlock.room_filter.is_target_object {
            return "Unlock a locked door of target Room you control".to_string();
        }
        if unlock.player == PlayerFilter::You {
            return "Unlock a locked door of a Room you control".to_string();
        }
        let player = describe_player_filter(&unlock.player);
        return format!(
            "{} {} a locked door of a Room they control",
            player,
            player_verb(&player, "unlock", "unlocks")
        );
    }
    if let Some(choose_spell) =
        effect.downcast_ref::<crate::effects::ChooseSpellCastHistoryEffect>()
    {
        let chooser = describe_player_filter(&choose_spell.chooser);
        let choose_verb = player_verb(&chooser, "choose", "chooses");
        let filter_text = choose_spell.filter.description();
        let cast_by = describe_player_filter(&choose_spell.cast_by);
        return format!(
            "{chooser} {choose_verb} one of {} cast this turn by {cast_by}",
            pluralize_noun_phrase(strip_leading_article(&filter_text))
        );
    }
    if let Some(choose_color) = effect.downcast_ref::<crate::effects::ChooseColorEffect>() {
        let lead = player_clause_lead(choose_color, &choose_color.chooser, "choose", "chooses");
        if let Some(among) = &choose_color.among {
            let among = pluralize_noun_phrase(strip_leading_article(&among.description()));
            return format!("{lead} a color from among {among}");
        }
        return format!("{lead} a color");
    }
    if let Some(choose_land_type) = effect.downcast_ref::<crate::effects::ChooseLandTypeEffect>() {
        let lead = player_clause_lead(choose_land_type, &choose_land_type.chooser, "choose", "chooses");
        let kind = if choose_land_type.exclude_basic {
            "a nonbasic land type"
        } else if choose_land_type.basic_only {
            "a basic land type"
        } else {
            "a land type"
        };
        return format!("{lead} {kind}");
    }
    if let Some(choose_card_type) = effect.downcast_ref::<crate::effects::ChooseCardTypeEffect>() {
        let lead = player_clause_lead(choose_card_type, &choose_card_type.chooser, "choose", "chooses");
        if let Some((filter, count)) = &choose_card_type.shared_among {
            let count_text = number_word(*count as i32).unwrap_or_else(|| count.to_string());
            let description = filter.description();
            let domain = if *count > 1
                && let Some(head) = description.strip_suffix(" used to craft it")
            {
                // The craft-material relative clause agrees with the head.
                format!("{} used to craft it", crate::compiled_text::pluralize_noun_phrase(head))
            } else if *count > 1 {
                crate::compiled_text::pluralize_noun_phrase(&description)
            } else {
                filter.description()
            };
            return format!("{lead} a card type shared among {count_text} {domain}");
        }
        let permanent_type_options = [
            crate::types::CardType::Artifact,
            crate::types::CardType::Creature,
            crate::types::CardType::Enchantment,
            crate::types::CardType::Land,
            crate::types::CardType::Planeswalker,
            crate::types::CardType::Battle,
        ];
        if choose_card_type.options == permanent_type_options {
            return format!("{lead} a permanent type");
        }
        if choose_card_type.options.is_empty() {
            return format!("{lead} a card type");
        }
        // "a card type other than creature (or land)": options are every card
        // type except a few.
        let all_card_types = crate::types::CardType::ALL;
        let excluded = all_card_types
            .iter()
            .filter(|card_type| !choose_card_type.options.contains(card_type))
            .map(|card_type| card_type.to_string().to_ascii_lowercase())
            .collect::<Vec<_>>();
        if !excluded.is_empty()
            && excluded.len() <= 2
            && choose_card_type
                .options
                .iter()
                .all(|card_type| all_card_types.contains(card_type))
        {
            return format!(
                "{lead} a card type other than {}",
                join_with_or(&excluded)
            );
        }
        let options = choose_card_type
            .options
            .iter()
            .map(|card_type| card_type.to_string().to_ascii_lowercase())
            .collect::<Vec<_>>();
        return format!("{lead} {}", join_with_or(&options));
    }
    if let Some(ripple) = effect.downcast_ref::<crate::effects::RippleEffect>() {
        return format!("you may reveal the top {} cards of your library; you may cast any revealed cards with the same name as this spell without paying their mana costs, then put all revealed cards not cast this way on the bottom in any order", ripple.amount);
    }
    if let Some(choose) = effect.downcast_ref::<crate::effects::ChooseNumberEffect>() {
        let lead = player_clause_lead(choose, &choose.chooser, "choose", "chooses");
        return format!(
            "{lead} {}",
            describe_choose_number_object(choose)
        );
    }
    if let Some(choose_named_option) =
        effect.downcast_ref::<crate::effects::ChooseNamedOptionEffect>()
    {
        let lead = player_clause_lead(choose_named_option, &choose_named_option.chooser, "choose", "chooses");
        // "choose a letter" (_____ _____ Rocketship): the option set is the
        // whole alphabet.
        let is_alphabet = choose_named_option.options.len() == 26
            && choose_named_option
                .options
                .iter()
                .zip('A'..='Z')
                .all(|(option, letter)| option.eq_ignore_ascii_case(&letter.to_string()));
        if is_alphabet {
            return if choose_named_option.chooser == PlayerFilter::You {
                "Choose a letter".to_string()
            } else {
                format!("{lead} a letter")
            };
        }
        let options = choose_named_option
            .options
            .iter()
            .map(|option| option.to_ascii_lowercase())
            .collect::<Vec<_>>();
        return format!("{lead} {}", join_with_or(&options));
    }
    if let Some(directional_control) =
        effect.downcast_ref::<crate::effects::DirectionalAdjacentPlayerControlEffect>()
    {
        if let Some(direction) = directional_control.fixed_direction {
            let side = match direction {
                ironsmith_core::SeatingDirection::Left => "left",
                ironsmith_core::SeatingDirection::Right => "right",
            };
            let neighbour = format!("controlled by the player to their {side}");
            if directional_control.all_matching {
                return format!(
                    "Each player gains control of all {} {neighbour}",
                    pluralize_noun_phrase(&directional_control.filter.description())
                );
            }
            let chooser = if directional_control.controller_chooses { "your" } else { "their" };
            return format!(
                "Each player gains control of {} of {chooser} choice {neighbour}",
                with_indefinite_article(&directional_control.filter.description())
            );
        }
        if directional_control.all_matching {
            return format!(
                "Each player gains control of all {} controlled by the next player in the chosen direction",
                pluralize_noun_phrase(&directional_control.filter.description())
            );
        }
        let object = with_indefinite_article(&directional_control.filter.description());
        let chosen_object = strip_leading_article(&object);
        return format!(
            "Starting with you and proceeding in the chosen direction, each player chooses {object} controlled by the next player in that direction. Each player gains control of the {chosen_object} they chose"
        );
    }
    if effect.downcast_ref::<crate::effects::RevealChosenSubtypeEffect>().is_some() {
        return "Reveal the creature type you chose".to_string();
    }
    if effect.downcast_ref::<crate::effects::RevealChosenPlayerEffect>().is_some() {
        return "Reveal the player you chose".to_string();
    }
    if let Some(choose_creature_type) =
        effect.downcast_ref::<crate::effects::ChooseCreatureTypeEffect>()
    {
        if choose_creature_type.note_for_source {
            return format!(
                "Note a {} that hasn't been noted for this permanent",
                choose_creature_type.family.type_phrase()
            );
        }
        let chooser = describe_player_filter(&choose_creature_type.chooser);
        let choose_verb = player_verb(&chooser, "choose", "chooses");
        let lead = if choose_creature_type.secretly {
            format!("{chooser} secretly {choose_verb}")
        } else {
            player_clause_lead(choose_creature_type, &choose_creature_type.chooser, "choose", "chooses")
        };
        if !choose_creature_type.allowed_subtypes.is_empty() {
            let options = choose_creature_type.allowed_subtypes.iter()
                .filter(|subtype| !choose_creature_type.excluded_subtypes.contains(subtype))
                .map(ToString::to_string).collect::<Vec<_>>();
            return format!("{lead} {}", join_with_or(&options));
        }
        let type_phrase = choose_creature_type.family.type_phrase();
        if choose_creature_type.excluded_subtypes.is_empty() {
            return format!("{lead} a {type_phrase}");
        }
        let excluded = choose_creature_type
            .excluded_subtypes
            .iter()
            .map(|subtype| subtype.to_string().to_ascii_lowercase())
            .collect::<Vec<_>>();
        return format!(
            "{lead} a {type_phrase} other than {}",
            join_with_or(&excluded)
        );
    }
    if let Some(move_choice) =
        effect.downcast_ref::<crate::effects::MoveToLibraryTopOrBottomChoiceEffect>()
    {
        let target = describe_choose_spec(&move_choice.target);
        if let Some(value) = &move_choice.top_position_value
            && move_choice.chooser.is_none()
        {
            return format!(
                "{} owner puts it on the bottom of their library or just beneath the top {} cards of their library",
                describe_possessive_choose_spec(&move_choice.target),
                describe_value(value)
            );
        }
        if move_choice.top_position > 0 && move_choice.chooser.is_none() {
            let position = match move_choice.top_position + 1 {
                2 => "second".to_string(),
                3 => "third".to_string(),
                n => format!("{n}th"),
            };
            return format!(
                "The owner of {target} puts it into their library {position} from the top or on the bottom"
            );
        }
        if let Some(chooser) = &move_choice.chooser
            && !matches!(
                chooser,
                PlayerFilter::OwnerOf(crate::filter::ObjectRef::Target)
                    | PlayerFilter::OwnerOf(crate::filter::ObjectRef::Tagged(_))
            )
        {
            return format!(
                "Put {target} on {} choice of the top or bottom of {}",
                describe_possessive_player_filter(chooser),
                owner_library_phrase_for_spec(&move_choice.target)
            );
        }
        if let ChooseSpec::Target(inner) = move_choice.target.unhinted()
            && let ChooseSpec::Object(filter) = inner.unhinted()
            && filter.any_of.len() >= 3
        {
            // A possessive suffix is readable for "target creature's owner",
            // but becomes both ambiguous and ungrammatical on a heterogeneous
            // list ("target spell or permanent or card's owner").  Oracle
            // uses an owner-first subject for this shape, with the target
            // marker scoped over the whole punctuated union.
            let target_arms = filter
                .any_of
                .iter()
                .map(|branch| strip_leading_article(&branch.description()).to_string())
                .collect::<Vec<_>>();
            let target = format!("target {}", join_with_or(&target_arms));
            return format!(
                "The owner of {target} puts it on their choice of the top or bottom of their library"
            );
        }
        if choose_spec_is_plural(&move_choice.target) {
            return format!(
                "Put {target} on their owners' choice of the top or bottom of their owners' libraries"
            );
        }
        return format!(
            "{} owner puts it on their choice of the top or bottom of their library",
            describe_possessive_choose_spec(&move_choice.target)
        );
    }
    if let Some(move_to_zone) = effect.downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move) {
        // "put the top card of the pile you exiled into your hand" (Parallel
        // Thoughts): the random member of the shuffled face-down pile reads
        // as the authored pile reference.
        if move_to_zone.target_reference_surface
            == Some(ironsmith_core::SearchResultReferenceSurface::TopCardOfExiledPile)
        {
            let mut plain = move_to_zone.clone();
            plain.target_reference_surface = None;
            let rendered = describe_effect(&Effect::new(plain));
            let pile = ironsmith_core::SearchResultReferenceSurface::TopCardOfExiledPile.as_str();
            let reference = describe_choose_spec(&move_to_zone.target);
            if !reference.is_empty() && rendered.contains(&reference) {
                return rendered.replacen(&reference, pile, 1);
            }
            // The moved object is the phrase between "put" and "into".
            let lower = rendered.to_ascii_lowercase();
            if let Some(start) = lower.find("put ")
                && let Some(relative_end) = lower[start + 4..].find(" into ")
            {
                let end = start + 4 + relative_end;
                return format!("{}{pile}{}", &rendered[..start + 4], &rendered[end..]);
            }
        }
        if let Some(filter) = move_to_zone.enters_tapped_if.as_ref() {
            // "If a land enters this way, it enters tapped": a per-object
            // entry status that follows the whole move.
            let mut plain_move = move_to_zone.clone();
            plain_move.enters_tapped_if = None;
            let rendered = describe_effect(&Effect::new(plain_move));
            let body = rendered.strip_suffix('.').unwrap_or(&rendered);
            return format!(
                "{body}. If {} enters this way, it enters tapped",
                with_indefinite_article(&filter.description())
            );
        }
        if move_to_zone.enters_with_noted_counters.is_some() {
            // "return that exiled card to the battlefield ... with the noted
            // number and kind of counters on it" (Tawnos's Coffin).
            let mut plain_move = move_to_zone.clone();
            plain_move.enters_with_noted_counters = None;
            let rendered = describe_effect(&Effect::new(plain_move));
            return match rendered.strip_suffix('.') {
                Some(body) => {
                    format!("{body} with the noted number and kind of counters on it.")
                }
                None => format!("{rendered} with the noted number and kind of counters on it"),
            };
        }
        // "It has flying and is an Angel in addition to its other types"
        // (Valkyrie's Call): keyword grants owned by the arrival are its
        // descriptive rider (CR 611.2e), with any added subtypes.
        if !move_to_zone.entry_modifications.is_empty()
            && let Some(keywords) = move_to_zone
                .entry_modifications
                .iter()
                .map(|modification| match modification {
                    crate::continuous::Modification::AddAbility(ability) if ability.is_keyword() => {
                        Some(ability.display().to_ascii_lowercase())
                    }
                    _ => None,
                })
                .collect::<Option<Vec<_>>>()
            && move_to_zone.entry_type_changes.as_ref().is_none_or(|changes| {
                changes.base_power_toughness.is_none() && changes.minimum_x.is_none()
                    && changes.set_card_types.is_none() && changes.color_changes.is_empty()
                    && changes.added_card_types.is_empty()
                    && changes.removed_subtype_families.is_empty()
                    && !changes.added_subtypes.is_empty()
            })
        {
            let mut plain = move_to_zone.clone();
            plain.entry_modifications.clear();
            plain.entry_type_changes = None;
            let movement = describe_effect(&Effect::new(plain));
            let types = move_to_zone
                .entry_type_changes
                .as_ref()
                .map(|changes| {
                    let kinds = changes
                        .added_subtypes
                        .iter()
                        .map(|subtype| subtype.to_string())
                        .collect::<Vec<_>>()
                        .join(" ");
                    format!(" and is {} in addition to its other types", with_indefinite_article(&kinds))
                })
                .unwrap_or_default();
            return format!(
                "{}. It has {}{types}",
                movement.trim_end_matches('.'),
                join_with_and(&keywords)
            );
        }
        if let Some(text) = describe_move_entering_as_typed_object_with_ability(move_to_zone) {
            return text;
        }
        // "It's a 1/1 Spirit creature with flying in addition to its other
        // types" (Abuelo's Awakening): keyword grants owned by an additive
        // typed arrival read inside its description (CR 611.2e).
        if let Some(keywords) = entry_keyword_grants(move_to_zone)
            && !keywords.is_empty()
            && let Some(text) = describe_additive_entry_rider(move_to_zone, &keywords)
        {
            return text;
        }
        if !move_to_zone.entry_modifications.is_empty() {
            let mut plain = move_to_zone.clone();
            plain.entry_modifications.clear();
            let movement = describe_effect(&Effect::new(plain));
            let grants = move_to_zone.entry_modifications.iter().map(|modification| {
                describe_effect(&Effect::new(crate::effects::ApplyContinuousEffect::with_spec(
                    ChooseSpec::Tagged(crate::tag::TagKey::from("__it__")),
                    modification.clone(), crate::Until::Forever,
                )))
            }).collect::<Vec<_>>();
            return format!("{}. As it enters, {}", movement.trim_end_matches('.'), grants.join(". "));
        }
        if let Some(changes) = &move_to_zone.entry_type_changes {
            // Recognize the keyword from its complete entry operations. Any
            // extra move rider remains in the expanded rendering below.
            if changes.minimum_x.is_none() && changes.base_power_toughness.is_none()
                && changes.set_card_types.is_none() && changes.color_changes.is_empty()
                && changes.added_card_types == [crate::types::CardType::Artifact, crate::types::CardType::Creature]
                && changes.removed_subtype_families == [crate::types::SubtypeFamily::Creature]
                && changes.added_subtypes == [crate::types::Subtype::Borg]
                && let [counter] = move_to_zone.enters_with_counters.as_slice()
                && counter.counter_type == crate::object::CounterType::PlusOnePlusOne
                && counter.amount.unhinted() == &Value::Fixed(1)
                && counter.condition.is_none()
                && counter.object_filter.is_none()
            {
                let mut plain = move_to_zone.clone();
                plain.entry_type_changes = None;
                plain.enters_with_counters.clear();
                let rendered = describe_effect(&Effect::new(plain));
                let body = rendered.trim_end_matches('.');
                if let Some(target) = body.strip_prefix("Put ")
                    .and_then(|body| body.strip_suffix(" onto the battlefield under your control"))
                    .or_else(|| body.strip_prefix("Return ")
                        .and_then(|body| body.strip_suffix(" to the battlefield under your control")))
                    .or_else(|| body.strip_prefix("Move ")
                        .and_then(|body| body.strip_suffix(" to the battlefield under your control")))
                {
                    return format!("Assimilate {target}");
                }
            }
            let mut plain_move = move_to_zone.clone();
            plain_move.entry_type_changes = None;
            let rendered = describe_effect(&Effect::new(plain_move));
            // Purely additive entry changes read as Oracle's "It's a black
            // Zombie in addition to its other colors and types".
            if let Some(text) = describe_additive_entry_rider(move_to_zone, &[]) {
                return text;
            }
            let mut clauses = changes.removed_subtype_families.iter()
                .map(|family| format!("it loses all {}s", family.type_phrase())).collect::<Vec<_>>();
            if let Some(types)=&changes.set_card_types {
                clauses.push(format!("it is {} and loses its other card types",
                    types.iter().map(|kind|kind.name()).collect::<Vec<_>>().join(" and ")));
            }
            for change in &changes.color_changes {
                let (colors, additive) = match change {
                    ironsmith_core::effect::BattlefieldEntryColorChange::Add(colors) => (*colors, true),
                    ironsmith_core::effect::BattlefieldEntryColorChange::Set(colors) => (*colors, false),
                };
                let names = crate::color::Color::ALL.into_iter().filter(|color| colors.contains(*color))
                    .map(|color| color.name()).collect::<Vec<_>>();
                let color = if names.is_empty() { "colorless".into() } else { names.join(" and ") };
                clauses.push(format!("it is {color}{}", if additive { " in addition to its other colors" } else { "" }));
            }
            if !changes.added_card_types.is_empty() {
                clauses.push(format!("it is {} in addition to its other types",
                    changes.added_card_types.iter().map(|kind| kind.name()).collect::<Vec<_>>().join(" and ")));
            }
            if !changes.added_subtypes.is_empty() {
                clauses.push(format!("it has the {} subtypes in addition to its other subtypes",
                    changes.added_subtypes.iter().map(|kind| format!("{kind}")).collect::<Vec<_>>().join(" and ")));
            }
            if let Some((power, toughness)) = changes.base_power_toughness {
                clauses.push(format!("its base power and toughness are {power}/{toughness}"));
            }
            let prefix = changes.minimum_x.map_or_else(|| "As it enters".to_owned(),
                |minimum| format!("If X is {minimum} or more, as it enters"));
            return format!("{}. {prefix}, {}", rendered.trim_end_matches('.'), clauses.join(", and "));
        }
        if move_to_zone.enters_as_non_aura {
            // "return this card to the battlefield ... as a non-Aura
            // enchantment": the entry type change follows the whole move.
            let mut plain_move = move_to_zone.clone();
            plain_move.enters_as_non_aura = false;
            let rendered = describe_effect(&Effect::new(plain_move));
            return match rendered.strip_suffix('.') {
                Some(body) => format!("{body} as a non-Aura enchantment."),
                None => format!("{rendered} as a non-Aura enchantment"),
            };
        }
        if move_to_zone.actor_surface.is_some() || move_to_zone.target_plural_surface {
            let mut canonical_move = move_to_zone.clone();
            canonical_move.actor_surface = None;
            canonical_move.target_plural_surface = false;
            // "they put it on the bottom of their library" (Clash of
            // Elements): an actor aliased to the moved object's owner owns
            // the library.
            if let Some(actor @ PlayerFilter::AliasedOwnerOf(_)) = &move_to_zone.actor_surface
                && move_to_zone.zone == Zone::Library
                && move_to_zone.destination_player_surface.is_none()
            {
                canonical_move.destination_player_surface = Some(actor.clone());
            }
            // The actor's own zones read with "their" ("that player puts a
            // card from their hand on top of their library", "the defending
            // player puts it into their hand").
            let actor_owns_destination = move_to_zone.actor_surface.as_ref().is_some_and(|actor| {
                canonical_move.destination_player_surface.as_ref() == Some(actor)
                    && *actor != PlayerFilter::You
            });
            // A quantified target ("all cards exiled with it", "each card
            // exiled with it") already carries its own number; only an
            // object reference reads as the plural pronoun.
            let plural_tag = match move_to_zone.target.base() {
                ChooseSpec::Tagged(tag) if move_to_zone.target_plural_surface => Some(tag.clone()),
                _ => None,
            };
            let render_move = || match &move_to_zone.actor_surface {
                Some(actor) if actor_owns_destination => {
                    with_subject_player(actor, || describe_effect(&Effect::new(canonical_move)))
                }
                _ => describe_effect(&Effect::new(canonical_move)),
            };
            let mut rendered = match &plural_tag {
                Some(tag) => with_plural_reference_tag(tag, render_move),
                None => render_move(),
            };

            if let Some(actor) = &move_to_zone.actor_surface {
                let subject = if move_to_zone.destination_player_surface.as_ref() == Some(actor)
                    && (move_to_zone.destination_player_reference_surface.is_some()
                        || (*actor != PlayerFilter::You && is_subject_player(actor)))
                {
                    "that player".to_string()
                } else {
                    describe_player_filter(actor)
                };
                let action = rendered;
                // "If they don't, they put it on the bottom of their library"
                // (Clash of Elements): an actor aliased to the moved object's
                // owner continues the pronoun of the preceding clause, and
                // that owner's library is theirs.
                let (subject, action) = if matches!(actor, PlayerFilter::AliasedOwnerOf(_))
                    && move_to_zone.zone == Zone::Library
                    && subject == "that player"
                {
                    ("they".to_string(), action)
                } else {
                    (subject, action)
                };
                let action = lowercase_first(&action);
                let action = if subject == "you" || subject == "they" {
                    normalize_you_verb_phrase(&action)
                } else {
                    normalize_third_person_verb_phrase(&action)
                };
                rendered = format!("{} {action}", capitalize_first(&subject));
            }
            return rendered;
        }
        if let Some(surface) = &move_to_zone.exiled_with_source_surface {
            let mut semantic_surface = surface.clone();
            match move_to_zone.verb_surface {
                ironsmith_core::MoveToZoneVerbSurface::Canonical => {}
                ironsmith_core::MoveToZoneVerbSurface::Put => {
                    semantic_surface.verb = ironsmith_core::ExiledWithSourceMoveVerbSurface::Put;
                }
                ironsmith_core::MoveToZoneVerbSurface::Return => {
                    semantic_surface.verb = ironsmith_core::ExiledWithSourceMoveVerbSurface::Return;
                }
            }
            if semantic_surface.subject
                == ironsmith_core::ExiledWithSourceSubjectSurface::EachCard
                && !matches!(move_to_zone.target.base(), ChooseSpec::All(_))
                && move_to_zone.target.count().is_single()
            {
                semantic_surface.subject =
                    ironsmith_core::ExiledWithSourceSubjectSurface::OneCard;
            }
            let rendered = describe_exiled_with_source_move(
                &semantic_surface,
                move_to_zone.zone,
                move_to_zone.destination_player_surface.as_ref(),
                Some(&move_to_zone.battlefield_controller),
                move_to_zone.enters_tapped,
                Some((move_to_zone.to_top, move_to_zone.library_order.as_ref())),
            );
            let excludes_source_card = matches!(
                move_to_zone.target.base(),
                ChooseSpec::Object(filter) | ChooseSpec::All(filter)
                    if filter.other
                        && matches!(
                            semantic_surface.subject,
                            ironsmith_core::ExiledWithSourceSubjectSurface::AllCards
                        )
                        && matches!(
                            semantic_surface.source,
                            ironsmith_core::ExiledWithSourceReferenceSurface::Source(_)
                        )
            );
            if excludes_source_card && move_to_zone.zone == Zone::Battlefield {
            }
            return if move_to_zone.zone == Zone::Battlefield {
                append_battlefield_entry_counter_surface(
                    rendered,
                    &move_to_zone.enters_with_counters,
                )
            } else {
                rendered
            };
        }
        let order_suffix = match move_to_zone.library_order.as_ref() {
            Some(crate::effects::LibraryPlacementOrder::Random) => " in a random order",
            Some(crate::effects::LibraryPlacementOrder::ChosenBy(_)) | Some(crate::effects::LibraryPlacementOrder::Owners) => " in any order",
            None => "",
        };
        let target = if move_to_zone.zone == Zone::Battlefield
            && let Some(owner) = graveyard_owner_from_spec(&move_to_zone.target)
        {
            let target_text =
                describe_choose_spec_without_graveyard_zone(&move_to_zone.target);
            let from_text = match owner {
                Some(owner) => format!(
                    "{} graveyard",
                    describe_possessive_graveyard_owner_filter(&owner)
                ),
                // "up to two target creature cards from a single graveyard"
                // (Push // Pull).
                None if matches!(
                    move_to_zone.target.base(),
                    ChooseSpec::Object(filter) if filter.single_graveyard
                ) =>
                {
                    "a single graveyard".to_string()
                }
                None if choose_spec_allows_multiple(&move_to_zone.target) => {
                    "graveyards".to_string()
                }
                None => "a graveyard".to_string(),
            };
            let history_clause =
                graveyard_entry_history_clause_for_spec(&move_to_zone.target);
            format!("{target_text} from {from_text}{history_clause}")
        } else if move_to_zone.zone == Zone::Battlefield
            && let Some(target) = describe_hand_or_graveyard_choice_target(&move_to_zone.target)
        {
            target
        } else if let Some(
            surface @ (ironsmith_core::SearchResultReferenceSurface::ThatCard
            | ironsmith_core::SearchResultReferenceSurface::TheCard),
        ) = move_to_zone.target_reference_surface
            && matches!(move_to_zone.target.base(), ChooseSpec::Tagged(_))
        {
            // "put that card onto the battlefield": the authored noun of the
            // singular back-reference.
            surface.as_str().to_string()
        } else if move_to_zone.library_order.is_some()
            && let ChooseSpec::Tagged(tag) = move_to_zone.target.base()
        {
            if tag.as_str() == "rest" {
                "the rest".to_string()
            } else {
                "those cards".to_string()
            }
        } else {
            describe_choose_spec(&move_to_zone.target)
        };
        let contextual_destination = match (
            move_to_zone.destination_player_surface.as_ref(),
            move_to_zone.destination_player_reference_surface,
            move_to_zone.target.base(),
        ) {
            (
                None,
                Some(ironsmith_core::DestinationPlayerReferenceSurface::ThatPlayer),
                ChooseSpec::Tagged(_),
            ) => Some("that player's".to_string()),
            // The clause's own subject owns the destination: "that player
            // puts it into their hand".
            (Some(player), _, _) if is_subject_player(player) => Some("their".to_string()),
            (Some(player), reference_surface, _) => Some(match reference_surface {
                Some(ironsmith_core::DestinationPlayerReferenceSurface::Pronoun) => {
                    "their".to_string()
                }
                Some(ironsmith_core::DestinationPlayerReferenceSurface::ThatPlayer) => {
                    "that player's".to_string()
                }
                None if matches!(player, PlayerFilter::AliasedTarget(_)) => {
                    "that player's".to_string()
                }
                None => describe_possessive_player_filter(player),
            }),
            _ => None,
        };
        // The authored "put"/"return" voice of the move picks its verb and
        // destination preposition; a canonical move keeps each branch's own.
        let voice = |canonical_put: bool| -> (&'static str, &'static str) {
            let put = match move_to_zone.verb_surface {
                ironsmith_core::MoveToZoneVerbSurface::Canonical => canonical_put,
                ironsmith_core::MoveToZoneVerbSurface::Put => true,
                ironsmith_core::MoveToZoneVerbSurface::Return => false,
            };
            match (put, move_to_zone.zone) {
                (false, _) => ("Return", "to"),
                (true, Zone::Battlefield) => ("Put", "onto"),
                (true, _) => ("Put", "into"),
            }
        };
        let put_into_exile =
            move_to_zone.verb_surface == ironsmith_core::MoveToZoneVerbSurface::Put;
        let rendered = match move_to_zone.zone {
            Zone::Exile => {
                if let Some(owner) = graveyard_owner_from_spec(&move_to_zone.target) {
                    let mut target_text =
                        describe_choose_spec_without_graveyard_zone(&move_to_zone.target);
                    if move_to_zone.target.count().is_random()
                        && !target_text.to_ascii_lowercase().contains(" at random")
                    {
                        target_text.push_str(" at random");
                    }
                    let from_text = match owner {
                        Some(owner) => {
                            format!(
                                "{} graveyard",
                                describe_possessive_graveyard_owner_filter(&owner)
                            )
                        }
                        None => "a graveyard".to_string(),
                    };
                    let history_clause =
                        graveyard_entry_history_clause_for_spec(&move_to_zone.target);
                    if put_into_exile {
                        format!("Put {target_text} from {from_text}{history_clause} into exile")
                    } else {
                        format!("Exile {target_text} from {from_text}{history_clause}")
                    }
                } else if put_into_exile {
                    format!("Put {target} into exile")
                } else {
                    format!("Exile {target}")
                }
            }
            Zone::Graveyard => {
                if let ChooseSpec::Tagged(tag) = move_to_zone.target.base()
                    && crate::cards::is_sentence_helper_tag(tag.as_str(), "exiled")
                {
                    let (verb, preposition) = voice(false);
                    format!("{verb} those cards {preposition} their owners' graveyards")
                } else if let ChooseSpec::All(filter) = move_to_zone.target.base()
                    && is_source_exiled_cards_filter(filter)
                {
                    let (verb, preposition) = voice(true);
                    format!("{verb} each card exiled with this artifact {preposition} its owner's graveyard")
                } else {
                    let target = describe_owned_exile_card_target(&move_to_zone.target)
                        .or_else(|| describe_simple_exiled_card_target(&move_to_zone.target))
                        .unwrap_or_else(|| target.clone());
                    let (verb, preposition) = voice(true);
                    if let Some(owner) = &contextual_destination {
                        format!("{verb} {target} {preposition} {owner} graveyard")
                    } else if choose_spec_allows_multiple(&move_to_zone.target) {
                        format!("{verb} {target} {preposition} their owners' graveyards")
                    } else {
                        format!("{verb} {target} {preposition} its owner's graveyard")
                    }
                }
            }
            Zone::Hand => {
                if matches!(
                    move_to_zone.target.base(),
                    ChooseSpec::Object(filter)
                        if filter.zone == Some(Zone::Command)
                            && filter.is_commander
                            && filter.owner == Some(PlayerFilter::You)
                ) {
                    return "Put your commander into your hand from the command zone".to_string();
                }
                if let Some(owner) = graveyard_owner_from_spec(&move_to_zone.target) {
                    let target_text =
                        describe_choose_spec_without_graveyard_zone(&move_to_zone.target);
                    let from_text = match &owner {
                        Some(owner) => format!(
                            "{} graveyard",
                            describe_possessive_graveyard_owner_filter(owner)
                        ),
                        None => "a graveyard".to_string(),
                    };
                    let to_text = contextual_destination.as_ref().map(|owner| format!("{owner} hand")).unwrap_or_else(|| match &owner {
                        Some(owner) => format!("{} hand", describe_possessive_player_filter(owner)),
                        None => owner_hand_phrase_for_spec(&move_to_zone.target).to_string(),
                    });
                    let history_clause =
                        graveyard_entry_history_clause_for_spec(&move_to_zone.target);
                    let (verb, preposition) = voice(false);
                    return format!(
                        "{verb} {target_text} from {from_text}{history_clause} {preposition} {to_text}"
                    );
                }
                let is_put = matches!(move_to_zone.target.base(), ChooseSpec::Tagged(tag)
                    if tag.as_str().starts_with("revealed_")
                        || crate::cards::is_sentence_helper_tag(tag.as_str(), "revealed")
                        || tag.as_str().starts_with("searched_")
                        || crate::cards::is_sentence_helper_tag(tag.as_str(), "searched")
                        || tag.as_str().starts_with("milled_")
                        || crate::cards::is_sentence_helper_tag(tag.as_str(), "milled")
                        || tag.as_str().starts_with("discarded_"));
                let (verb, preposition) = voice(is_put);
                if let Some(owner) = &contextual_destination {
                    format!("{verb} {target} {preposition} {owner} hand")
                } else {
                    format!(
                        "{verb} {target} {preposition} {}",
                        owner_hand_phrase_for_spec(&move_to_zone.target)
                    )
                }
            }
            Zone::Library => {
                if let Some(owner) = hand_owner_from_spec(&move_to_zone.target) {
                    let from_zone = match &owner {
                        Some(owner) => {
                            format!("{} hand", describe_possessive_player_filter(owner))
                        }
                        None => "a hand".to_string(),
                    };
                    let library = match &owner {
                        Some(owner) => {
                            format!("{} library", describe_possessive_player_filter(owner))
                        }
                        None => owner_library_phrase_for_spec(&move_to_zone.target).to_string(),
                    };
                    if matches!(move_to_zone.target.base(), ChooseSpec::All(_)) {
                        if move_to_zone.to_top {
                            return format!(
                                "Put the cards in {from_zone} on top of {library}{order_suffix}"
                            );
                        }
                        return format!(
                            "Put the cards in {from_zone} on the bottom of {library}{order_suffix}"
                        );
                    }
                    let cards = describe_card_choice_count(move_to_zone.target.count());
                    if move_to_zone.to_top {
                        return format!(
                            "Put {cards} from {from_zone} on top of {library}{order_suffix}"
                        );
                    }
                    return format!(
                        "Put {cards} from {from_zone} on the bottom of {library}{order_suffix}"
                    );
                }
                if let Some(owner) = graveyard_owner_from_spec(&move_to_zone.target) {
                    let cards = describe_choose_spec_without_graveyard_zone(&move_to_zone.target);
                    let from_zone = match &owner {
                        Some(owner) => {
                            format!(
                                "{} graveyard",
                                describe_possessive_graveyard_owner_filter(owner)
                            )
                        }
                        None => "a graveyard".to_string(),
                    };
                    let library = match &owner {
                        Some(owner) => {
                            format!("{} library", describe_possessive_player_filter(owner))
                        }
                        None => owner_library_phrase_for_spec(&move_to_zone.target).to_string(),
                    };
                    if move_to_zone.to_top {
                        return format!(
                            "Put {cards} from {from_zone} on top of {library}{order_suffix}"
                        );
                    }
                    return format!(
                        "Put {cards} from {from_zone} on the bottom of {library}{order_suffix}"
                    );
                }
                if move_to_zone.to_top {
                    format!(
                        "Put {target} on top of {}{order_suffix}",
                        contextual_destination
                            .as_ref()
                            .map(|owner| format!("{owner} library"))
                            .unwrap_or_else(|| owner_library_phrase_for_spec(&move_to_zone.target).to_string())
                    )
                } else {
                    format!(
                        "Put {target} on the bottom of {}{order_suffix}",
                        contextual_destination
                            .as_ref()
                            .map(|owner| format!("{owner} library"))
                            .unwrap_or_else(|| owner_library_phrase_for_spec(&move_to_zone.target).to_string())
                    )
                }
            }
            Zone::Battlefield => {
                let source_from_exile_target =
                    describe_source_card_from_qualified_zone_target(&move_to_zone.target);
                let target = if let Some(target) = source_from_exile_target {
                    target.to_string()
                } else if let ChooseSpec::All(filter) = &move_to_zone.target
                    && filter.tagged_constraints.iter().any(|constraint| {
                        constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                            && crate::cards::is_sentence_helper_tag(
                                constraint.tag.as_str(),
                                "exiled",
                            )
                    })
                {
                    "the exiled cards".to_string()
                } else if let ChooseSpec::Tagged(tag) = &move_to_zone.target
                    && tag.as_str() == "triggering"
                {
                    match move_to_zone.target_reference_surface {
                        Some(
                            surface @ (ironsmith_core::SearchResultReferenceSurface::ThatCard
                            | ironsmith_core::SearchResultReferenceSurface::TheCard),
                        ) => surface.as_str().to_string(),
                        _ => if is_plural_reference_tag(tag) { "them" } else { "it" }.to_string(),
                    }
                } else if is_source_damaged_death_graveyard_card_spec(&move_to_zone.target) {
                    "that card".to_string()
                } else if matches!(move_to_zone.target, ChooseSpec::Iterated)
                    && let Some(
                        surface @ (ironsmith_core::SearchResultReferenceSurface::ThatCard
                        | ironsmith_core::SearchResultReferenceSurface::TheCard),
                    ) = move_to_zone.target_reference_surface
                {
                    surface.as_str().to_string()
                } else {
                    target
                };
                let owner_control_suffix = if choose_spec_allows_multiple(&move_to_zone.target)
                    || matches!(move_to_zone.target.base(), ChooseSpec::Tagged(tag) if is_plural_reference_tag(tag))
                {
                    // Returned one by one ("each of them"), each card enters
                    // under its own owner's control.
                    if entry_counters_return_each_of_them(
                        &move_to_zone.enters_with_counters,
                    ) {
                        " under its owner's control"
                    } else {
                        " under their owners' control"
                    }
                } else {
                    match target.to_ascii_lowercase().as_str() {
                        "him" | "himself" => " under his owner's control",
                        "her" | "herself" => " under her owner's control",
                        "them" | "themselves" => " under their owner's control",
                        _ if crate::compiled_text::returned_set_is_plural() => {
                            " under their owner's control"
                        }
                        _ => " under its owner's control",
                    }
                };
                let tapped_suffix = if move_to_zone.enters_tapped {
                    " tapped"
                } else {
                    ""
                };
                // "put it onto the battlefield tapped and attacking defending
                // player or a planeswalker they control" (Hans Eriksson).
                let attacking_suffix = if move_to_zone.enters_attacking {
                    match &move_to_zone.attack_target_mode {
                        Some(crate::effects::MoveToZoneAttackTargetMode::PlayerOrPlaneswalkerControlledBy(
                            player,
                        )) if !matches!(player, PlayerFilter::DamagedPlayer) => format!(
                            " and attacking {} or a planeswalker they control",
                            describe_player_filter(player)
                        ),
                        _ => " and attacking".to_string(),
                    }
                } else {
                    String::new()
                };
                let face_down_suffix = if move_to_zone.enters_face_down {
                    " face down"
                } else {
                    ""
                };
                // "tapped and transformed" (CR 712 Ojer return triggers).
                let transformed_suffix = if move_to_zone.enters_transformed
                    && move_to_zone.enters_tapped
                    && !move_to_zone.enters_attacking
                    && !move_to_zone.enters_face_down
                {
                    " and transformed"
                } else if move_to_zone.enters_transformed {
                    " transformed"
                } else {
                    ""
                };
                let controller_suffix = match move_to_zone.battlefield_controller {
                    crate::effects::BattlefieldController::Preserve => "",
                    crate::effects::BattlefieldController::Owner => owner_control_suffix,
                    crate::effects::BattlefieldController::You => " under your control",
                };
                // "put a creature card from your hand onto the battlefield
                // blocking that creature" (Aetherplasm, CR 509.4).
                let blocking_suffix = move_to_zone
                    .enters_blocking
                    .as_ref()
                    .map(|attacker| format!(" blocking {}", describe_choose_spec(attacker)))
                    .unwrap_or_default();
                let controller_suffix = format!("{controller_suffix}{blocking_suffix}");
                let controller_suffix = controller_suffix.as_str();
                if source_from_exile_target.is_some() {
                    if matches!(
                        move_to_zone.battlefield_controller,
                        crate::effects::BattlefieldController::Owner
                    ) {
                        {
                            let (verb, preposition) = voice(false);
                            format!(
                                "{verb} {target} {preposition} the battlefield{tapped_suffix}{attacking_suffix}{face_down_suffix}{transformed_suffix}{controller_suffix}"
                            )
                        }
                    } else {
                        {
                            let (verb, preposition) = voice(true);
                            format!(
                                "{verb} {target} {preposition} the battlefield{tapped_suffix}{attacking_suffix}{face_down_suffix}{transformed_suffix}{controller_suffix}"
                            )
                        }
                    }
                } else if let crate::target::ChooseSpec::Tagged(tag) = &move_to_zone.target
                    && (tag.as_str() == "triggering"
                        || tag.as_str() == crate::tag::SOURCE_EXILED_TAG
                        || tag.as_str().starts_with("exiled_")
                        || crate::cards::is_sentence_helper_tag(tag.as_str(), "exiled"))
                {
                    let (verb, preposition) = voice(false);
                    format!(
                        "{verb} {target} {preposition} the battlefield{tapped_suffix}{attacking_suffix}{face_down_suffix}{transformed_suffix}{controller_suffix}"
                    )
                } else {
                    // "put up to X land cards from your hand onto the
                    // battlefield": the hand is the move's origin.
                    let target = target
                        .strip_suffix(" in your hand")
                        .map(|cards| format!("{cards} from your hand"))
                        .unwrap_or(target);
                    // "... onto the battlefield under your control. It enters
                    // tapped and attacking that player." (Shark Shredder):
                    // the attacked player is the damaged player.
                    if move_to_zone.enters_attacking
                        && matches!(
                            move_to_zone.attack_target_mode,
                            Some(crate::effects::MoveToZoneAttackTargetMode::Player(
                                PlayerFilter::DamagedPlayer
                            ))
                        )
                    {
                        let entry = if move_to_zone.enters_tapped {
                            "tapped and attacking"
                        } else {
                            "attacking"
                        };
                        let (verb, preposition) = voice(true);
                        return format!(
                            "{verb} {target} {preposition} the battlefield{face_down_suffix}{transformed_suffix}{controller_suffix}. It enters {entry} that player"
                        );
                    }
                    // "... with total mana value X or less ..., where X is
                    // the result" (Ancient Brass Dragon).
                    let where_x = if target.contains(" X ") && !target.contains("where X is") {
                        choose_spec_filter_where_x_clause(&move_to_zone.target).unwrap_or_default()
                    } else {
                        String::new()
                    };
                    let (verb, preposition) = voice(true);
                    format!(
                        "{verb} {target} {preposition} the battlefield{tapped_suffix}{attacking_suffix}{face_down_suffix}{transformed_suffix}{controller_suffix}{where_x}"
                    )
                }
            }
            Zone::Stack => format!("Put {target} on the stack"),
            Zone::Command
                if move_to_zone.verb_surface == ironsmith_core::MoveToZoneVerbSurface::Return =>
            {
                format!("Return {target} to the command zone")
            }
            Zone::Command => format!("Move {target} to the command zone"),
            Zone::Ante => format!("Ante {target}"),
            Zone::OutsideGame => format!("Move {target} outside the game"),
        };
        // A non-battlefield move can also carry its counters ("Exile this with
        // three time counters on it"); only the inline surface makes sense
        // outside a battlefield-entry event.
        return if move_to_zone.zone == Zone::Battlefield
            || move_to_zone.enters_with_counters.iter().all(|counter| {
                counter.surface == ironsmith_core::BattlefieldEntryCounterSurface::Inline
            })
        {
            append_battlefield_entry_counter_surface(
                rendered,
                &move_to_zone.enters_with_counters,
            )
        } else {
            rendered
        };
    }
    let describe_library_top_position = |position: &crate::effect::Value| match position {
        crate::effect::Value::Add(left, right)
            if matches!(right.as_ref(), crate::effect::Value::Fixed(1))
                && value_prefers_where_x(left) =>
        {
            format!(
                "just beneath the top X cards, where X is {}",
                describe_where_x_basis(left).unwrap_or_else(|| describe_value(left))
            )
        }
        crate::effect::Value::Add(left, right)
            if matches!(left.as_ref(), crate::effect::Value::Fixed(1))
                && value_prefers_where_x(right) =>
        {
            format!(
                "just beneath the top X cards, where X is {}",
                describe_where_x_basis(right).unwrap_or_else(|| describe_value(right))
            )
        }
        crate::effect::Value::Add(left, right)
            if matches!(
                (left.as_ref(), right.as_ref()),
                (crate::effect::Value::X, crate::effect::Value::Fixed(1))
                    | (crate::effect::Value::Fixed(1), crate::effect::Value::X)
            ) =>
        {
            "just beneath the top X cards".to_string()
        }
        _ => library_position_from_top_text(position, false),
    };
    if let Some(move_to_nth) =
        effect.downcast_ref::<crate::effects::MoveToLibraryNthFromTopEffect>()
    {
        let target = describe_choose_spec(&move_to_nth.target);
        return format!(
            "Put {target} into {} {}",
            owner_library_phrase_for_spec(&move_to_nth.target),
            describe_library_top_position(&move_to_nth.position)
        );
    }
    if let Some(put_onto_battlefield) =
        effect.downcast_ref::<crate::effects::PutOntoBattlefieldEffect>()
    {
        let target = describe_source_card_from_qualified_zone_target(&put_onto_battlefield.target)
            .map(str::to_string)
            .unwrap_or_else(|| describe_choose_spec(&put_onto_battlefield.target));
        let mut text = format!("Put {target} onto the battlefield");
        if put_onto_battlefield.tapped {
            text.push_str(" tapped");
        }
        if !matches!(&put_onto_battlefield.controller, PlayerFilter::You) {
            text.push_str(&format!(" under {} control",
                describe_possessive_player_filter(&put_onto_battlefield.controller)));
        }
        return text;
    }
    if let Some(exile) = effect.downcast_ref::<crate::effects::ExileEffect>() {
        // "exile up to two creature cards from among them" (Dubious
        // Challenge): a counted choice from the looked-at collection.
        if !exile.face_down
            && !exile.turn_face_up
            && let ChooseSpec::WithCount(inner, count) = &exile.spec
            && !count.is_single()
            && let ChooseSpec::Object(filter) = inner.as_ref()
            && let [constraint] = filter.tagged_constraints.as_slice()
            && constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
            && (crate::cards::is_sentence_helper_tag(constraint.tag.as_str(), "revealed")
                || crate::cards::is_sentence_helper_tag(constraint.tag.as_str(), "looked"))
        {
            let mut pool_member = filter.clone();
            pool_member.tagged_constraints.clear();
            pool_member.zone = None;
            let counted = describe_choose_spec(&ChooseSpec::WithCount(
                Box::new(ChooseSpec::Object(pool_member)),
                *count,
            ));
            return format!("Exile {counted} from among them");
        }
        // "exile all cards from your graveyard" (Grip of Amnesia's unless
        // cost): every nontoken object a player owns in their graveyard.
        if !exile.face_down
            && !exile.turn_face_up
            && let ChooseSpec::All(filter) = &exile.spec
            && filter.nontoken
            && filter.zone == Some(Zone::Graveyard)
            && let Some(owner) = filter.owner.as_ref()
            && (ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                nontoken: false,
                zone: None,
                owner: None,
                union_surface: Default::default(),
                ..ironsmith_core::filter_model::ObjectFilterFields::from(filter.clone())
            })) == ObjectFilter::default()
        {
            return format!(
                "Exile all cards from {} graveyard",
                describe_possessive_player_filter(owner)
            );
        }
        if !exile.face_down && !exile.turn_face_up
            && let ChooseSpec::All(filter) = &exile.spec
            && let Some(rendered) = (|| {
                let mut outer = filter.clone();
                let branches = std::mem::take(&mut outer.any_of);
                if outer != ObjectFilter::default() || branches.len() < 2
                    || branches.first()? != &ObjectFilter::source().in_zone(Zone::Battlefield)
                {
                    return None;
                }
                let mut operands = vec!["this permanent".to_string()];
                operands.extend(branches.into_iter().skip(1).map(|branch| {
                    describe_choose_spec(&ChooseSpec::All(branch))
                }));
                Some(format!("Exile {}", join_with_and(&operands)))
            })()
        {
            return rendered;
        }
        if !exile.face_down && !exile.turn_face_up
            && let ChooseSpec::WithCount(inner, count) = &exile.spec
            && count.is_single() && !count.random
            && let ChooseSpec::Object(filter) = inner.as_ref()
            && filter.owner.is_none() && filter.controller.is_none()
            && filter.prior_effect_action_surface() == Some(crate::effect::PriorEffectAction::Milled)
            && let Some(card) = describe_milled_graveyard_count_filter(filter)
            && let Some(noun) = card.strip_suffix(" milled this way")
        {
            return format!("Exile {} from among the cards milled this way", with_indefinite_article(noun));
        }
        let face_down_suffix = if exile.face_down { " face down" } else { "" };
        // "Target player exiles all cards from their hand face down"
        // (Suppress, Induced Amnesia): a face-down exile of a whole hand is
        // performed by that hand's owner.
        if exile.face_down
            && let ChooseSpec::All(filter) = &exile.spec
            && filter.zone == Some(Zone::Hand)
            && let Some(owner @ PlayerFilter::Target(_)) = filter.owner.as_ref()
            && {
                let mut rest = filter.clone();
                rest.zone = None;
                rest.owner = None;
                rest.union_surface = Default::default();
                rest == ObjectFilter::default()
            }
        {
            let player = capitalize_first(&describe_player_filter(owner));
            return format!("{player} exiles all cards from their hand face down");
        }
        if !exile.face_down
            && let ChooseSpec::All(filter) = &exile.spec
            && let Some(rendered) = (|| {
                let mut outer = filter.clone();
                let branches = std::mem::take(&mut outer.any_of);
                let owner = outer.owner.take()?;
                let excluded_types = std::mem::take(&mut outer.excluded_card_types);
                if !matches!(
                    owner,
                    PlayerFilter::Target(inner)
                        if inner.as_ref() == &PlayerFilter::Opponent
                ) || excluded_types != [CardType::Creature, CardType::Land]
                    || outer != ObjectFilter::default()
                    || branches.len() != 2
                {
                    return None;
                }
                let mut zones = Vec::new();
                for mut branch in branches {
                    zones.push(branch.zone.take()?);
                    if branch != ObjectFilter::default() {
                        return None;
                    }
                }
                if !zones.contains(&Zone::Hand)
                    || !zones.contains(&Zone::Graveyard)
                    || zones[0] == zones[1]
                {
                    return None;
                }
                Some(
                    "Exile all noncreature, nonland cards from that player's hand and graveyard"
                        .to_string(),
                )
            })()
        {
            return rendered;
        }
        if !exile.face_down
            && let ChooseSpec::All(filter) = &exile.spec
            && let Some(rendered) = (|| {
                let mut outer = filter.clone();
                let branches = std::mem::take(&mut outer.any_of);
                if outer != ObjectFilter::default() || branches.len() < 3 {
                    return None;
                }

                let mut battlefield_types = Vec::new();
                let mut has_all_graveyard_cards = false;
                let mut has_all_hand_cards = false;
                for branch in branches {
                    let zone = branch.zone?;
                    let mut semantic = branch.clone();
                    semantic.zone = None;
                    let card_types = std::mem::take(&mut semantic.card_types);
                    if semantic != ObjectFilter::default() {
                        return None;
                    }
                    match zone {
                        Zone::Battlefield if !card_types.is_empty() => {
                            battlefield_types.extend(card_types);
                        }
                        Zone::Graveyard if card_types.is_empty() && !has_all_graveyard_cards => {
                            has_all_graveyard_cards = true;
                        }
                        Zone::Hand if card_types.is_empty() && !has_all_hand_cards => {
                            has_all_hand_cards = true;
                        }
                        _ => return None,
                    }
                }
                if battlefield_types.is_empty()
                    || !has_all_graveyard_cards
                    || !has_all_hand_cards
                {
                    return None;
                }
                let mut unique_types = Vec::new();
                for card_type in battlefield_types {
                    if unique_types.contains(&card_type) {
                        return None;
                    }
                    unique_types.push(card_type);
                }
                let permanent_domains = unique_types
                    .iter()
                    .map(|card_type| pluralize_noun_phrase(card_type.name()))
                    .collect::<Vec<_>>();
                Some(format!(
                    "Exile all {} from the battlefield, all cards from all graveyards, and all cards from all hands",
                    join_with_and(&permanent_domains)
                ))
            })()
        {
            return rendered;
        }
        if let ChooseSpec::Object(filter) = exile.spec.base()
            && filter.zone == Some(Zone::Graveyard)
            && filter.one_per_card_type
        {
            let from = match filter.owner.as_ref() {
                Some(PlayerFilter::Defending) => "defending player's graveyard".to_string(),
                Some(owner) => format!(
                    "{} graveyard",
                    describe_possessive_graveyard_owner_filter(owner)
                ),
                None if filter.single_graveyard => "a single graveyard".to_string(),
                None => "graveyards".to_string(),
            };
            let target = if exile.spec.is_target() { "target " } else { "" };
            let nonland = if filter.excluded_card_types.as_slice() == [CardType::Land] {
                "nonland "
            } else {
                ""
            };
            return format!(
                "Exile up to one {target}{nonland}card of each card type from {from}{face_down_suffix}"
            );
        }
        if let ChooseSpec::All(filter) = &exile.spec
            && has_vote_winners_tag(filter)
        {
            return format!(
                "Exile each permanent with the most votes or tied for most votes{face_down_suffix}"
            );
        }
        if let ChooseSpec::All(filter) = &exile.spec
            && filter.zone == Some(Zone::Graveyard)
            && filter.owner == Some(PlayerFilter::Opponent)
            && is_whole_graveyard_exile_filter(filter)
        {
            return format!("Exile each opponent's graveyard{face_down_suffix}");
        }
        if let ChooseSpec::All(filter) = &exile.spec
            && filter.zone == Some(Zone::Graveyard)
            && is_whole_graveyard_exile_filter(filter)
            && let Some(owner) = filter.owner.as_ref()
        {
            return format!(
                "Exile {} graveyard{face_down_suffix}",
                describe_possessive_graveyard_owner_filter(owner)
            );
        }
        if let ChooseSpec::All(filter) = &exile.spec
            && filter.zone == Some(Zone::Graveyard)
            && filter.owner.is_none()
            && !filter.single_graveyard
            && is_whole_graveyard_exile_filter(filter)
        {
            return format!("Exile all graveyards{face_down_suffix}");
        }
        // "exiles all cards with that name from their hand and graveyard"
        // (Legion's End): a same-name constraint over the owner's hand and
        // graveyard union.
        if let ChooseSpec::All(filter) = exile.spec.base()
            && let Some(owner) = filter.owner.as_ref()
            && let [constraint] = filter.tagged_constraints.as_slice()
            && constraint.relation == crate::filter::TaggedOpbjectRelation::SameNameAsTagged
            && filter.any_of.len() == 2
            && filter.any_of.contains(&ObjectFilter::default().in_zone(Zone::Hand))
            && filter.any_of.contains(&ObjectFilter::default().in_zone(Zone::Graveyard))
            && {
                let mut rest = filter.clone();
                rest.owner = None;
                rest.tagged_constraints.clear();
                rest.any_of.clear();
                rest == ObjectFilter::default()
            }
        {
            let possessive = describe_possessive_player_filter(owner);
            return format!(
                "Exile all cards with that name from {possessive} hand and graveyard{face_down_suffix}"
            );
        }
        let target = describe_choose_spec(&exile.spec);
        // "Exile all creature cards in all graveyards": an ownerless
        // graveyard set exiled wholesale spans every graveyard.
        if let ChooseSpec::All(filter) = &exile.spec
            && filter.zone == Some(Zone::Graveyard)
            && filter.owner.is_none()
            && !filter.single_graveyard
        {
            let every_graveyard = ironsmith_core::filter_model::with_counted_graveyards_surface(|| {
                describe_choose_spec(&exile.spec)
            });
            if every_graveyard != target {
                return format!("Exile {every_graveyard}{face_down_suffix}");
            }
        }
        if let Some(owner) = graveyard_owner_from_spec(&exile.spec) {
            let target = describe_choose_spec_without_graveyard_zone(&exile.spec);
            let from = match owner {
                Some(owner) => format!(
                    "{} graveyard",
                    describe_possessive_graveyard_owner_filter(&owner)
                ),
                None if graveyard_spec_is_single(&exile.spec) => {
                    "a single graveyard".to_string()
                }
                None if choose_spec_allows_multiple(&exile.spec) => "graveyards".to_string(),
                None => "a graveyard".to_string(),
            };
            let history_clause = graveyard_entry_history_clause_for_spec(&exile.spec);
            // "exile up to X target instant cards from your graveyard, where X
            // is the number of times Zethi was kicked" (multikicker count).
            let kicked_where = choose_spec_dynamic_count_value_where_clause(&exile.spec)
                .filter(|_| {
                    fn kicked_count(spec: &ChooseSpec) -> bool {
                        match spec {
                            ChooseSpec::SurfaceHinted { spec, .. } | ChooseSpec::Target(spec) => {
                                kicked_count(spec)
                            }
                            ChooseSpec::WithCountValue(_, _, value) => {
                                matches!(value.unhinted(), Value::KickCount)
                            }
                            _ => false,
                        }
                    }
                    kicked_count(&exile.spec)
                })
                .unwrap_or_default();
            let preposition = if graveyard_history_in_preposition() && !history_clause.is_empty() {
                "in"
            } else {
                "from"
            };
            return format!(
                "Exile {target} {preposition} {from}{history_clause}{kicked_where}{face_down_suffix}"
            );
        }
        if let Some(rest) = target.strip_prefix("all cards in ") {
            return format!("Exile all cards from {rest}{face_down_suffix}");
        }
        return format!("Exile {}{face_down_suffix}", target);
    }
    if let Some(exile_until) = effect.downcast_ref::<crate::effects::ExileUntilEffect>() {
        if exile_until.explicit_return_surface
            && exile_until.duration
                == crate::effects::ExileUntilDuration::SourceLeavesBattlefield
            && exile_until.leave_watcher.is_none()
            && exile_until.return_zone == Zone::Battlefield
        {
            let target = describe_choose_spec(&exile_until.spec);
            let plural = choose_spec_allows_multiple(&exile_until.spec);
            let return_object = if plural { "those cards" } else { "that card" };
            let owner_control = if plural {
                "under their owners' control"
            } else {
                "under its owner's control"
            };
            let face_down_suffix = if exile_until.face_down { " face down" } else { "" };
            return format!(
                "Exile {target}{face_down_suffix}. Return {return_object} to the battlefield {owner_control} when {} leaves the battlefield",
                crate::compiled_text::source_bound_reference("this permanent")
            );
        }
        let source_leaves = format!(
            "until {} leaves the battlefield",
            crate::compiled_text::source_bound_reference("this permanent")
        );
        let duration = match exile_until.duration {
            crate::effects::ExileUntilDuration::SourceLeavesBattlefield => {
                if let Some(watcher) = &exile_until.leave_watcher {
                    return format!(
                        "Exile {}{} until {} leaves the battlefield",
                        describe_choose_spec(&exile_until.spec),
                        if exile_until.face_down {
                            " face down"
                        } else {
                            ""
                        },
                        describe_choose_spec(watcher)
                    );
                }
                source_leaves.as_str()
            }
            duration => exile_until_duration_phrase(duration),
        };
        let face_down_suffix = if exile_until.face_down {
            " face down"
        } else {
            ""
        };
        // "Exile all artifacts and creatures with mana value 2 or less":
        // a wholesale exile of several card types names the conjunctive set.
        let target = match &exile_until.spec {
            ChooseSpec::All(filter) if filter.card_types.len() > 1 && filter.any_of.is_empty() => {
                let mut conjunctive = filter.clone();
                conjunctive.set_conjunctive_set_surface(true);
                describe_choose_spec(&ChooseSpec::All(conjunctive))
            }
            spec => describe_choose_spec(spec),
        };
        return format!("Exile {target}{face_down_suffix} {duration}");
    }
    if let Some(_haunt_exile) = effect.downcast_ref::<crate::effects::HauntExileEffect>() {
        return "Exile it haunting target creature".to_string();
    }
    if let Some(exile_when_source_leaves) =
        effect.downcast_ref::<crate::effects::ExileTaggedWhenSourceLeavesEffect>()
    {
        if exile_when_source_leaves
            .tag
            .as_str()
            .starts_with("created_")
        {
            return format!("Exile that token when {} leaves the battlefield", crate::compiled_text::source_bound_reference("this permanent"));
        }
        let tagged = ChooseSpec::Tagged(exile_when_source_leaves.tag.clone());
        return format!(
            "Exile {} when {} leaves the battlefield",
            describe_choose_spec(&tagged),
            crate::compiled_text::source_bound_reference("this permanent")
        );
    }
    if let Some(destroy) = effect.downcast_ref::<crate::effects::DestroyNoRegenerationEffect>() {
        let where_clause = choose_spec_dynamic_count_value_where_clause(&destroy.spec)
            .or_else(|| choose_spec_filter_where_x_clause(&destroy.spec))
            .unwrap_or_default();
        let base = format!("Destroy {}{where_clause}", describe_choose_spec(&destroy.spec));
        let group_noun = match destroy.spec.base() {
            ChooseSpec::All(filter) => match filter.card_types.as_slice() {
                [CardType::Artifact] => "Artifacts",
                [CardType::Creature] => "Creatures",
                _ => "Permanents",
            },
            _ => "Permanents",
        };
        let group_tail = format!("{group_noun} destroyed this way can't be regenerated");
        let tail = if destroy.creature_destroyed_this_way_surface
            && choose_spec_allows_multiple(&destroy.spec)
            && matches!(destroy.spec.base(), ChooseSpec::All(_))
        {
            // "Artifacts destroyed this way can't be regenerated" (Corrosion).
            group_tail.as_str()
        } else if destroy.creature_destroyed_this_way_surface {
            "A creature destroyed this way can't be regenerated"
        } else if choose_spec_allows_multiple(&destroy.spec)
            || coordinated_plural_action_subject()
        {
            "They can't be regenerated"
        } else if destroy.definite_noun_rider_surface {
            "The creature can't be regenerated"
        } else {
            "It can't be regenerated"
        };
        if destroy.coordinated_rider_surface && tail == "It can't be regenerated" {
            // "destroy target Knight and it can't be regenerated".
            return format!("{base} and it can't be regenerated");
        }
        return format!("{base}. {tail}");
    }
    if let Some(destroy) = effect.downcast_ref::<crate::effects::DestroyEffect>() {
        // "Counter target activated ability from an artifact source and
        // destroy that artifact if it's on the battlefield" (Ouphe Vandals):
        // the countered ability's source may already have left.
        if let ChooseSpec::Tagged(tag) = destroy.spec.unhinted()
            && tag.as_str().starts_with("countered_")
        {
            return format!(
                "Destroy {} if it's on the battlefield",
                describe_choose_spec(&destroy.spec)
            );
        }
        let destroy_count = destroy.spec.count();
        if let ChooseSpec::All(filter) = destroy.spec.unhinted()
            && (filter.card_types.is_empty()
                || card_types_are_permanent_card_types(&filter.card_types))
            && filter.excluded_card_types.as_slice() == [CardType::Land]
            && filter.other
            && filter.nontoken
        {
            let mut remainder = filter.clone();
            remainder.card_types.clear();
            remainder.excluded_card_types.clear();
            remainder.other = false;
            remainder.nontoken = false;
            if remainder.zone == Some(Zone::Battlefield) {
                remainder.zone = None;
            }
            remainder.set_explicit_card_noun(false);
            if remainder == ObjectFilter::default() {
                return "Destroy all other permanents except for lands and tokens".to_string();
            }
        }
        // "Destroy all [other] permanents except for artifacts, lands, and
        // Phyrexians." (The Argent Etchings): a permanent sweep whose only
        // qualification is an excluded subtype or three or more excluded
        // types reads as an exception list rather than a chain of "non-"
        // prefixes. Two excluded card types keep "noncreature, nonland".
        if let ChooseSpec::All(filter) = destroy.spec.unhinted()
            && (filter.card_types.is_empty()
                || card_types_are_permanent_card_types(&filter.card_types))
            && filter.excluded_card_types.len() + filter.excluded_subtypes.len() >= 2
            && (!filter.excluded_subtypes.is_empty()
                || filter.excluded_card_types.len() >= 3
                || filter.has_except_for_exclusions_surface())
        {
            let mut remainder = filter.clone();
            remainder.card_types.clear();
            remainder.excluded_card_types.clear();
            remainder.excluded_subtypes.clear();
            remainder.other = false;
            if remainder.zone == Some(Zone::Battlefield) {
                remainder.zone = None;
            }
            remainder.set_explicit_card_noun(false);
            if remainder == ObjectFilter::default() {
                let mut exceptions = filter
                    .excluded_card_types
                    .iter()
                    .map(|card_type| {
                        crate::compiled_text::pluralize_noun_phrase(
                            &card_type.to_string().to_ascii_lowercase(),
                        )
                    })
                    .collect::<Vec<_>>();
                exceptions.extend(filter.excluded_subtypes.iter().map(|subtype| {
                    crate::compiled_text::pluralize_noun_phrase(&subtype.to_string())
                }));
                let list = match exceptions.as_slice() {
                    [first, second] => format!("{first} and {second}"),
                    [init @ .., last] => format!("{}, and {last}", init.join(", ")),
                    [] => String::new(),
                };
                let other = if filter.other { "other " } else { "" };
                return format!("Destroy all {other}permanents except for {list}");
            }
        }
        if let ChooseSpec::All(filter) = destroy.spec.unhinted()
            && card_types_are_permanent_card_types(&filter.card_types)
        {
            let mut remainder = filter.clone();
            remainder.card_types.clear();
            if remainder.zone == Some(Zone::Battlefield) {
                remainder.zone = None;
            }
            remainder.set_explicit_card_noun(false);
            if remainder == ObjectFilter::default() {
                return "Destroy all permanents".to_string();
            }
        }
        if let ChooseSpec::All(filter) = &destroy.spec
            && has_vote_winners_tag(filter)
        {
            return "Destroy each creature with the most votes or tied for most votes".to_string();
        }
        if destroy_count.is_single()
            && destroy_count.is_random()
            && let Some(filter) = match destroy.spec.base() {
                ChooseSpec::All(filter) | ChooseSpec::Object(filter) => Some(filter),
                _ => None,
            }
            && filter.with_counter.is_some()
            && filter.controller == Some(PlayerFilter::NotYou)
            && (filter.card_types.is_empty()
                || filter.card_types.iter().any(|card_type| {
                    matches!(
                        card_type,
                        CardType::Artifact
                            | CardType::Creature
                            | CardType::Enchantment
                            | CardType::Land
                            | CardType::Planeswalker
                            | CardType::Battle
                    )
                }))
        {
            return "Destroy one of those permanents at random".to_string();
        }
        if let ChooseSpec::All(filter) = &destroy.spec
            && filter.card_types.as_slice() == [crate::types::CardType::Creature]
            && filter.all_colors == Some(false)
        {
            return "Destroy each creature that isn't all colors".to_string();
        }
        if let ChooseSpec::All(filter) = &destroy.spec
            && filter.card_types.as_slice() == [crate::types::CardType::Creature]
            && let Some(crate::filter::Comparison::GreaterThanOrEqualExpr(value)) = &filter.power
            && matches!(value.unhinted(), Value::EffectValue(_))
        {
            return "Destroy each creature with power greater than or equal to that result"
                .to_string();
        }
        if let ChooseSpec::All(filter) = &destroy.spec
            && filter.card_types.as_slice() == [crate::types::CardType::Creature]
            && filter.with_counter.is_none()
            && matches!(
                filter.without_counter,
                Some(crate::filter::CounterConstraint::Any)
            )
        {
            return "Destroy all creatures with no counters on them".to_string();
        }
        // "Destroy each permanent with a doom counter on it": only the
        // whole permanent domain reads as "permanent"; a narrower filter
        // ("each creature your opponents control with a prey counter on it",
        // Tetzimoc) keeps its own type and controller below.
        if let ChooseSpec::All(filter) = &destroy.spec
            && let Some(counter) = filter.with_counter
            && filter.controller.is_none()
            && filter.card_types.len() >= 5
            && filter.card_types.iter().any(|card_type| {
                matches!(
                    card_type,
                    CardType::Artifact
                        | CardType::Creature
                        | CardType::Enchantment
                        | CardType::Land
                        | CardType::Planeswalker
                        | CardType::Battle
                )
            })
        {
            return format!(
                "Destroy each permanent with {} on it",
                describe_counter_constraint(counter)
            );
        }
        if let ChooseSpec::All(filter) = &destroy.spec
            && filter.card_types.len() == 3
            && filter.card_types.contains(&CardType::Artifact)
            && filter.card_types.contains(&CardType::Creature)
            && filter.card_types.contains(&CardType::Enchantment)
            && matches!(
                filter.mana_value,
                Some(crate::filter::Comparison::LessThanOrEqualExpr(ref value))
                    if is_effect_count_reference(value, None)
            )
        {
            return "Destroy each artifact, creature, and enchantment with mana value less than or equal to the amount of {E} paid this way".to_string();
        }
        if let ChooseSpec::All(filter) = destroy.spec.unhinted()
            && filter.card_types.len() > 1
        {
            let mut remainder = filter.clone();
            let card_types = std::mem::take(&mut remainder.card_types);
            if remainder.zone == Some(Zone::Battlefield) {
                remainder.zone = None;
            }
            remainder.set_explicit_card_noun(false);
            if remainder == ObjectFilter::default() {
                let plurals = card_types
                    .iter()
                    .map(|card_type| pluralize_noun_phrase(card_type.name()))
                    .collect::<Vec<_>>();
                return format!("Destroy all {}", join_with_and(&plurals));
            }
            if remainder.noncommander {
                remainder.noncommander = false;
                if remainder == ObjectFilter::default() {
                    let plurals = card_types
                        .iter()
                        .map(|card_type| pluralize_noun_phrase(card_type.name()))
                        .collect::<Vec<_>>();
                    return format!(
                        "Destroy all {} except for commanders",
                        join_with_and(&plurals)
                    );
                }
            }
        }
        if let ChooseSpec::All(filter) = destroy.spec.unhinted()
            && filter.any_of.len() > 1
        {
            let mut outer_remainder = filter.clone();
            let branches = std::mem::take(&mut outer_remainder.any_of);
            if outer_remainder.zone == Some(Zone::Battlefield) {
                outer_remainder.zone = None;
            }
            outer_remainder.set_explicit_card_noun(false);

            if outer_remainder == ObjectFilter::default() {
                let card_types = branches
                    .into_iter()
                    .map(|mut branch| {
                        if branch.zone == Some(Zone::Battlefield) {
                            branch.zone = None;
                        }
                        branch.set_explicit_card_noun(false);
                        let [card_type] = branch.card_types.as_slice() else {
                            return None;
                        };
                        let card_type = *card_type;
                        branch.card_types.clear();
                        (branch == ObjectFilter::default()).then_some(card_type)
                    })
                    .collect::<Option<Vec<_>>>();
                if let Some(card_types) = card_types {
                    let plurals = card_types
                        .iter()
                        .map(|card_type| pluralize_noun_phrase(card_type.name()))
                        .collect::<Vec<_>>();
                    return format!("Destroy all {}", join_with_and(&plurals));
                }
            }
        }
        let where_clause = choose_spec_dynamic_count_value_where_clause(&destroy.spec)
            .or_else(|| choose_spec_filter_where_x_clause(&destroy.spec))
            .unwrap_or_default();
        let target = if matches!(destroy.spec.base(), ChooseSpec::Iterated) {
            if iterand_reads_as_pronoun() { "it" } else { "that object" }.to_string()
        } else {
            describe_choose_spec(&destroy.spec)
        };
        return format!("Destroy {target}{where_clause}");
    }
    if let Some(with_source) = effect.downcast_ref::<crate::effects::ExecuteWithSourceEffect>() {
        if let Some(deal_damage) = unwrap_basic_tag_wrappers(&with_source.effect)
            .downcast_ref::<crate::effects::DealDamageEffect>()
            && let Some(redirect) = &deal_damage.excess_to_controller
        {
            let mut plain_damage = deal_damage.clone();
            plain_damage.excess_to_controller = None;
            let mut plain = with_source.clone();
            plain.effect = Box::new(Effect::new(plain_damage));
            let base = describe_effect_impl(&Effect::new(plain));
            let rider = "excess damage is dealt to that creature's controller instead";
            return match &redirect.condition {
                Some(condition) => format!(
                    "{}. If {}, {rider}",
                    base.trim_end_matches('.'),
                    describe_excess_redirect_condition(condition)
                ),
                None => format!("{}. {}", base.trim_end_matches('.'), capitalize_first(rider)),
            };
        }
        if let Some(for_each) = unwrap_basic_tag_wrappers(&with_source.effect)
            .downcast_ref::<crate::effects::ForEachObject>()
            && let Some(compact) =
                describe_for_each_iterated_damage(for_each, Some(&with_source.source))
        {
            return compact;
        }
        if with_source
            .effect
            .downcast_ref::<crate::effects::BecomeSaddledUntilEotEffect>()
            .is_some()
        {
            let mut subject = describe_choose_spec(&with_source.source);
            if subject == "it" {
                subject = "that permanent".to_string();
            } else if subject == "this source" {
                subject = "this permanent".to_string();
            }
            return format!("{subject} becomes saddled until end of turn");
        }
        if let Some(deal_damage) = unwrap_basic_tag_wrappers(&with_source.effect)
            .downcast_ref::<crate::effects::DealDamageEffect>()
        {
            // The spell can deal damage measured by another object's power
            // to that object's controller. Dropping the explicit source is
            // safe only for Source; calling the measured creature "it"
            // here would change the damage source when the text is reparsed.
            if matches!(with_source.source.base(), ChooseSpec::Source)
                && let Value::PowerOf(measured) | Value::ToughnessOf(measured) =
                    deal_damage.amount.unhinted()
                && let ChooseSpec::Tagged(measured_tag) = measured.base()
                && matches!(deal_damage.target.base(), ChooseSpec::Player(
                    PlayerFilter::ControllerOf(crate::target::ObjectRef::Tagged(target_tag))
                    | PlayerFilter::OwnerOf(crate::target::ObjectRef::Tagged(target_tag))
                ) if target_tag == measured_tag)
            {
                return describe_effect(&with_source.effect);
            }
            let has_explicit_source_surface =
                with_source.source.source_reference_surface().is_some();
            let mut subject = {
                // The damage-source subject keeps its generic self-reference.
                let _generic = ironsmith_core::filter_model::SourceSelfReferenceScope::suspend_card_name();
                describe_choose_spec(&with_source.source)
            };
            // The resolving spell's own damage names the spell.
            if matches!(with_source.source.base(), ChooseSpec::Source)
                && matches!(
            with_source.source.source_reference_surface(),
            Some(ironsmith_core::SourceReferenceSurface::ThisPermanentType(noun)) if noun != "it"
        )
                && let Some(name) = ironsmith_core::filter_model::spell_self_name()
            {
                subject = name.to_string();
            } else if subject == "this source"
                && let Some(name) = ironsmith_core::filter_model::spell_self_name()
            {
                // A resolving spell's unsurfaced self-source: a sentence of
                // its own names the spell ("Sacrifice a creature. Grab the
                // Reins deals ..."); a continuing clause uses the pronoun
                // ("If this spell was kicked, it deals 2 damage ...").
                subject = if crate::compiled_text::render_effects::opens_sentence(effect) {
                    name.to_string()
                } else {
                    "it".to_string()
                };
            } else if subject == "this source" {
                subject = "this creature".to_string();
            } else if subject == "it" && !has_explicit_source_surface {
                // The demonstrative names what the source's declaration
                // announced ("Choose target artifact. That artifact deals
                // ..."), defaulting to a creature.
                let noun = match with_source.source.base() {
                    ChooseSpec::Tagged(tag) => declared_target_noun(tag.as_str()),
                    _ => None,
                };
                subject = format!("that {}", noun.as_deref().unwrap_or("creature"));
            } else if (subject.starts_with("target ") && subject.split_whitespace().any(|word| word == "creature"))
                || (with_source.source.is_target() && matches!(with_source.source.base(), ChooseSpec::Object(filter) if filter.card_types == [CardType::Creature]))
            {
                // The targeting happened in an earlier clause; this is a
                // back-reference ("That creature deals ...").
                subject = "that creature".to_string();
            }
            // "If that creature has three or more +1/+0 counters on it, it
            // deals damage equal to its power to its controller" (Consuming
            // Ferocity): the attached host was just named, so its own power
            // damage to its controller reads with the pronoun.
            if let ChooseSpec::Tagged(source_tag) = with_source.source.unhinted()
                && source_tag.as_str() == "enchanted"
                && let Value::PowerOf(measured) = deal_damage.amount.unhinted()
                && matches!(measured.base(), ChooseSpec::Tagged(tag) if tag == source_tag)
                && measured.source_reference_surface().is_some()
                && matches!(deal_damage.target.unhinted(), ChooseSpec::Player(
                    PlayerFilter::ControllerOf(crate::target::ObjectRef::Tagged(tag))
                ) if tag == source_tag)
            {
                subject = "it".to_string();
            }
            let normalized_target = match (
                with_source.source.base(),
                deal_damage.target.unhinted(),
                deal_damage.amount.unhinted(),
            ) {
                (
                    ChooseSpec::Tagged(source_tag),
                    ChooseSpec::Object(filter),
                    Value::PowerOf(power_source) | Value::ToughnessOf(power_source),
                ) if filter.other
                    && filter.set_quantifier_surface()
                        == Some(ironsmith_core::SetQuantifierSurface::Each)
                    && matches!(power_source.base(), ChooseSpec::Tagged(power_tag) if power_tag == source_tag)
                    && matches!(filter.tagged_constraints.as_slice(), [constraint]
                        if constraint.tag == *source_tag
                            && constraint.relation
                                == crate::filter::TaggedOpbjectRelation::IsNotTaggedObject) =>
                {
                    let mut normalized = filter.clone();
                    // `other` preserves the authored determiner while the
                    // tagged exclusion carries executable identity. Rendering
                    // both independently produces "each other other".
                    normalized.other = false;
                    Some(ChooseSpec::Object(normalized))
                }
                _ => None,
            };
            let mut target = describe_damage_target(
                normalized_target
                    .as_ref()
                    .unwrap_or(&deal_damage.target),
            );
            if target == "this source" {
                target = "this creature".to_string();
            } else if target == "it" {
                target = "that creature".to_string();
            }
            // "it deals damage equal to its power to its controller"
            // (Consuming Ferocity): the damaged player controls the source.
            if let ChooseSpec::Tagged(source_tag) = with_source.source.base()
                && let ChooseSpec::Player(PlayerFilter::ControllerOf(
                    crate::filter::ObjectRef::Tagged(controller_tag),
                )) = deal_damage.target.unhinted()
                && controller_tag == source_tag
            {
                target = "its controller".to_string();
            }
            if subject.eq_ignore_ascii_case(&target) {
                target = if subject.eq_ignore_ascii_case("you") {
                    "yourself"
                } else if choose_spec_is_plural(&with_source.source) {
                    "themselves"
                } else {
                    "itself"
                }
                .to_string();
            }
            // Multi-target full damage reads "each of two other target
            // creatures" in oracle.
            if let Some((count_word, rest)) = target.clone().split_once(" target other ") {
                target = format!("each of {count_word} other target {rest}");
            }

            if matches!(
                with_source.source.base(),
                ChooseSpec::Tagged(tag) if tag.as_str() == crate::tag::SOURCE_EXILED_TAG
            ) && matches!(
                deal_damage.amount.unhinted(),
                Value::SourcePower | Value::SourceToughness
            ) {
                let stat = if matches!(deal_damage.amount.unhinted(), Value::SourceToughness) {
                    "toughness"
                } else {
                    "power"
                };
                return format!(
                    "{} deals damage equal to the exiled card's {stat} to {target}",
                    crate::compiled_text::render_effects::self_deals_subject("This spell")
                );
            }

            if let Value::PowerOf(spec) | Value::ToughnessOf(spec) = deal_damage.amount.unhinted()
                && matches!(
                    spec.base(),
                    ChooseSpec::Tagged(tag) if tag.as_str() == crate::tag::SOURCE_EXILED_TAG
                )
            {
                let stat = if matches!(deal_damage.amount.unhinted(), Value::ToughnessOf(_)) {
                    "toughness"
                } else {
                    "power"
                };
                return format!(
                    "{} deals damage equal to the exiled card's {stat} to {target}",
                    crate::compiled_text::render_effects::self_deals_subject("This spell")
                );
            }

            // "it deals damage equal to its mana value to each creature"
            // (Terminal Velocity): the amount measures the damage source
            // itself, so it reads with the source's possessive pronoun.
            if let ChooseSpec::Tagged(source_tag) = with_source.source.base()
                && let Value::ManaValueOf(measured) = deal_damage.amount.unhinted()
                && matches!(measured.base(), ChooseSpec::Tagged(tag) if tag == source_tag)
            {
                let verb = if choose_spec_is_plural(&with_source.source) {
                    "deal"
                } else {
                    "deals"
                };
                return format!("{subject} {verb} damage equal to its mana value to {target}");
            }
            // The amount names some other object's power (an additional
            // cost's revealed or chosen card), not the damage source's.
            if let Value::PowerOf(spec) | Value::ToughnessOf(spec) = &deal_damage.amount
                && matches!(spec.base(), ChooseSpec::Tagged(tag)
                    if tag.as_str().starts_with("__sentence_helper_revealed")
                        || tag.as_str() == "additional_cost_chosen_object")
                && !matches!(with_source.source.base(), ChooseSpec::Tagged(source_tag)
                    if matches!(spec.base(), ChooseSpec::Tagged(tag) if tag == source_tag))
            {
                let verb = if choose_spec_is_plural(&with_source.source) {
                    "deal"
                } else {
                    "deals"
                };
                return format!(
                    "{subject} {verb} damage equal to {} to {target}",
                    describe_value(&deal_damage.amount)
                );
            }
            // "This artifact deals damage equal to the tapped creature's
            // power" (Unerring Sling): the measured object is not the damage
            // source, so "its power" would name the wrong object.
            if let Value::PowerOf(measured) | Value::ToughnessOf(measured) =
                deal_damage.amount.unhinted()
                && matches!(with_source.source.base(), ChooseSpec::Source)
                && matches!(measured.base(), ChooseSpec::Tagged(_))
                && measured.source_reference_surface().is_some()
            {
                // An activation cost's tapped creature measures the damage of
                // the ability's own source; the imperative form lets the
                // ability renderer supply the source's typed subject ("This
                // artifact deals ...").
                if with_source.source.source_reference_surface().is_none()
                    && matches!(measured.base(), ChooseSpec::Tagged(tag)
                        if tag.as_str().starts_with("tap_cost_"))
                {
                    return format!(
                        "{} damage equal to {} to {target}", crate::compiled_text::render_effects::deal_lead(),
                        describe_value(&deal_damage.amount)
                    );
                }
                let verb = if choose_spec_is_plural(&with_source.source) {
                    "deal"
                } else {
                    "deals"
                };
                return format!(
                    "{subject} {verb} damage equal to {} to {target}",
                    describe_value(&deal_damage.amount)
                );
            }
            if let Value::PowerOf(_) | Value::ToughnessOf(_) = &deal_damage.amount {
                let stat = if matches!(&deal_damage.amount, Value::ToughnessOf(_)) {
                    "toughness"
                } else {
                    "power"
                };
                if subject.eq_ignore_ascii_case(&target) {
                    return format!("{subject} deals damage to itself equal to its {stat}");
                }
                let verb = if choose_spec_is_plural(&with_source.source) {
                    "deal"
                } else {
                    "deals"
                };
                // "equal to the power of the chosen creature or card" (Close
                // Encounter): a named reference keeps its noun phrase.
                if let Value::PowerOf(measured) | Value::ToughnessOf(measured) = &deal_damage.amount
                    && let Some(phrase) = crate::compiled_text::named_reference_phrase(measured)
                {
                    return format!(
                        "{subject} {verb} damage equal to the {stat} of {phrase} to {target}"
                    );
                }
                return format!("{subject} {verb} damage equal to its {stat} to {target}");
            }

            if let Some((per_object, basis)) =
                describe_damage_for_each_amount(&deal_damage.amount)
            {
                let verb = if choose_spec_is_plural(&with_source.source) {
                    "deal"
                } else {
                    "deals"
                };
                return format!(
                    "{subject} {verb} {per_object} damage to {target} for each {basis}"
                );
            }

            if matches!(
                deal_damage.amount.unhinted(),
                Value::TurnHistoryCount(_)
            ) && !value_prefers_where_x(&deal_damage.amount)
            {
                let verb = if choose_spec_is_plural(&with_source.source) {
                    "deal"
                } else {
                    "deals"
                };
                return format!(
                    "{subject} {verb} damage to {target} equal to {}",
                    describe_value(&deal_damage.amount)
                );
            }

            if let Some(compact) =
                describe_same_player_attachment_count_damage(deal_damage, Some(&subject))
            {
                return compact;
            }
            if let Some(compact) =
                describe_target_controller_relative_count_damage(deal_damage, Some(&subject))
            {
                return compact;
            }

            // "then ~ deals damage to the player equal to the number of
            // cards they drew this way" (Malignant Growth).
            if deal_damage
                .amount
                .has_surface_hint(ValueSurfaceHint::EqualTo)
                && deal_damage
                    .amount
                    .has_surface_hint(ValueSurfaceHint::CardsDrawnThisWay)
            {
                let verb = if choose_spec_is_plural(&with_source.source) {
                    "deal"
                } else {
                    "deals"
                };
                let drawer = match deal_damage.target.base() {
                    ChooseSpec::Player(PlayerFilter::You) | ChooseSpec::SourceController => "you",
                    ChooseSpec::Player(_) => "they",
                    _ => "",
                };
                let counted = if drawer.is_empty() {
                    "cards drawn this way".to_string()
                } else {
                    format!("cards {drawer} drew this way")
                };
                return format!(
                    "{subject} {verb} damage to {target} equal to the number of {counted}"
                );
            }
            if deal_damage
                .amount
                .has_surface_hint(ValueSurfaceHint::EqualTo)
                && let Some(basis) = describe_prior_effect_count_basis_for_action(
                    &deal_damage.amount,
                    crate::effect::PriorEffectAction::Tapped,
                    true,
                )
            {
                let verb = if choose_spec_is_plural(&with_source.source) {
                    "deal"
                } else {
                    "deals"
                };
                return format!(
                    "{subject} {verb} damage to {target} equal to the number of {basis}"
                );
            }
            if deal_damage
                .amount
                .has_surface_hint(ValueSurfaceHint::ForEach)
                && let Some(basis) = describe_prior_effect_count_basis_for_action(
                    &deal_damage.amount,
                    crate::effect::PriorEffectAction::Tapped,
                    false,
                )
            {
                let verb = if choose_spec_is_plural(&with_source.source) {
                    "deal"
                } else {
                    "deals"
                };
                return format!("{subject} {verb} 1 damage to {target} for each {basis}");
            }

            let (amount, where_x) = describe_damage_amount_clause(&deal_damage.amount);
            let mut text = format!("{subject} deals {amount} to {target}");
            if let Some(where_x) = where_x {
                text.push_str(&format!(", where X is {where_x}"));
            }
            return text;
        }
        return describe_effect(&with_source.effect);
    }
    if let Some(damage) = effect.downcast_ref::<crate::effects::DealDamageEachEffect>() {
        if let Some(compact) = describe_attached_count_damage_each(damage) {
            return compact;
        }
        // An exception-shaped union ("each creature except for creatures you
        // control with flying") keeps its authored distributive subject;
        // otherwise Oracle quantifies simultaneous damage fanouts with "each".
        let filter_text = damage.filter.description();
        // "For each opponent, choose up to one target creature that player
        // controls. ... deals damage ... to each of the chosen creatures"
        // (Mega Flare): the recipients are exactly the per-player choices.
        let chosen_set = match damage.filter.tagged_constraints.as_slice() {
            [constraint] => {
                constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                    && constraint.tag.as_str()
                        == crate::effect_text_shared::ABILITY_CONTROLLER_TARGET_CHOICE_TAG
            }
            _ => false,
        };
        let target = if chosen_set {
            let noun = match damage.filter.card_types.as_slice() {
                [CardType::Creature] => "creatures",
                [CardType::Planeswalker] => "planeswalkers",
                _ => "permanents",
            };
            format!("each of the chosen {noun}")
        } else if filter_text.contains(" except for ") {
            format!("each {filter_text}")
        } else {
            describe_each_damage_recipient(&damage.filter)
                .unwrap_or_else(|| describe_damage_target(&ChooseSpec::All(damage.filter.clone())))
        };
        // "deals 2 damage to each of those creatures with flying" (Winter
        // Blast): a subset of the objects an earlier instruction tapped.
        let target = match target
            .strip_prefix("all ")
            .and_then(|rest| rest.strip_suffix(" tapped this way"))
        {
            Some(those) => format!("each of those {those}"),
            None => target,
        };
        let (amount, where_x) = describe_damage_amount_clause(&damage.amount);
        let mut text = format!(
            "{} {amount} to {target}",
            crate::compiled_text::render_effects::deal_lead_or("This deals")
        );
        if let Some(where_x) = where_x {
            text.push_str(&format!(", where X is {where_x}"));
        }
        return text;
    }
    if let Some(damage) = effect.downcast_ref::<crate::effects::DealDamageBySourcesEffect>() {
        let declarations=if damage.source_declarations.is_empty(){&damage.sources}else{&damage.source_declarations};
        let subjects = declarations
            .iter()
            .map(describe_choose_spec)
            .collect::<Vec<_>>()
            .join(" and ");
        let source_power = matches!(damage.amount.unhinted(), Value::SourcePower)
            || matches!(damage.amount.unhinted(), Value::PowerOf(spec) if matches!(spec.base(), ChooseSpec::Source));
        let text = if damage.recipient_binding
            == ironsmith_core::DamageRecipientSetBinding::EachSource
        {
            let amount = if source_power {
                "its power".to_string()
            } else {
                describe_value(&damage.amount)
            };
            if let [source] = declarations.as_slice()
                && let ChooseSpec::All(filter) = source.base()
            {
                format!(
                    "Each {} deals damage to itself equal to {amount}",
                    strip_leading_article(&describe_object_filter_with_fixed_pt_shorthand(filter))
                )
            } else {
                format!(
                    "{} each deal damage to themselves equal to {}",
                    capitalize_first(&subjects),
                    if source_power {
                        "their power".to_string()
                    } else {
                        amount
                    }
                )
            }
        } else {
            let amount = if source_power {
                "their power".to_string()
            } else {
                describe_value(&damage.amount)
            };
            format!(
                "{} each deal damage equal to {amount} to {}",
                capitalize_first(&subjects),
                describe_choose_spec(&damage.target)
            )
        };
        return if damage.unpreventable {
            format!("{text}. The damage can't be prevented")
        } else {
            text
        };
    }
    if let Some(damage) = effect.downcast_ref::<crate::effects::DealDamageToRecipientsEffect>() {
        // One damage event to each recipient set (CR 120.2): "deals 1 damage
        // to each creature and each player".
        let recipients = damage
            .recipients
            .iter()
            .map(|recipient| match recipient {
                ChooseSpec::EachPlayer(player) => {
                    let player = describe_player_filter(player);
                    match player.as_str() {
                        "a player" | "any player" => "each player".to_string(),
                        "an opponent" => "each opponent".to_string(),
                        _ => format!("each {}", player.trim_start_matches("a ").trim_start_matches("an ")),
                    }
                }
                other => describe_damage_target(other),
            })
            .collect::<Vec<_>>();
        let recipients = match recipients.as_slice() {
            [] => String::new(),
            [only] => only.clone(),
            [first, second] => format!("{first} and {second}"),
            [init @ .., last] => format!("{}, and {last}", init.join(", ")),
        };
        if !matches!(damage.amount.unhinted(), Value::Fixed(_) | Value::X) {
            // "deals X damage to each creature and planeswalker you don't
            // control, where X is ..." (Immolating Gyre, Volcanic Torrent):
            // the authored where-X clause names the dynamic amount.
            if damage
                .amount
                .has_surface_hint(ironsmith_core::ValueSurfaceHint::WhereXIs)
            {
                return format!(
                    "{} deals X damage to {recipients}, where X is {}",
                    crate::compiled_text::render_effects::self_deals_subject("This"),
                    describe_value(&damage.amount)
                );
            }
            return format!("{} deals damage to {recipients} equal to {}", crate::compiled_text::render_effects::self_deals_subject("This"), describe_value(&damage.amount));
        }
        let (amount, where_x) = describe_damage_amount_clause(&damage.amount);
        let mut text = format!("{} deals {amount} to {recipients}", crate::compiled_text::render_effects::self_deals_subject("This"));
        if let Some(where_x) = where_x {
            text.push_str(&format!(", where X is {where_x}"));
        }
        return text;
    }
    if let Some(deal_damage) = effect.downcast_ref::<crate::effects::DealDamageEffect>() {
        let deal = crate::compiled_text::render_effects::deal_lead();
        if let Some(redirect) = &deal_damage.excess_to_controller {
            let mut plain = deal_damage.clone();
            plain.excess_to_controller = None;
            let base = describe_effect_impl(&Effect::new(plain));
            let rider = "excess damage is dealt to that creature's controller instead";
            return match &redirect.condition {
                Some(condition) => format!(
                    "{}. If {}, {rider}",
                    base.trim_end_matches('.'),
                    describe_excess_redirect_condition(condition)
                ),
                None => format!("{}. {}", base.trim_end_matches('.'), capitalize_first(rider)),
            };
        }
        if deal_damage.unpreventable {
            let mut preventable = deal_damage.clone();
            preventable.unpreventable = false;
            let base = describe_effect_impl(&Effect::new(preventable));
            return format!(
                "{}. The damage can't be prevented",
                base.trim_end_matches('.')
            );
        }
        if matches!(deal_damage.target.base(), ChooseSpec::Source) {
            let (amount, where_x) = describe_damage_amount_clause(&deal_damage.amount);
            let mut text = format!(
                "{} {amount} to itself",
                crate::compiled_text::render_effects::deal_lead_or("This creature deals")
            );
            if let Some(where_x) = where_x {
                text.push_str(&format!(", where X is {where_x}"));
            }
            return text;
        }
        if let Some(compact) = describe_same_player_attachment_count_damage(deal_damage, None) {
            return compact;
        }
        if let Some(compact) = describe_target_controller_relative_count_damage(deal_damage, None) {
            return compact;
        }
        if let Value::PowerOf(source) | Value::ToughnessOf(source) = &deal_damage.amount {
            if matches!(
                source.base(),
                ChooseSpec::Tagged(tag) if tag.as_str() == crate::tag::SOURCE_EXILED_TAG
            ) {
                let stat = if matches!(&deal_damage.amount, Value::ToughnessOf(_)) {
                    "toughness"
                } else {
                    "power"
                };
                return format!(
                    "{deal} damage equal to the exiled card's {stat} to {}",
                    describe_damage_target(&deal_damage.target)
                );
            }
            let target_matches_power_source = matches!(
                (source.base(), deal_damage.target.base()),
                (
                    ChooseSpec::Tagged(source_tag),
                    ChooseSpec::Player(
                        PlayerFilter::ControllerOf(crate::target::ObjectRef::Tagged(target_tag))
                            | PlayerFilter::OwnerOf(crate::target::ObjectRef::Tagged(target_tag))
                    )
                ) if source_tag.as_str() == target_tag.as_str()
            );
            if target_matches_power_source {
                let stat = if matches!(&deal_damage.amount, Value::ToughnessOf(_)) {
                    "toughness"
                } else {
                    "power"
                };
                let amount_text = describe_dynamic_counter_basis(source, stat);
                return format!(
                    "{deal} damage equal to {amount_text} to {}",
                    describe_damage_target(&deal_damage.target)
                );
            }
            let mut subject = {
                // The damage-source subject keeps its generic self-reference.
                let _generic = ironsmith_core::filter_model::SourceSelfReferenceScope::suspend_card_name();
                describe_choose_spec(source)
            };
            // The resolving spell's own damage names the spell.
            if matches!(source.base(), ChooseSpec::Source)
                && matches!(
            source.source_reference_surface(),
            Some(ironsmith_core::SourceReferenceSurface::ThisPermanentType(noun)) if noun != "it"
        )
                && let Some(name) = ironsmith_core::filter_model::spell_self_name()
            {
                subject = name.to_string();
            } else if subject == "this source" {
                subject = "this creature".to_string();
            } else if subject == "it" {
                subject = "that creature".to_string();
            } else if (subject.starts_with("target ") && subject.split_whitespace().any(|word| word == "creature"))
                || (source.is_target() && matches!(source.base(), ChooseSpec::Object(filter) if filter.card_types == [CardType::Creature]))
            {
                // Back-reference to an already-targeted creature.
                subject = "that creature".to_string();
            }
            let mut target = describe_damage_target(&deal_damage.target);
            if target == "this source" {
                target = "this creature".to_string();
            } else if target == "it" {
                target = "that creature".to_string();
            }
            // Multi-target full damage reads "each of two other target
            // creatures" in oracle.
            if let Some((count_word, rest)) = target.clone().split_once(" target other ") {
                target = format!("each of {count_word} other target {rest}");
            }
            let stat = if matches!(&deal_damage.amount, Value::ToughnessOf(_)) {
                "toughness"
            } else {
                "power"
            };
            if subject.eq_ignore_ascii_case(&target) {
                let lower_subject = subject.to_ascii_lowercase();
                let should_render_each = !lower_subject.starts_with("target ")
                    && !lower_subject.starts_with("this ")
                    && !lower_subject.starts_with("that ")
                    && !lower_subject.starts_with("another ");
                if should_render_each {
                    return format!("Each {subject} deals damage to itself equal to its {stat}");
                }
                if choose_spec_is_plural(source) {
                    let each_subject = if subject.to_ascii_lowercase().starts_with("each ") {
                        subject.clone()
                    } else {
                        format!("Each {subject}")
                    };
                    return format!("{each_subject} deals damage to itself equal to its {stat}");
                }
                return format!("{subject} deals damage to itself equal to its {stat}");
            }
            let verb = if choose_spec_is_plural(source) {
                "deal"
            } else {
                "deals"
            };
            return format!("{subject} {verb} damage equal to its {stat} to {target}");
        }
        if let Value::ManaValueOf(spec) = &deal_damage.amount {
            let amount_text = {
                let described = describe_choose_spec(spec);
                if described == "it" {
                    "its mana value".to_string()
                } else {
                    format!("the mana value of {described}")
                }
            };
            return format!(
                "{deal} damage equal to {} to {}",
                amount_text,
                describe_damage_target(&deal_damage.target)
            );
        }
        if let Value::Add(left, right) = &deal_damage.amount {
            let mana_value_spec = match (left.as_ref(), right.as_ref()) {
                (Value::Fixed(n), Value::ManaValueOf(spec))
                | (Value::ManaValueOf(spec), Value::Fixed(n)) => Some((*n, spec)),
                _ => None,
            };
            if let Some((offset, spec)) = mana_value_spec {
                let described = describe_choose_spec(spec);
                let amount_text = if described == "it" {
                    if offset == 0 {
                        "its mana value".to_string()
                    } else {
                        format!("{offset} plus its mana value")
                    }
                } else if offset == 0 {
                    format!("the mana value of {described}")
                } else {
                    format!("{offset} plus the mana value of {described}")
                };
                return format!(
                    "{deal} damage equal to {} to {}",
                    amount_text,
                    describe_damage_target(&deal_damage.target)
                );
            }
        }
        if matches!(
            &deal_damage.amount,
            Value::SpellsCastThisTurn(_)
                | Value::SpellsCastBeforeThisTurn(_)
                | Value::SpellsCastThisTurnMatching { .. }
                | Value::TotalManaValueOfSpellsCastThisTurnMatching { .. }
        ) {
            return describe_deal_damage_equal_to(
                &deal_damage.target,
                &describe_value(&deal_damage.amount),
            );
        }
        if deal_damage
            .amount
            .has_surface_hint(ValueSurfaceHint::EqualTo)
            && let Some(basis) = describe_prior_effect_count_basis_for_action(
                &deal_damage.amount,
                crate::effect::PriorEffectAction::Tapped,
                true,
            )
        {
            return format!(
                "{deal} damage to {} equal to the number of {basis}",
                describe_damage_target(&deal_damage.target)
            );
        }
        if deal_damage
            .amount
            .has_surface_hint(ValueSurfaceHint::ForEach)
            && let Some(basis) = describe_prior_effect_count_basis_for_action(
                &deal_damage.amount,
                crate::effect::PriorEffectAction::Tapped,
                false,
            )
        {
            return format!(
                "{deal} 1 damage to {} for each {basis}",
                describe_damage_target(&deal_damage.target)
            );
        }
        if let Some((per_object, basis)) = describe_damage_for_each_amount(&deal_damage.amount) {
            return format!(
                "{deal} {per_object} damage to {} for each {basis}",
                describe_damage_target(&deal_damage.target)
            );
        }
        if let Some((amount, where_x)) = describe_where_x_offset_value(&deal_damage.amount) {
            return format!(
                "{deal} {amount} damage to {}, where X is {where_x}",
                describe_damage_target(&deal_damage.target)
            );
        }
        if let Some((amount_text, where_x)) =
            describe_damage_amount_with_revealed_count_where_x(&deal_damage.amount)
        {
            return format!(
                "{deal} {amount_text} damage to {}, where X is {where_x}",
                describe_damage_target(&deal_damage.target)
            );
        }
        if !value_prefers_where_x(&deal_damage.amount)
            && count_damage_prefers_equal_to(&deal_damage.amount)
        {
            return describe_deal_damage_equal_to(
                &deal_damage.target,
                &describe_value(&deal_damage.amount),
            );
        }
        if let Some(where_x) = describe_where_x_basis(&deal_damage.amount) {
            return format!(
                "{deal} X damage to {}, where X is {where_x}",
                describe_damage_target(&deal_damage.target)
            );
        }
        if deal_damage
            .amount
            .has_surface_hint(ValueSurfaceHint::EqualTo)
            && deal_damage
                .amount
                .has_surface_hint(ValueSurfaceHint::CardsDrawnThisWay)
        {
            let (amount, _) = describe_damage_amount_clause(&deal_damage.amount);
            let tail = amount.strip_prefix("damage ").unwrap_or(&amount);
            return format!(
                "{deal} damage to {} {tail}",
                describe_damage_target(&deal_damage.target)
            );
        }
        if let Some(x) = paid_x_backref(&deal_damage.amount) {
            return format!(
                "{deal} {x} damage to {}",
                describe_damage_target(&deal_damage.target)
            );
        }
        if is_effect_count_reference(&deal_damage.amount, None) {
            return format!(
                "{deal} that much damage to {}",
                describe_damage_target(&deal_damage.target)
            );
        }
        if matches!(deal_damage.amount.unhinted(), Value::XTimes(2)) {
            return format!(
                "{deal} twice X damage to {}",
                describe_damage_target(&deal_damage.target)
            );
        }
        // "deals twice that much damage" (Borborygmos and Fblthp).
        if let Value::Scaled(inner, 2) = deal_damage.amount.unhinted()
            && !inner.has_surface_hint(ValueSurfaceHint::WhereXIs)
            && matches!(inner.unhinted(), Value::EffectValue(_))
            && is_effect_count_reference(inner, None)
        {
            return format!(
                "{deal} twice that much damage to {}",
                describe_damage_target(&deal_damage.target)
            );
        }
        if value_prefers_equal_to(&deal_damage.amount)
            || power_damage_prefers_equal_to(&deal_damage.amount)
        {
            return describe_deal_damage_equal_to(
                &deal_damage.target,
                &describe_value(&deal_damage.amount),
            );
        }
        // "If they do, Clash of Elements deals 2 damage to them": the
        // lowering preserved that the recipient was authored as the object
        // pronoun for the player just named.
        if deal_damage
            .amount
            .has_surface_hint(ValueSurfaceHint::DamageRecipientPronoun)
            && let ChooseSpec::Player(player) = deal_damage.target.base()
            && matches!(
                player,
                PlayerFilter::OwnerOf(_)
                    | PlayerFilter::AliasedOwnerOf(_)
                    | PlayerFilter::ControllerOf(_)
                    | PlayerFilter::AliasedControllerOf(_)
                    | PlayerFilter::IteratedPlayer
            )
        {
            return format!("{deal} {} damage to them", describe_value(&deal_damage.amount));
        }
        return format!(
            "{deal} {} damage to {}",
            describe_value(&deal_damage.amount),
            describe_damage_target(&deal_damage.target)
        );
    }
    if let Some(distributed) = effect.downcast_ref::<crate::effects::DealDistributedDamageEffect>()
    {
        let deal = crate::compiled_text::render_effects::deal_lead();
        if distributed.distribution
            == crate::effects::DamageDistributionMode::EvenRoundedDown
        {
            let amount = describe_distributed_damage_amount(&distributed.amount);
            let target = describe_distributed_damage_target(&distributed.target);
            if matches!(distributed.source.base(), ChooseSpec::Source) {
                return format!(
                    "{deal} {amount} damage divided evenly, rounded down, among {target}"
                );
            }
            return format!(
                "{} deals {amount} damage divided evenly, rounded down, among {target}",
                capitalize_first(&describe_choose_spec(&distributed.source))
            );
        }
        if !matches!(distributed.source.base(), ChooseSpec::Source) {
            // A dies trigger can retain its LKI object under a tag and use
            // that exact object as both the damage source and the power
            // basis. Prefer the authored reference surface on the PowerOf
            // operand (for example, `it`) only when those identities agree.
            let correlated_power_source = match distributed.amount.unhinted() {
                Value::PowerOf(spec)
                    if spec.unhinted() == distributed.source.unhinted() =>
                {
                    Some(spec.as_ref())
                }
                _ => None,
            };
            let referenced_power_noun = match (distributed.amount.unhinted(), distributed.source.base()) {
                (Value::PowerOf(spec), ChooseSpec::Object(filter)) => {
                    if let ChooseSpec::Tagged(tag) = spec.base()
                        && filter.card_types.len() == 1
                        && matches!(filter.zone, None | Some(Zone::Battlefield))
                    {
                        let mut identity = filter.clone();
                        identity.zone = None;
                        identity.card_types.clear();
                        (identity == ObjectFilter::tagged(tag.clone()))
                            .then(|| filter.card_types[0].name().to_ascii_lowercase())
                    } else { None }
                }
                _ => None,
            };
            let source = referenced_power_noun.as_ref().map(|noun| format!("That {noun}"))
                .unwrap_or_else(|| capitalize_first(&describe_choose_spec(&distributed.source)));
            let chooser = if matches!(
                &distributed.chooser,
                PlayerFilter::ControllerOf(crate::filter::ObjectRef::Target)
                    | PlayerFilter::AliasedControllerOf(crate::filter::ObjectRef::Target)
            ) {
                "its controller".to_string()
            } else {
                describe_player_filter(&distributed.chooser)
            };
            // "it deals X damage divided as you choose among up to X target
            // creatures, where X is its power" (Ravenous Gigantotherium): a
            // target count bound to the damage amount names it X.
            let target_count_is_amount = distributed.target.count().is_dynamic_x();
            let (amount, where_clause) = if (correlated_power_source.is_some()
                || referenced_power_noun.is_some())
                && target_count_is_amount
                && let Some(where_x) = describe_where_x_basis(&distributed.amount)
            {
                ("X damage".to_string(), format!(", where X is {where_x}"))
            } else if correlated_power_source.is_some() || referenced_power_noun.is_some() {
                ("damage equal to its power".to_string(), String::new())
            } else if let Some(where_x) = describe_where_x_basis(&distributed.amount)
            {
                let provenance = describe_distributed_damage_amount(&distributed.amount);
                if provenance == "that Equipment's mana value" {
                    // "He deals damage equal to that Equipment's mana value
                    // divided as you choose ..." (Captain America, First Avenger).
                    (format!("damage equal to {provenance}"), String::new())
                } else {
                    ("X damage".to_string(), format!(", where X is {where_x}"))
                }
            } else if matches!(
                distributed.amount.unhinted(),
                Value::PowerOf(spec) if matches!(spec.base(), ChooseSpec::Source)
            ) {
                ("damage equal to its power".to_string(), String::new())
            } else {
                (
                    format!(
                        "{} damage",
                        describe_distributed_damage_amount(&distributed.amount)
                    ),
                    String::new(),
                )
            };
            let choose_verb = player_verb(&chooser, "choose", "chooses");
            return format!(
                "{source} deals {amount} divided as {chooser} {choose_verb} among {}{where_clause}",
                describe_distributed_damage_target(&distributed.target),
            );
        }
        if let Some(where_x) = describe_where_x_basis(&distributed.amount) {
            if matches!(distributed.amount.unhinted(), Value::SourcePower)
                || matches!(
                    distributed.amount.unhinted(),
                    Value::PowerOf(spec) if matches!(spec.base(), ChooseSpec::Source)
                )
            {
                return format!(
                    "{deal} damage equal to its power divided as you choose among {}",
                    describe_distributed_damage_target(&distributed.target)
                );
            }
            let provenance = describe_distributed_damage_amount(&distributed.amount);
            if provenance == "that Equipment's mana value" {
                return format!(
                    "{deal} damage equal to {provenance} divided as you choose among {}",
                    describe_distributed_damage_target(&distributed.target)
                );
            }
            return format!(
                "{deal} X damage divided as you choose among {}, where X is {where_x}",
                describe_distributed_damage_target(&distributed.target)
            );
        }
        let amount = describe_distributed_damage_amount(&distributed.amount);
        if amount.contains("mana value") {
            return format!(
                "{deal} damage equal to {amount} divided as you choose among {}",
                describe_distributed_damage_target(&distributed.target)
            );
        }
        return format!(
            "{deal} {} damage divided as you choose among {}",
            amount,
            describe_distributed_damage_target(&distributed.target)
        );
    }
    if let Some(fight) = effect.downcast_ref::<crate::effects::FightEffect>() {
        if fight.mutual_surface {
            // "the chosen creatures fight each other": both fighters are the
            // members of the accumulated chosen set rather than an antecedent.
            if fight.creature1 == fight.creature2
                && matches!(
                    fight.creature1.base(),
                    ChooseSpec::Tagged(tag) if tag.as_str() == "__chosen_objects__"
                )
            {
                return "The chosen creatures fight each other".to_string();
            }
            return "Those creatures fight each other".to_string();
        }
        return format!(
            "{} fights {}",
            describe_choose_spec(&fight.creature1),
            describe_choose_spec(&fight.creature2)
        );
    }
    if let Some(counter_spell) = effect.downcast_ref::<crate::effects::CounterEffect>() {
        if let Some(permission) = &counter_spell.exile_permission {
            // Render the atomic rider from its typed contract. In particular,
            // a permanent-only replacement must not narrow the counter target.
            let mut plain_counter = counter_spell.clone();
            plain_counter.exile_permission = None;
            let counter_text = describe_effect(&Effect::new(plain_counter));
            let antecedent = match permission.gate {
                ironsmith_core::CounterExileGate::AnySpell => "that spell",
                ironsmith_core::CounterExileGate::PermanentSpell => "a permanent spell",
            };
            let permission_text = if permission.allow_land {
                "play it"
            } else {
                "cast that card"
            };
            return format!(
                "{}. If {antecedent} is countered this way, exile it instead of putting it into its owner's graveyard. You may {permission_text} without paying its mana cost for as long as it remains exiled",
                counter_text.trim_end_matches('.')
            );
        }
        if let Some(target_text) =
            describe_counter_target_with_positive_cast_origin(counter_spell)
        {
            return format!("Counter {target_text}");
        }
        if let ChooseSpec::Target(inner) = &counter_spell.target
            && let ChooseSpec::Object(filter) = inner.as_ref()
            && filter.any_of.len() == 2
            && filter.any_of.iter().any(|candidate| {
                candidate.zone == Some(Zone::Stack)
                    && candidate.stack_kind == Some(StackObjectKind::TriggeredAbility)
            })
            && filter.any_of.iter().any(|candidate| {
                candidate.zone == Some(Zone::Stack)
                    && candidate.stack_kind == Some(StackObjectKind::Spell)
                    && candidate.colorless
            })
        {
            return "Counter target triggered ability or colorless spell".to_string();
        }
        if let Some(target_text) = describe_counter_all_stack_abilities(&counter_spell.target) {
            return format!("Counter {target_text}");
        }
        let target_text = describe_choose_spec(&counter_spell.target);
        // "counter target spell with mana value X or less, where X is the
        // number of Faeries you control": the filter's X comparison carries
        // its own definition.
        let where_clause =
            choose_spec_filter_where_x_clause(&counter_spell.target).unwrap_or_default();
        return format!("Counter {target_text}{where_clause}");
    }
    if let Some(unless_pays) = effect.downcast_ref::<crate::effects::UnlessPaysEffect>() {
        // "destroy that creature unless its controller pays 2 life. A creature
        // destroyed this way can't be regenerated." (Giant Albatross): the
        // payment gates the destruction, not the regeneration rider.
        if let [inner] = unless_pays.effects.as_slice()
            && let Some(destroy) =
                inner.downcast_ref::<crate::effects::DestroyNoRegenerationEffect>()
            && destroy.creature_destroyed_this_way_surface
        {
            let mut plain_destroy = destroy.clone();
            plain_destroy.creature_destroyed_this_way_surface = false;
            let mut plain = unless_pays.clone();
            plain.effects = vec![Effect::new(plain_destroy)];
            let rendered = describe_effect(&Effect::new(plain));
            if let Some((head, unless)) = rendered.split_once(". It can't be regenerated unless ")
            {
                return format!(
                    "{head} unless {unless}. A creature destroyed this way can't be regenerated"
                );
            }
        }
        if let Some(compact) =
            describe_destroy_unless_controller_pays_toughness_life(unless_pays)
        {
            return compact;
        }
        if let Some(compact) =
            describe_target_source_damage_unless_referential_sacrifice(unless_pays)
        {
            return compact;
        }
        // A choice between actions names its payer in full ("unless that
        // player sacrifices a nonland permanent of their choice or discards a
        // card", Torment of Hailfire).
        let action_alternatives = matches!(
            unless_pays.cost.kind(),
            ironsmith_core::TotalCostKind::OneOf(_)
        );
        let payer = match unless_pays.player {
            PlayerFilter::Any => "any player".to_string(),
            PlayerFilter::Opponent => "any opponent".to_string(),
            PlayerFilter::IteratedPlayer if !action_alternatives => iterated_player_subject_name()
                .unwrap_or_else(|| describe_player_filter(&unless_pays.player)),
            _ => describe_player_filter(&unless_pays.player),
        };
        // An unless cost resolves "you" relative to its payer (unless_pays
        // executor), so another payer's cost names their own zones
        // ("exiles all cards from their graveyard", Grip of Amnesia).
        let _payer_scope = ironsmith_core::filter_model::PayerPossessiveScope::install(
            unless_pays.player != PlayerFilter::You,
        );
        let pay_verb = player_verb(&payer, "pay", "pays");
        let counter_target = if let [counter_effect] = unless_pays.effects.as_slice() {
            counter_effect
                .downcast_ref::<crate::effects::CounterEffect>()
                .filter(|counter| counter.exile_permission.is_none())
                .map(|counter| &counter.target)
        } else {
            None
        };
        let display = if let Some(target) = counter_target {
            describe_total_cost_payment_for_same_sole_target(&unless_pays.cost, target)
        } else {
            describe_total_cost_payment(&unless_pays.cost)
        };
        let payment_text = display.strip_prefix("Pay ").unwrap_or(&display).to_string();
        if let Some(prefix) =
            describe_unless_target_pays_lose_and_gain_prefix(unless_pays, &payment_text)
        {
            return prefix;
        }
        let action_payment_text = |payment: &str| -> Option<String> {
            let (base, third_person, rest) = if let Some(rest) = payment.strip_prefix("Sacrifice ")
            {
                ("sacrifice", "sacrifices", rest)
            } else if let Some(rest) = payment.strip_prefix("Discard ") {
                ("discard", "discards", rest)
            } else if let Some(rest) = payment.strip_prefix("Exile ") {
                ("exile", "exiles", rest)
            } else if let Some(rest) = payment.strip_prefix("Mill ") {
                ("mill", "mills", rest)
            } else if let Some(rest) = payment.strip_prefix("Waterbend ") {
                ("waterbend", "waterbends", rest)
            } else if let Some(rest) = payment.strip_prefix("Put ") {
                // "unless you put two cards from your graveyard on the
                // bottom of your library" (Gurzigost).
                ("put", "puts", rest)
            } else {
                return None;
            };
            let verb = player_verb(&payer, base, third_person);
            Some(format!("{verb} {rest}"))
        };
        if let ironsmith_core::TotalCostKind::OneOf(branches) = unless_pays.cost.kind() {
            let branch_texts = branches
                .iter()
                .map(|branch| {
                    let branch_display = if let Some(target) = counter_target {
                        describe_total_cost_payment_for_same_sole_target(branch, target)
                    } else {
                        describe_total_cost_payment(branch)
                    };
                    let branch_payment_text = branch_display
                        .strip_prefix("Pay ")
                        .unwrap_or(&branch_display)
                        .to_string();
                    action_payment_text(&branch_payment_text)
                        .unwrap_or_else(|| format!("{pay_verb} {branch_payment_text}"))
                })
                .collect::<Vec<_>>();
            if !branch_texts.is_empty() {
                let inner_text = describe_effect_list(&unless_pays.effects);
                if unless_pays.leading_surface {
                    return format!(
                        "Unless {} {}, {}",
                        payer,
                        branch_texts.join(" or "),
                        lowercase_first(&inner_text)
                    );
                }
                return format!(
                    "{} unless {} {}",
                    inner_text,
                    payer,
                    branch_texts.join(" or ")
                );
            }
        }
        if unless_pays.leading_surface {
            let inner_text = lowercase_first(&describe_effect_list(&unless_pays.effects));
            if let Some(action_text) = action_payment_text(&payment_text) {
                return format!("Unless {payer} {action_text}, {inner_text}");
            }
            return format!("Unless {payer} {pay_verb} {payment_text}, {inner_text}");
        }
        if unless_pays.effects.len() == 1
            && let Some(counter) =
                unless_pays.effects[0].downcast_ref::<crate::effects::CounterEffect>()
            && counter.exile_permission.is_none()
        {
            // "counter that spell or ability unless its controller pays {2}"
            // (Diffusion Sliver): the triggering stack object is named by
            // its kind, and its own controller pays.
            if let Some(noun) =
                crate::compiled_text::normalize_common::triggering_stack_object_noun()
                && matches!(
                    counter.target.base(),
                    ChooseSpec::Tagged(tag) if tag.as_str() == "triggering_source"
                )
                && matches!(
                    &unless_pays.player,
                    PlayerFilter::ControllerOf(crate::target::ObjectRef::Tagged(tag))
                        if tag.as_str() == "triggering_source"
                )
            {
                return format!("Counter that {noun} unless its controller pays {payment_text}");
            }
            let countered = if counter.that_spell_surface
                && matches!(counter.target.base(), ChooseSpec::Tagged(_))
            {
                "that spell".to_string()
            } else {
                describe_choose_spec(&counter.target)
            };
            if let Some(action_text) = action_payment_text(&payment_text) {
                return format!("Counter {countered} unless {payer} {action_text}");
            }
            return format!(
                "Counter {} unless {} {} {}",
                countered,
                payer,
                pay_verb,
                payment_text
            );
        }

        if unless_pays.player == PlayerFilter::IteratedPlayer
            && unless_pays.effects.len() == 1
            && let Some(for_players) =
                unless_pays.effects[0].downcast_ref::<crate::effects::ForPlayersEffect>()
            && for_players.filter == PlayerFilter::Any
            && for_players.effects.len() == 1
        {
            let inner_text = describe_effect_list(&for_players.effects);
            return format!("For each player, {inner_text} unless they pay {payment_text}");
        }

        let mut inner_text = describe_effect_list(&unless_pays.effects);
        // A trailing condition continues the granting instruction. Keep the
        // duration outside its quoted ability, without a sentence-ending period
        // between that ability and the condition.
        if let [inner] = unless_pays.effects.as_slice()
            && let Some(continuous) = inner.downcast_ref::<crate::effects::ApplyContinuousEffect>()
            && continuous.until == Until::EndOfTurn
            && let Some(grant) = inner_text.strip_prefix("Until end of turn, ")
            && let Some(grant) = grant.trim_end_matches('.').strip_suffix(".\"")
        {
            inner_text = format!("{}\" until end of turn", capitalize_first(grant));
        }
        if let Some(action_text) = action_payment_text(&payment_text) {
            return format!("{} unless {} {}", inner_text, payer, action_text);
        }
        if let Some(prefix) =
            describe_unless_any_player_pays_search_prefix(unless_pays, &payment_text)
        {
            return prefix;
        }
        return format!(
            "{} unless {} {} {}",
            inner_text, payer, pay_verb, payment_text
        );
    }
    if let Some(unless_action) = effect.downcast_ref::<crate::effects::UnlessActionEffect>() {
        if unless_action.player == PlayerFilter::You
            && let [return_effect] = unless_action.effects.as_slice()
            && let Some(return_to_hand) = return_effect
                .downcast_ref::<crate::effects::ReturnFromGraveyardToHandEffect>()
            && !return_to_hand.random
            && return_to_hand.target.count().is_single()
            && let ChooseSpec::Object(return_filter) = return_to_hand.target.base()
            && let [unlock_effect] = unless_action.alternative.as_slice()
            && let Some(unlock) =
                unlock_effect.downcast_ref::<crate::effects::UnlockRoomDoorEffect>()
            && unlock.player == PlayerFilter::You
        {
            let mut actual_return_filter = return_filter.clone();
            actual_return_filter.union_surface = Default::default();
            let expected_return_filter = ObjectFilter::enchantment()
                .in_zone(Zone::Graveyard)
                .owned_by(PlayerFilter::You);
            let mut actual_room_filter = unlock.room_filter.clone();
            actual_room_filter.union_surface = Default::default();
            let expected_room_filter = ObjectFilter::default()
                .with_subtype(crate::types::Subtype::Room)
                .you_control()
                .in_zone(Zone::Battlefield);
            if actual_return_filter == expected_return_filter
                && actual_room_filter == expected_room_filter
            {
                return "Return an enchantment card from your graveyard to your hand or unlock a locked door of a Room you control".to_string();
            }
        }
        if let Some(compact) = describe_typed_unless_source_damage(unless_action) {
            return compact;
        }
        let inner_text = describe_effect_list(&unless_action.effects);
        if unless_action.player == PlayerFilter::You
            && let Some(alternative_text) = describe_permanent_keyword_choice_alternative(
                &unless_action.alternative,
                &unless_action.effects,
            )
        {
            return format!("{inner_text} or {alternative_text}");
        }
        if unless_action.alternative.len() == 1
            && let Some(pay_mana) =
                unless_action.alternative[0].downcast_ref::<crate::effects::PayManaEffect>()
            && let ChooseSpec::Player(alternative_player) = &pay_mana.player
            && *alternative_player == unless_action.player
        {
            let payment_text = pay_mana.cost.to_oracle();
            return format!("{} or pay {}", inner_text, payment_text);
        }
        if unless_action.alternative.len() == 1
            && let Some(lose_life) =
                unless_action.alternative[0].downcast_ref::<crate::effects::LoseLifeEffect>()
            && let ChooseSpec::Player(alternative_player) = &lose_life.player
            && *alternative_player == unless_action.player
        {
            let payer = match alternative_player {
                PlayerFilter::Any => "any player".to_string(),
                _ => describe_player_filter(alternative_player),
            };
            let pay_verb = player_verb(&payer, "pay", "pays");
            return format!(
                "{} unless {} {} {} life",
                inner_text,
                payer,
                pay_verb,
                describe_value(&lose_life.amount)
            );
        }
        if unless_action.alternative.len() == 1
            && let Some(or_choice) =
                unless_action.alternative[0].downcast_ref::<crate::effects::UnlessActionEffect>()
            && or_choice.player == unless_action.player
        {
            let player = describe_player_filter(&unless_action.player);
            let strip_player_prefix = |text: String| {
                if text == player {
                    return text;
                }
                let prefix = format!("{player} ");
                text.strip_prefix(&prefix)
                    .map(str::to_string)
                    .unwrap_or(text)
            };
            let first_choice = strip_player_prefix(describe_effect_list(&or_choice.effects));
            let second_choice = strip_player_prefix(describe_effect_list(&or_choice.alternative));
            return format!(
                "{} unless {} {} or {}",
                inner_text, player, first_choice, second_choice
            );
        }
        // "each opponent loses 3 life unless they discard a card" (Court of
        // Ambition): the alternative's actor is the loop's clause subject.
        let describe_alternative = || {
            (
                describe_effect_list(&unless_action.alternative),
                describe_player_filter(&unless_action.player),
            )
        };
        let (alt_text, player) = match iterated_player_subject_name() {
            Some(subject) if unless_action.player == PlayerFilter::IteratedPlayer => {
                with_iterated_player_names(&subject, &subject, describe_alternative)
            }
            _ => describe_alternative(),
        };
        if inner_text.contains("to that player")
            && alt_text.contains("sacrifices a creature")
            && alt_text.starts_with("target player")
        {
            let sacrifice = alt_text
                .trim_start_matches("target player")
                .trim_start()
                .trim_start_matches("target player")
                .trim_start();
            return format!("{inner_text} unless that player {sacrifice}");
        }
        // The alternative is rendered as its own sentence ("You return two
        // Forests ...", "Exile a card ..."); inside the unless clause it
        // continues the sentence after its payer.
        let alt_text = lowercase_first(&alt_text);
        let unless_clause = if alt_text == player || alt_text.starts_with(&format!("{player} ")) {
            alt_text
        } else if unless_action.player != PlayerFilter::You && alt_text.starts_with("you ") {
            // Another player chooses an action of yours: "unless any
            // opponent has you draw a card" (Research // Development).
            format!("{player} {} {alt_text}", player_verb(&player, "have", "has"))
        } else {
            format!("{player} {alt_text}")
        };
        return format!("{} unless {}", inner_text, unless_clause);
    }
    if let Some(put_counters) = effect.downcast_ref::<crate::effects::PutCountersEffect>() {
        if put_counters.counter_kind_from_trigger
            && matches!(put_counters.amount.unhinted(), Value::Fixed(1))
        {
            return format!(
                "Put one of each of those kinds of counters on {}",
                describe_choose_spec(&put_counters.target)
            );
        }
        if put_counters.counter_kind_from_trigger {
            return format!(
                "Put the same number and kind of counters on {}",
                describe_choose_spec(&put_counters.target)
            );
        }
        // "put its +1/+1 counters on target creature you control" (Selfless
        // Police Captain): as many counters of the same kind as the
        // triggering object had.
        if let Value::CountersOn(source, Some(counted)) = put_counters.amount.unhinted()
            && *counted == put_counters.counter_type
            && matches!(source.as_ref(), ChooseSpec::Tagged(tag) if tag.as_str() == "triggering")
            && put_counters.maximum_total.is_none()
            && !put_counters.distributed
            && put_counters.target_count.is_none()
        {
            return format!(
                "Put its {} counters on {}",
                describe_counter_type(put_counters.counter_type),
                describe_choose_spec(&put_counters.target)
            );
        }
        if let Some(maximum) = put_counters.maximum_total {
            let mut uncapped = put_counters.clone();
            uncapped.maximum_total = None;
            let target = describe_choose_spec(&put_counters.target);
            return format!(
                "{}. This ability can't cause the total number of {} counters on {} to be greater than {}",
                describe_effect(&crate::effect::Effect::new(uncapped)),
                describe_counter_type(put_counters.counter_type), target, maximum,
            );
        }
        if put_counters.completion_action == Some(crate::events::KeywordActionKind::Blight)
            && put_counters.counter_type == CounterType::MinusOneMinusOne
            && put_counters.target == ChooseSpec::Object(ObjectFilter::creature().you_control())
            && put_counters.target_count.is_none()
            && !put_counters.distributed
        {
            return format!("Blight {}", describe_value(&put_counters.amount));
        }
        if put_counters.distributed {
            // A mandatory member leads the recipient list: "among it and any
            // number of commanders".
            let recipients = match put_counters.required_recipient.as_ref() {
                Some(required) => format!(
                    "{} and {}",
                    if matches!(required.base(), ChooseSpec::Source) {
                        "it".to_string()
                    } else {
                        describe_choose_spec(required)
                    },
                    describe_choose_spec(&put_counters.target)
                ),
                None => describe_choose_spec(&put_counters.target),
            };
            if let Some((counter_text, where_x)) =
                describe_counter_count_with_where_x(&put_counters.amount, put_counters.counter_type)
            {
                return format!("Distribute {counter_text} among {recipients}, where X is {where_x}");
            }
            // "distribute a number of +1/+1 counters equal to the number of
            // +1/+1 counters on this creature" (Vastwood Hydra).
            if matches!(
                put_counters.amount.unhinted(),
                Value::CountersOnSource(_) | Value::CountersOn(..)
            ) {
                return format!(
                    "Distribute a number of {} counters equal to {} among {recipients}",
                    describe_counter_type(put_counters.counter_type),
                    describe_value(&put_counters.amount),
                );
            }
            return format!(
                "Distribute {} among {recipients}",
                describe_put_counter_phrase(&put_counters.amount, put_counters.counter_type),
            );
        }
        let mut target = describe_choose_spec(&put_counters.target);
        if let ChooseSpec::WithCount(inner, count) = &put_counters.target
            && matches!(inner.as_ref(), ChooseSpec::Target(_))
            && !count.is_single()
            && count.max != Some(1)
            && !target.starts_with("each of ")
        {
            target = format!("each of {target}");
        }
        // "Put a stun counter on each of those creatures" (Hapatra): the
        // objects an earlier instruction tapped are an anaphoric group.
        if let Some(noun) = target
            .strip_prefix("each ")
            .and_then(|rest| rest.strip_suffix(" tapped this way"))
            && !noun.is_empty()
            && noun.chars().all(|ch| ch.is_ascii_alphabetic())
        {
            target = format!("each of those {noun}s");
        }
        // "put a +1/+1 counter on Kathril for each counter put on a creature
        // this way" (Kathril, Aspect Warper): one per counter the preceding
        // placement instructions actually put.
        if put_counters.amount.has_surface_hint(ValueSurfaceHint::ForEach)
            && let Value::PriorEffectMetric { query, .. } | Value::PendingPriorEffectMetric(query) =
                put_counters.amount.unhinted()
            && query.metric == crate::effect::EffectMetric::CountersPut
            && query.player.is_none()
        {
            let counter = match query.counter_type {
                Some(kind) => format!("{} counter", describe_counter_type(kind)),
                None => "counter".to_string(),
            };
            let recipient = query
                .filter
                .as_ref()
                .map(|filter| {
                    // The recipients were on the battlefield when the
                    // counters were put; "this way" already says so.
                    let mut filter = filter.clone();
                    if filter.zone == Some(Zone::Battlefield) {
                        filter.zone = None;
                    }
                    format!(
                        " on {}",
                        with_indefinite_article(&describe_for_each_count_filter(&filter))
                    )
                })
                .unwrap_or_default();
            return format!(
                "Put {} on {target} for each {counter} put{recipient} this way",
                describe_put_counter_phrase(&Value::Fixed(1), put_counters.counter_type),
            );
        }
        if let Some(phrase) = describe_for_each_effect_metric(&put_counters.amount)
            .or_else(|| describe_coin_result_for_each_basis(&put_counters.amount))
        {
            return format!(
                "Put {} on {target} for each {phrase}",
                describe_put_counter_phrase(&Value::Fixed(1), put_counters.counter_type),
            );
        }
        if let Value::Count(filter) = &put_counters.amount
            && matches!(
                put_counters.counter_type,
                crate::object::CounterType::PlusOnePlusOne
                    | crate::object::CounterType::MinusOneMinusOne
            )
        {
            return format!(
                "Put a {} counter on {target} for each {}",
                describe_counter_type(put_counters.counter_type),
                describe_for_each_count_filter(filter)
            );
        }
        if put_counters
            .amount
            .has_surface_hint(ValueSurfaceHint::EqualToAfterTarget)
        {
            let amount = put_counters
                .amount
                .clone()
                .without_surface_hint(ValueSurfaceHint::EqualToAfterTarget)
                .without_surface_hint(ValueSurfaceHint::EqualTo);
            return format!(
                "Put a number of {} counters on {target} equal to {}",
                describe_counter_type(put_counters.counter_type),
                describe_value(&amount)
            );
        }
        if let Some((multiplier, for_each)) =
            describe_for_each_multiplier_and_basis(&put_counters.amount)
        {
            let counter =
                describe_put_counter_phrase(&Value::Fixed(multiplier), put_counters.counter_type);
            return format!(
                "Put {counter} on {target} for each {for_each}",
            );
        }
        if let Some(group_size) = life_lost_this_way_group_size(&put_counters.amount) {
            return format!(
                "Put {} on {target} for each {group_size} life lost this way",
                describe_put_counter_phrase(&Value::Fixed(1), put_counters.counter_type),
            );
        }
        if let Some((counter_text, where_x)) =
            describe_counter_count_with_where_x(&put_counters.amount, put_counters.counter_type)
        {
            return format!("Put {counter_text} on {target}, where X is {where_x}");
        }
        if let Value::ManaValueOf(spec) = &put_counters.amount
            && matches!(spec.base(), ChooseSpec::Tagged(tag) if tag.as_str() == crate::tag::SOURCE_EXILED_TAG)
        {
            return format!(
                "Put a number of {} counters on {target} equal to the mana value of the exiled card",
                describe_counter_type(put_counters.counter_type)
            );
        }
        if let Value::CountersOn(spec, Some(counter_type)) = &put_counters.amount
            && is_graveyard_same_stable_tagged_spec(spec)
        {
            return format!(
                "Put its {} counters on {target}",
                describe_counter_type(*counter_type),
            );
        }
        if let Some((amount_text, basis_text)) = describe_dynamic_counter_amount_phrase(
            &put_counters.amount,
            put_counters.counter_type,
            &target,
        ) {
            return format!("Put {amount_text} on {target}, where X is {basis_text}");
        }
        if let Value::Add(left, right) = &put_counters.amount
            && left == right
        {
            let per_text = match left.as_ref() {
                Value::Count(filter) => Some(describe_for_each_count_filter(filter)),
                Value::EffectMetric { metric, .. } | Value::PendingEffectMetric { metric, .. } => {
                    match metric {
                        crate::effect::EffectMetric::Count
                        | crate::effect::EffectMetric::AffectedCount => {
                            Some("object affected this way".to_string())
                        }
                        crate::effect::EffectMetric::ChosenCount => {
                            Some("object chosen this way".to_string())
                        }
                        crate::effect::EffectMetric::LifeLost => {
                            Some("1 life lost this way".to_string())
                        }
                        _ => None,
                    }
                }
                Value::SpellsCastThisTurn(player) => {
                    Some(describe_for_each_spells_cast_this_turn(player, false))
                }
                Value::SpellsCastBeforeThisTurn(player) => {
                    Some(describe_for_each_spells_cast_this_turn(player, true))
                }
                Value::Add(inner, offset)
                    if matches!(offset.as_ref(), Value::Fixed(n) if *n == -1)
                        && matches!(inner.as_ref(), Value::SpellsCastThisTurn(_)) =>
                {
                    if let Value::SpellsCastThisTurn(player) = inner.as_ref() {
                        Some(describe_for_each_spells_cast_this_turn(player, true))
                    } else {
                        None
                    }
                }
                _ => None,
            };
            if let Some(per_text) = per_text {
                return format!(
                    "Put two {} counters on {target} for each {per_text}",
                    describe_counter_type(put_counters.counter_type),
                );
            }
        }
        // "put a +1/+1 counter on this creature for each 1 damage dealt to
        // you this turn" (Discordant Spirit).
        if let Value::DamageDealtToPlayersThisTurn(PlayerFilter::You) =
            put_counters.amount.unhinted()
        {
            return format!(
                "Put {} on {target} for each 1 damage dealt to you this turn",
                describe_put_counter_phrase(&Value::Fixed(1), put_counters.counter_type),
            );
        }
        let target_where_clause =
            choose_spec_dynamic_count_value_where_clause(&put_counters.target)
                .or_else(|| choose_spec_filter_where_x_clause(&put_counters.target))
                .unwrap_or_default();
        return format!(
            "Put {} on {}{}",
            describe_put_counter_phrase(&put_counters.amount, put_counters.counter_type),
            target,
            target_where_clause
        );
    }
    if let Some(remove_counters) = effect.downcast_ref::<crate::effects::RemoveCountersEffect>() {
        // "Target player loses all poison counters" (Leeches): every counter
        // of the kind leaves the player holder (CR 122.8).
        if let ChooseSpec::Player(_) = remove_counters.target.base()
            && let Value::PlayerCounters(_, found_counter) = remove_counters.count.unhinted()
            && *found_counter == remove_counters.counter_type
        {
            let player = describe_choose_spec(&remove_counters.target);
            return format!(
                "{} {} all {} counters",
                capitalize_first(&player),
                player_verb(&player, "lose", "loses"),
                describe_counter_type(remove_counters.counter_type)
            );
        }
        // "remove that many reprieve counters from this creature" (Magnanimous
        // Magistrate): when the amount is a characteristic of another tagged
        // object, "it" would read as that object, so name the source.
        let amount_names_other_object = matches!(
            remove_counters.count.unhinted(),
            Value::ManaValueOf(spec) | Value::PowerOf(spec) | Value::ToughnessOf(spec)
                if matches!(spec.base(), ChooseSpec::Tagged(_))
        );
        if matches!(remove_counters.target, ChooseSpec::Source) && amount_names_other_object {
            return format!(
                "Remove a number of {} counters equal to {} from {}",
                describe_counter_type(remove_counters.counter_type),
                describe_value(&remove_counters.count),
                describe_choose_spec(&remove_counters.target)
            );
        }
        let target = if matches!(remove_counters.target, ChooseSpec::Source) {
            "it".to_string()
        } else {
            describe_choose_spec(&remove_counters.target)
        };
        let counter_phrase = describe_remove_counter_phrase(
            &remove_counters.count,
            remove_counters.counter_type,
            &remove_counters.target,
        );
        return format!("Remove {} from {}", counter_phrase, target);
    }
    if let Some(remove_counters_among) =
        effect.downcast_ref::<crate::effects::RemoveAnyCountersAmongEffect>()
    {
        return crate::effects::remove_any_counters_among_cost_display(remove_counters_among);
    }
    if let Some(remove_any_from_source) =
        effect.downcast_ref::<crate::effects::RemoveAnyCountersFromSourceEffect>()
    {
        return remove_any_from_source.cost_display();
    }
    if let Some(remove_up_to_counters) =
        effect.downcast_ref::<crate::effects::RemoveUpToCountersEffect>()
    {
        let target = describe_choose_spec(&remove_up_to_counters.target);
        let preposition = if matches!(
            remove_up_to_counters.target.unhinted(),
            ChooseSpec::All(_)
        ) {
            "from among"
        } else {
            "from"
        };
        // "any number of" is an upper bound of every counter of that kind on
        // the holder(s) themselves.
        if let Value::CountersOn(counter_source, Some(counter_type)) =
            remove_up_to_counters.max_count.unhinted()
            && counter_source.unhinted() == remove_up_to_counters.target.unhinted()
            && *counter_type == remove_up_to_counters.counter_type
        {
            return format!(
                "Remove any number of {} counters {preposition} {target}",
                describe_counter_type(remove_up_to_counters.counter_type),
            );
        }
        let counter_noun = if remove_up_to_counters.max_count.unhinted() == &Value::Fixed(1) {
            "counter"
        } else {
            "counters"
        };
        return format!(
            "Remove up to {} {} {counter_noun} {preposition} {target}",
            describe_up_to_count(&remove_up_to_counters.max_count),
            describe_counter_type(remove_up_to_counters.counter_type),
        );
    }
    if let Some(remove_up_to_any_counters) =
        effect.downcast_ref::<crate::effects::RemoveUpToAnyCountersEffect>()
    {
        let target = describe_choose_spec(&remove_up_to_any_counters.target);
        if remove_up_to_any_counters.up_to
            && let Value::CountersOn(counter_source, None) =
                remove_up_to_any_counters.max_count.unhinted()
            && counter_source.unhinted() == remove_up_to_any_counters.target.unhinted()
        {
            // "Remove any number of counters from among permanents on the
            // battlefield" (Eventide's Shadow): a pooled removal over a set.
            if matches!(remove_up_to_any_counters.target.base(), ChooseSpec::All(_))
                && let Some(rest) = target.strip_prefix("all ")
            {
                let zone = if rest.contains("battlefield") || rest.contains(" you control") {
                    ""
                } else {
                    " on the battlefield"
                };
                return format!("Remove any number of counters from among {rest}{zone}");
            }
            return format!("Remove any number of counters from {target}");
        }
        if let Value::CountersOn(counter_source, None) = &remove_up_to_any_counters.max_count
            && counter_source.unhinted() == remove_up_to_any_counters.target.unhinted()
        {
            return format!("Remove all counters from {target}");
        }
        // "Target opponent loses all counters" (Suncleanser): a player's own
        // counters, every one of them (CR 122.1).
        if !remove_up_to_any_counters.up_to
            && let Value::CountersOn(counted, None) = remove_up_to_any_counters.max_count.unhinted()
            && let ChooseSpec::EachPlayer(counted_player) = counted.unhinted()
            && match remove_up_to_any_counters.target.unhinted() {
                ChooseSpec::Player(player) => player == counted_player,
                ChooseSpec::Target(inner) => matches!(
                    (inner.as_ref(), counted_player),
                    (ChooseSpec::Player(player), PlayerFilter::Target(targeted))
                        if player == targeted.as_ref()
                ),
                _ => false,
            }
        {
            return format!("{} loses all counters", capitalize_first(&target));
        }
        if !remove_up_to_any_counters.up_to {
            if remove_up_to_any_counters.max_count == Value::Fixed(1) {
                return format!("Remove a counter from {target}");
            }
            // "Remove X counters from target permanent, where X is the number
            // of Elves you control" (Thornmantle Striker): a dynamic count
            // reads as X with its basis.
            if let Some(where_x) = describe_where_x_basis(&remove_up_to_any_counters.max_count) {
                return format!("Remove X counters from {target}, where X is {where_x}");
            }
            return format!(
                "Remove {} counters from {}",
                describe_value(&remove_up_to_any_counters.max_count),
                target
            );
        }
        return format!(
            "Remove up to {} counters {} {}",
            describe_up_to_count(&remove_up_to_any_counters.max_count),
            if matches!(
                remove_up_to_any_counters.target.unhinted(),
                ChooseSpec::All(_)
            ) {
                "from among"
            } else {
                "from"
            },
            target,
        );
    }
    if let Some(move_counters) = effect.downcast_ref::<crate::effects::MoveAllCountersEffect>() {
        let from_text = describe_choose_spec(&move_counters.from);
        if !move_counters.remove_from_source {
            // "Whenever a nontoken creature you control enters, ... put the
            // same number of each kind of counter on that creature" (Denry
            // Klin): the source keeps its counters and copies them onto the
            // triggering object.
            if matches!(move_counters.from, ChooseSpec::Source)
                && matches!(move_counters.to.unhinted(), ChooseSpec::Tagged(tag) if tag.as_str() == "triggering")
            {
                return format!(
                    "Put the same number of each kind of counter on {}",
                    describe_choose_spec(&move_counters.to)
                );
            }
            if matches!(move_counters.from, ChooseSpec::Source) || from_text == "it" {
                return format!("Put its counters on {}", describe_choose_spec(&move_counters.to));
            }
            return format!("Put the same number of each kind of counter on {} as on {}",
                describe_choose_spec(&move_counters.to), from_text);
        }
        return format!(
            "Move all counters from {} onto {}",
            from_text,
            describe_choose_spec(&move_counters.to)
        );
    }
    if let Some(proliferate) = effect.downcast_ref::<crate::effects::ProliferateEffect>() {
        if proliferate.ordinary_counter_placement {
            return "Choose any number of permanents and/or players, then give each another counter of each kind already there".into();
        }

        if let Some(where_x) = describe_where_x_basis(&proliferate.count) {
            return format!("Proliferate X times, where X is {where_x}");
        }
        return match &proliferate.count {
            crate::effect::Value::Fixed(1) => "Proliferate".to_string(),
            crate::effect::Value::Fixed(2) => "Proliferate twice".to_string(),
            count => {
                let amount = describe_value(count);
                if amount.starts_with("the ") {
                    format!("Proliferate a number of times equal to {amount}")
                } else {
                    format!("Proliferate {amount} times")
                }
            }
        };
    }
    if let Some(reveal_from_hand) = effect.downcast_ref::<crate::effects::RevealFromHandEffect>() {
        return reveal_from_hand.cost_display();
    }
    if let Some(reveal) = effect.downcast_ref::<crate::effects::RevealSourceFromHandEffect>() {
        return if reveal.duration == ironsmith_core::RevealSourceFromHandDuration::UntilUpkeepEndsOrLeavesHand {
            "Reveal this card from your hand until upkeep ends".to_string()
        } else { "Reveal this card from your hand".to_string() };
    }
    if let Some(return_to_battlefield) =
        effect.downcast_ref::<crate::effects::MoveToZoneEffect>().and_then(crate::effect_text_shared::GraveyardReturn::from_move)
    {
        let where_clause = choose_spec_dynamic_count_value_where_clause(&return_to_battlefield.target)
            .or_else(|| choose_spec_filter_where_x_clause(&return_to_battlefield.target))
            .unwrap_or_default();
        if matches!(return_to_battlefield.target.unhinted(), ChooseSpec::Source) {
            // An exile-functional source returns from exile (Darigaaz
            // Reincarnated), not from the graveyard.
            // The ability's condition already named the graveyard (Nether
            // Spirit).
            let origin = if super::single_effects_early::RENDERING_EXILE_FUNCTIONAL_ABILITY
                .with(std::cell::Cell::get)
                || crate::compiled_text::render_effects::graveyard_named_by_condition()
            {
                ""
            } else {
                " from your graveyard"
            };
            // "that creature's controller returns this Aura from its owner's
            // graveyard to the battlefield" (Traveling Plague).
            if let Some(player) = &return_to_battlefield.returning_player {
                let actor = describe_player_filter(player);
                let origin = if origin.is_empty() { "" } else { " from its owner's graveyard" };
                return append_battlefield_entry_counter_surface(
                    format!(
                        "{} {} {}{origin} to the battlefield{}{where_clause}",
                        capitalize_first(&actor),
                        player_verb(&actor, "return", "returns"),
                        describe_choose_spec(&return_to_battlefield.target),
                        if return_to_battlefield.tapped { " tapped" } else { "" }
                    ),
                    &return_to_battlefield.enters_with_counters,
                );
            }
            return append_battlefield_entry_counter_surface(
                format!(
                    "Return {}{origin} to the battlefield{}{where_clause}",
                    describe_choose_spec(&return_to_battlefield.target),
                    if return_to_battlefield.tapped {
                        " tapped"
                    } else {
                        ""
                    }
                ),
                &return_to_battlefield.enters_with_counters,
            );
        }
        // "Choose target creature card in your graveyard. ... Return the
        // chosen card to the battlefield": the chosen object is a graveyard
        // card, so oracle names it as a card without restating the zone.
        if let ChooseSpec::Tagged(tag) = return_to_battlefield.target.unhinted()
            && tag.as_str() == "__chosen_objects__"
        {
            let described = describe_choose_spec(&return_to_battlefield.target);
            if let Some(noun) = described.strip_prefix("the chosen ") {
                let noun = if noun.ends_with('s') { "cards" } else { "card" };
                return append_battlefield_entry_counter_surface(
                    format!(
                        "Return the chosen {noun} to the battlefield{}{where_clause}",
                        if return_to_battlefield.tapped {
                            " tapped"
                        } else {
                            ""
                        }
                    ),
                    &return_to_battlefield.enters_with_counters,
                );
            }
        }
        if return_to_battlefield.target.source_reference_surface().is_some()
            && matches!(
                return_to_battlefield.target.unhinted(),
                ChooseSpec::Tagged(_) | ChooseSpec::Iterated
            )
        {
            return append_battlefield_entry_counter_surface(
                format!(
                    "Return {} to the battlefield{}{where_clause}",
                    describe_choose_spec(&return_to_battlefield.target),
                    if return_to_battlefield.tapped {
                        " tapped"
                    } else {
                        ""
                    }
                ),
                &return_to_battlefield.enters_with_counters,
            );
        }
        // "Return those cards from your graveyard to the battlefield"
        // (Revivify): the authored plural reference to a tagged set.
        if let ChooseSpec::All(filter) = return_to_battlefield.target.base()
            && filter.has_plural_pronoun_reference_surface()
            && filter.tagged_constraints.iter().any(|constraint| {
                constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
            })
            && let Some(crate::target::SourceReferenceSurface::ThisPermanentType(reference)) =
                &filter.source_surface
            && reference.starts_with("those ")
        {
            return append_battlefield_entry_counter_surface(
                format!(
                    "Return {reference} to the battlefield{}{where_clause}",
                    if return_to_battlefield.tapped { " tapped" } else { "" }
                ),
                &return_to_battlefield.enters_with_counters,
            );
        }
        // "For each permanent type, return up to one card of that type from
        // your graveyard to the battlefield" (Revival Experiment).
        if let ChooseSpec::Object(filter) = return_to_battlefield.target.base()
            && filter.zone == Some(Zone::Graveyard)
            && filter.one_per_card_type
            && filter.owner == Some(PlayerFilter::You)
            && !return_to_battlefield.tapped
        {
            let type_noun = if filter.has_all_permanent_card_types() {
                "permanent type"
            } else if filter.card_types.is_empty() {
                "card type"
            } else {
                ""
            };
            if !type_noun.is_empty() {
                return format!(
                    "For each {type_noun}, return up to one card of that type from your graveyard to the battlefield{where_clause}"
                );
            }
        }
        if let Some(owner) = graveyard_owner_from_spec(&return_to_battlefield.target) {
            let target_text =
                describe_choose_spec_without_graveyard_zone(&return_to_battlefield.target);
            let controller_suffix = match return_to_battlefield.target.base() {
                ChooseSpec::Object(filter) | ChooseSpec::All(filter)
                    if filter.has_enters_under_controller_surface() =>
                {
                    " under their control"
                }
                _ => "",
            };
            let from_text = match owner {
                Some(owner) => format!(
                    "{} graveyard",
                    describe_possessive_player_filter(&owner)
                ),
                None => "a graveyard".to_string(),
            };
            let history_clause =
                graveyard_entry_history_clause_for_spec(&return_to_battlefield.target);
            let destination_first = matches!(
                return_to_battlefield.target.base(),
                ChooseSpec::Object(filter) | ChooseSpec::All(filter)
                    if filter.has_return_destination_first_surface()
            );
            // "any number of target creature cards that each have a different
            // mana value X or less" (Agadeem's Awakening): the distinct-value
            // constraint and the value cap read as one relative clause, which
            // trails the zone movement.
            let distinct_value_cap = matches!(
                return_to_battlefield.target.base(),
                ChooseSpec::Object(filter) | ChooseSpec::All(filter)
                    if filter.distinct_mana_values && filter.mana_value.is_some()
            )
            .then(|| target_text.clone());
            let rendered = if let Some(target_text) = distinct_value_cap
                && !destination_first
                && history_clause.is_empty()
            {
                format!(
                    "Return from {from_text} to the battlefield{}{controller_suffix} {target_text}{where_clause}",
                    if return_to_battlefield.tapped {
                        " tapped"
                    } else {
                        ""
                    }
                )
            } else if destination_first {
                let target_text = if let Some((head, qualifier)) =
                    target_text.split_once(" with ")
                {
                    format!("{head} in {from_text} with {qualifier}")
                } else {
                    format!("{target_text} in {from_text}")
                };
                format!(
                    "Return to the battlefield{}{controller_suffix} {target_text}{history_clause}{where_clause}",
                    if return_to_battlefield.tapped {
                        " tapped"
                    } else {
                        ""
                    }
                )
            } else {
                format!(
                    "Return {target_text} from {from_text}{history_clause} to the battlefield{}{controller_suffix}{where_clause}",
                    if return_to_battlefield.tapped {
                        " tapped"
                    } else {
                        ""
                    }
                )
            };
            return append_battlefield_entry_counter_surface(
                rendered,
                &return_to_battlefield.enters_with_counters,
            );
        }
        return append_battlefield_entry_counter_surface(
            format!(
                "Return {} from graveyard to the battlefield{}{where_clause}",
                describe_choose_spec(&return_to_battlefield.target),
                if return_to_battlefield.tapped {
                    " tapped"
                } else {
                    ""
                }
            ),
            &return_to_battlefield.enters_with_counters,
        );
    }
    if let Some(return_all_to_battlefield) =
        effect.downcast_ref::<crate::effects::ReturnAllToBattlefieldEffect>()
    {
        let base = describe_return_all_to_battlefield_effect(return_all_to_battlefield);
        if let Some(attachment) = &return_all_to_battlefield.aura_attachment_filter {
            let base = base.trim_end().trim_end_matches('.');
            return format!(
                "{base}. Only {} can be enchanted this way",
                pluralize_noun_phrase(&attachment.description())
            );
        }
        return base;
    }
    if let Some(draw) = effect.downcast_ref::<crate::effects::DrawCardsEffect>() {
        if let Value::Add(base, extra) = draw.count.unhinted()
            && matches!(base.unhinted(), Value::X)
            && let Value::CommandersCastFromCommandZoneBy(caster) = extra.unhinted()
            && caster == &draw.player
        {
            let pronoun = if draw.player == PlayerFilter::You { "you've" } else { "they've" };
            return format!("{} X cards plus an additional card for each time {pronoun} cast a commander from the command zone this game", player_clause_lead(draw, &draw.player, "draw", "draws"));
        }
        if let Value::TaggedSnapshotCount { tag, filter } = draw.count.unhinted() {
            return format!("{} a card for each {}",
                player_clause_lead(draw, &draw.player, "draw", "draws"), describe_retained_snapshot_count(tag, filter));
        }
        if draw.player == PlayerFilter::You
            && draw
                .count
                .has_surface_hint(ValueSurfaceHint::AdditionalCards)
        {
            if let Some(dynamic) = describe_draw_for_each(draw)
                && let Some(rest) = dynamic
                    .strip_prefix("you draw ")
                    .or_else(|| dynamic.strip_prefix("draw "))
            {
                return format!("Draw {rest}");
            }
            return format!("Draw {}", describe_card_count(&draw.count));
        }
        if let Some(dynamic_for_each) = describe_draw_for_each_turn_history(draw) {
            return dynamic_for_each;
        }
        if value_prefers_where_x(&draw.count)
            && let Some(where_x) = describe_where_x_basis(&draw.count)
        {
            return format!(
                "{} X cards, where X is {where_x}",
                player_clause_lead(draw, &draw.player, "draw", "draws")
            );
        }
        if let Some(dynamic_for_each) = describe_draw_for_each(draw) {
            return dynamic_for_each;
        }
        return format!(
            "{} {}",
            player_clause_lead(draw, &draw.player, "draw", "draws"),
            describe_card_count(&draw.count)
        );
    }
    if let Some(draw) = effect.downcast_ref::<crate::effects::DrawForEachTaggedMatchingEffect>() {
        let player = describe_player_filter(&draw.player);
        let counted = describe_retained_snapshot_count(&draw.tag, &draw.filter);
        return format!(
            "{player} {} a card for each {}",
            player_verb(&player, "draw", "draws"),
            counted
        );
    }
    if let Some(speed) = effect.downcast_ref::<crate::effects::IncreaseSpeedEffect>() {
        return format!(
            "{} speed increases by {}",
            describe_possessive_player_filter(&speed.player),
            describe_value(&speed.amount)
        );
    }
    if let Some(speed) = effect.downcast_ref::<crate::effects::ReduceSpeedEffect>() {
        // "reduce that opponent's speed by 1" (Spikeshell Harrier): the
        // player is the controller of the object targeted earlier.
        let possessive = match &speed.player {
            PlayerFilter::TargetPlayerOrControllerOfTarget => "its controller's".to_string(),
            player => describe_possessive_player_filter(player),
        };
        let reduction = format!(
            "Reduce {possessive} speed by {}",
            describe_value(&speed.amount)
        );
        // "This effect can't reduce their speed below 1." (Spikeshell Harrier)
        return if speed.minimum > 0 {
            format!(
                "{reduction}. This effect can't reduce their speed below {}",
                speed.minimum
            )
        } else {
            reduction
        };
    }
    if let Some(gain) = effect.downcast_ref::<crate::effects::GainLifeEffect>() {
        let player = describe_choose_spec(&gain.player);
        if let Some(multiplier) = counters_removed_this_way_multiplier(&gain.amount)
            && multiplier > 0
        {
            return format!(
                "{} {} {} life for each counter removed this way",
                player,
                player_verb(&player, "gain", "gains"),
                multiplier
            );
        }
        // "You gain 3 life plus an additional 3 life for each additional
        // {1}{G} you paid." (Taste of Paradise)
        if let Value::Add(base, extra) = gain.amount.unhinted()
            && let Value::Fixed(base) = base.unhinted()
            && let Value::Scaled(paid, per) = extra.unhinted()
            && let Value::TimesPaidLabel(reference) = paid.unhinted()
            && reference.kind == crate::cost::OptionalCostKind::Additional
            && let Some(cost) = reference.discriminator.as_deref()
            && cost.starts_with('{')
        {
            return format!(
                "{} {} {base} life plus an additional {per} life for each additional {cost} you paid",
                player,
                player_verb(&player, "gain", "gains"),
            );
        }
        if gain
            .amount
            .has_surface_hint(ValueSurfaceHint::DamageDealt)
            && gain.amount.has_surface_hint(ValueSurfaceHint::EqualTo)
        {
            return format!(
                "{} {} life equal to the damage dealt this way",
                player,
                player_verb(&player, "gain", "gains")
            );
        }
        // "You gain life equal to the life you've lost this turn." (Children
        // of Korlis)
        if matches!(
            gain.amount.unhinted(),
            Value::LifeLostThisTurn(PlayerFilter::You)
        ) && matches!(gain.player, ChooseSpec::SourceController | ChooseSpec::Player(PlayerFilter::You))
        {
            return format!(
                "{} {} life equal to the life you've lost this turn",
                player,
                player_verb(&player, "gain", "gains")
            );
        }
        // "You gain 1 life for each {S} spent to cast this spell." (Search
        // for Glory)
        if let Value::ManaSymbolSpentToCastThisSpell { symbol, reference } = gain.amount.unhinted()
        {
            return format!(
                "{} {} 1 life for each {} spent to cast {}",
                player,
                player_verb(&player, "gain", "gains"),
                describe_mana_symbol(*symbol),
                reference.text()
            );
        }
        if value_has_surface_hint(&gain.amount, ValueSurfaceHint::EqualTo) {
            let amount = gain
                .amount
                .clone()
                .without_surface_hint(ValueSurfaceHint::EqualTo);
            return format!(
                "{} {} life equal to {}",
                player,
                player_verb(&player, "gain", "gains"),
                describe_value(&amount)
            );
        }
        if matches!(
            gain.amount.unhinted(),
            Value::EventValue(EventValueSpec::LifeAmount)
        ) {
            return format!(
                "{} {} life equal to the life lost this way",
                player,
                player_verb(&player, "gain", "gains")
            );
        }
        if gain.amount.has_surface_hint(ValueSurfaceHint::ForEach) {
            let (basis, multiplier) = match gain.amount.unhinted() {
                Value::Add(left, right) if left == right => (left.as_ref(), 2),
                Value::Scaled(value, multiplier) if *multiplier > 0 => {
                    (value.as_ref(), *multiplier)
                }
                basis => (basis, 1),
            };
            if let Some(for_each) = describe_create_for_each_count(basis) {
                return format!(
                    "{} {} {} life for each {for_each}",
                    player,
                    player_verb(&player, "gain", "gains"),
                    multiplier
                );
            }
        }
        if let Value::Add(left, right) = gain.amount.unhinted() {
            let x_offset = match (left.unhinted(), right.unhinted()) {
                (Value::X, Value::Fixed(offset)) | (Value::Fixed(offset), Value::X)
                    if *offset > 0 =>
                {
                    Some(*offset)
                }
                _ => None,
            };
            if let Some(offset) = x_offset {
                return format!(
                    "{} {} X plus {offset} life",
                    player,
                    player_verb(&player, "gain", "gains"),
                );
            }
        }
        if let Some((amount, where_x)) = describe_where_x_offset_value(&gain.amount) {
            return format!(
                "{} {} {amount} life, where X is {where_x}",
                player,
                player_verb(&player, "gain", "gains")
            );
        }
        if value_prefers_where_x(&gain.amount)
            && let Some(where_x) = describe_where_x_basis(&gain.amount)
        {
            return format!(
                "{} {} X life, where X is {where_x}",
                player,
                player_verb(&player, "gain", "gains")
            );
        }
        if let Value::CountersOnSource(counter_type) = gain.amount.unhinted() {
            return format!(
                "{} {} 1 life for each {} counter on this permanent",
                player,
                player_verb(&player, "gain", "gains"),
                describe_counter_type(*counter_type)
            );
        }
        if let Value::Add(left, right) = gain.amount.unhinted()
            && let (Value::CountersOnSource(left_counter), Value::CountersOnSource(right_counter)) =
                (left.as_ref(), right.as_ref())
            && left_counter == right_counter
        {
            return format!(
                "{} {} 2 life for each {} counter on this permanent",
                player,
                player_verb(&player, "gain", "gains"),
                describe_counter_type(*left_counter)
            );
        }
        if let Some((party_filter, multiplier)) = party_size_multiplier(&gain.amount) {
            let party_owner = describe_possessive_player_filter(&party_filter);
            if multiplier <= 1 {
                return format!(
                    "{} {} 1 life for each creature in {} party",
                    player,
                    player_verb(&player, "gain", "gains"),
                    party_owner
                );
            }
            return format!(
                "{} {} {} life for each creature in {} party",
                player,
                player_verb(&player, "gain", "gains"),
                multiplier,
                party_owner
            );
        }
        if let Some((filter, multiplier)) = basic_land_types_multiplier(&gain.amount) {
            let among = describe_basic_land_types_among(filter);
            if multiplier <= 1 {
                return format!(
                    "{} {} 1 life for each {}",
                    player,
                    player_verb(&player, "gain", "gains"),
                    among
                );
            }
            return format!(
                "{} {} {} life for each {}",
                player,
                player_verb(&player, "gain", "gains"),
                multiplier,
                among
            );
        }
        if let Some((spells_filter, multiplier)) = spells_cast_this_turn_multiplier(&gain.amount) {
            let each = describe_spells_cast_this_turn_each(&spells_filter);
            if multiplier <= 1 {
                return format!(
                    "{} {} 1 life for each {}",
                    player,
                    player_verb(&player, "gain", "gains"),
                    each
                );
            }
            return format!(
                "{} {} {} life for each {}",
                player,
                player_verb(&player, "gain", "gains"),
                multiplier,
                each
            );
        }
        if let Value::Count(filter) = gain.amount.unhinted() {
            return format!(
                "{} {} 1 life for each {}",
                player,
                player_verb(&player, "gain", "gains"),
                describe_for_each_count_filter(filter)
            );
        }
        if let Value::Scaled(value, multiplier) = gain.amount.unhinted()
            && let Value::Count(filter) = value.unhinted()
        {
            return format!(
                "{} {} {} life for each {}",
                player,
                player_verb(&player, "gain", "gains"),
                multiplier,
                describe_for_each_count_filter(filter)
            );
        }
        if let Value::Add(left, right) = gain.amount.unhinted()
            && left.unhinted() == right.unhinted()
            && let Value::Count(filter) = left.unhinted()
        {
            return format!(
                "{} {} 2 life for each {}",
                player,
                player_verb(&player, "gain", "gains"),
                describe_for_each_count_filter(filter)
            );
        }
        if let Value::CountScaled(filter, multiplier) = gain.amount.unhinted() {
            return format!(
                "{} {} {} life for each {}",
                player,
                player_verb(&player, "gain", "gains"),
                multiplier,
                describe_for_each_count_filter(filter)
            );
        }
        if matches!(gain.amount.unhinted(), Value::CreaturesDiedThisTurn) {
            return format!(
                "{} {} 1 life for each creature that died this turn",
                player,
                player_verb(&player, "gain", "gains")
            );
        }
        if value_is_source_exiled_mana_value(&gain.amount) {
            return format!(
                "{} {} life equal to its mana value",
                player,
                player_verb(&player, "gain", "gains")
            );
        }
        if let Value::ManaValueOf(spec) = gain.amount.unhinted() {
            return format!(
                "{} {} life equal to {}",
                player,
                player_verb(&player, "gain", "gains"),
                describe_dynamic_counter_basis(spec, "mana value")
            );
        }
        if matches!(
            gain.amount,
            Value::Add(_, _)
                | Value::CountScaled(_, _)
                | Value::TotalPower(_)
                | Value::TotalToughness(_)
                | Value::TotalManaValue(_)
                | Value::GreatestPower(_)
                | Value::GreatestToughness(_)
                | Value::GreatestManaValue(_)
                | Value::LeastPower(_)
                | Value::LeastToughness(_)
                | Value::LeastManaValue(_)
                | Value::SourcePower
                | Value::SourceToughness
                | Value::PowerOf(_)
                | Value::ToughnessOf(_)
                | Value::Speed(_)
                | Value::LifeTotal(_)
                | Value::LifeTotalAsTurnBegan(_)
                | Value::LifeTotalDifference(_)
                | Value::StartingLifeTotal(_)
                | Value::StartingDeckSize(_)
                | Value::HalfLifeTotalRoundedUp(_)
                | Value::HalfLifeTotalRoundedDown(_)
                | Value::HalfStartingLifeTotalRoundedUp(_)
                | Value::HalfStartingLifeTotalRoundedDown(_)
                | Value::LifeGainedThisTurn(_)
                | Value::LifeLostThisTurn(_)
                | Value::DamageDealtToPlayersThisTurn(_)
                | Value::CardsDiscardedThisTurn(_)
                | Value::AttractionsVisitedThisTurn(_)
                | Value::EffectMetric { .. }
                | Value::EffectMetricOffset { .. }
                | Value::PendingEffectMetric { .. }
                | Value::PendingEffectMetricOffset { .. }
        ) {
            return format!(
                "{} {} life equal to {}",
                player,
                player_verb(&player, "gain", "gains"),
                describe_value(&gain.amount)
            );
        }
        return format!(
            "{} {} {}",
            player,
            player_verb(&player, "gain", "gains"),
            describe_life_amount_phrase(&gain.amount)
        );
    }
    if let Some(grant) = effect.downcast_ref::<crate::effects::GrantManaAbilityUntilEotEffect>() {
        let mut cost = describe_cost_list(grant.ability.mana_cost.costs());
        cost = lowercase_first(cost.trim());
        let cost = cost.trim_end_matches('.');
        let mana = grant
            .ability
            .mana_symbols()
            .iter()
            .copied()
            .map(describe_mana_symbol)
            .collect::<Vec<_>>()
            .join("");
        let mana = if mana.is_empty() {
            "{0}".to_string()
        } else {
            mana
        };
        return format!(
            "Until end of turn, any time you could activate a mana ability, you may {cost}. If you do, add {mana}."
        );
    }
    if let Some(pay) = effect.downcast_ref::<crate::effects::PayLifeEffect>() {
        let player = describe_choose_spec(&pay.player);
        if let ChooseSpec::Player(player_filter) = pay.player.base()
            && let Some(amount) =
                describe_half_life_amount_for_same_player(&pay.amount, player_filter)
        {
            return format!(
                "{} {} {amount}",
                player,
                player_verb(&player, "pay", "pays")
            );
        }
        return format!(
            "{} {} {}",
            player,
            player_verb(&player, "pay", "pays"),
            describe_life_amount_phrase(&pay.amount)
        );
    }
    if let Some(lose) = effect.downcast_ref::<crate::effects::LoseLifeEffect>() {
        let player = describe_choose_spec(&lose.player);
        if value_has_surface_hint(&lose.amount, ValueSurfaceHint::EqualTo) {
            let amount = lose
                .amount
                .clone()
                .without_surface_hint(ValueSurfaceHint::EqualTo);
            return format!(
                "{} {} life equal to {}",
                player,
                player_verb(&player, "lose", "loses"),
                describe_value(&amount)
            );
        }
        if lose.amount.has_surface_hint(ValueSurfaceHint::ForEach) {
            let (basis, multiplier) = match lose.amount.unhinted() {
                Value::Scaled(basis, multiplier) if *multiplier > 0 => {
                    (basis.as_ref(), *multiplier)
                }
                Value::Add(left, right) if left == right => (left.as_ref(), 2),
                basis => (basis, 1),
            };
            if let Some(for_each) = describe_create_for_each_count(basis) {
                return format!(
                    "{} {} {} life for each {for_each}",
                    player,
                    player_verb(&player, "lose", "loses"),
                    multiplier
                );
            }
        }
        if let ChooseSpec::Player(player_filter) = &lose.player
            && let Some(amount) =
                describe_half_life_amount_for_same_player(&lose.amount, player_filter)
        {
            return format!(
                "{} {} {amount}",
                player,
                player_verb(&player, "lose", "loses")
            );
        }
        if let Value::CountersOn(spec, Some(counter_type)) = lose.amount.unhinted() {
            return format!(
                "{} {} 1 life for each {} counter on {}",
                player,
                player_verb(&player, "lose", "loses"),
                describe_counter_type(*counter_type),
                describe_choose_spec(spec)
            );
        }
        if value_prefers_where_x(&lose.amount)
            && let Some(where_x) = describe_where_x_basis(&lose.amount)
        {
            return format!(
                "{} {} X life, where X is {where_x}",
                player,
                player_verb(&player, "lose", "loses")
            );
        }
        if let Value::CountersOnSource(counter_type) = lose.amount.unhinted() {
            return format!(
                "{} {} 1 life for each {} counter on this permanent",
                player,
                player_verb(&player, "lose", "loses"),
                describe_counter_type(*counter_type)
            );
        }
        if let Value::Add(left, right) = lose.amount.unhinted()
            && let (Value::CountersOnSource(left_counter), Value::CountersOnSource(right_counter)) =
                (left.as_ref(), right.as_ref())
            && left_counter == right_counter
        {
            return format!(
                "{} {} 2 life for each {} counter on this permanent",
                player,
                player_verb(&player, "lose", "loses"),
                describe_counter_type(*left_counter)
            );
        }
        if let Some((party_filter, multiplier)) = party_size_multiplier(&lose.amount) {
            let party_owner = describe_possessive_player_filter(&party_filter);
            if multiplier <= 1 {
                return format!(
                    "{} {} 1 life for each creature in {} party",
                    player,
                    player_verb(&player, "lose", "loses"),
                    party_owner
                );
            }
            return format!(
                "{} {} {} life for each creature in {} party",
                player,
                player_verb(&player, "lose", "loses"),
                multiplier,
                party_owner
            );
        }
        if let Some((spells_filter, multiplier)) = spells_cast_this_turn_multiplier(&lose.amount) {
            let each = describe_spells_cast_this_turn_each(&spells_filter);
            if multiplier <= 1 {
                return format!(
                    "{} {} 1 life for each {}",
                    player,
                    player_verb(&player, "lose", "loses"),
                    each
                );
            }
            return format!(
                "{} {} {} life for each {}",
                player,
                player_verb(&player, "lose", "loses"),
                multiplier,
                each
            );
        }
        if let Value::Count(filter) = lose.amount.unhinted() {
            return format!(
                "{} {} 1 life for each {}",
                player,
                player_verb(&player, "lose", "loses"),
                describe_for_each_count_filter(filter)
            );
        }
        if let Value::Scaled(value, multiplier) = lose.amount.unhinted()
            && let Value::Count(filter) = value.unhinted()
        {
            return format!(
                "{} {} {} life for each {}",
                player,
                player_verb(&player, "lose", "loses"),
                multiplier,
                describe_for_each_count_filter(filter)
            );
        }
        if let Value::Add(left, right) = lose.amount.unhinted()
            && left.unhinted() == right.unhinted()
            && let Value::Count(filter) = left.unhinted()
        {
            return format!(
                "{} {} 2 life for each {}",
                player,
                player_verb(&player, "lose", "loses"),
                describe_for_each_count_filter(filter)
            );
        }
        if let Value::CountScaled(filter, multiplier) = lose.amount.unhinted() {
            return format!(
                "{} {} {} life for each {}",
                player,
                player_verb(&player, "lose", "loses"),
                multiplier,
                describe_for_each_count_filter(filter)
            );
        }
        if matches!(lose.amount.unhinted(), Value::CreaturesDiedThisTurn) {
            return format!(
                "{} {} 1 life for each creature that died this turn",
                player,
                player_verb(&player, "lose", "loses")
            );
        }
        if matches!(
            lose.amount,
            Value::SourcePower
                | Value::SourceToughness
                | Value::PowerOf(_)
                | Value::ToughnessOf(_)
                | Value::ManaValueOf(_)
                | Value::Speed(_)
                | Value::LifeGainedThisTurn(_)
                | Value::LifeLostThisTurn(_)
                | Value::DamageDealtToPlayersThisTurn(_)
        ) {
            return format!(
                "{} {} life equal to {}",
                player,
                player_verb(&player, "lose", "loses"),
                describe_value(&lose.amount)
            );
        }
        return format!(
            "{} {} {}",
            player,
            player_verb(&player, "lose", "loses"),
            describe_life_amount_phrase(&lose.amount)
        );
    }
    if let Some(discard) = effect.downcast_ref::<crate::effects::DiscardEffect>() {
        let lead = player_clause_lead(discard, &discard.player, "discard", "discards");
        let random_suffix = if discard.random { " at random" } else { "" };
        if discard_count_covers_entire_hand(discard) {
            let possessive = if discard.player == PlayerFilter::You {
                "your"
            } else {
                "their"
            };
            return format!(
                "{} all the cards in {possessive} hand",
                lead
            );
        }
        // "discards a third of the cards in their hand, rounded up" (Pox).
        if !discard.any_number
            && discard.card_filter.is_none()
            && let Some(fraction) = describe_player_quantity_unit_fraction(&discard.count)
            && fraction.contains(" hand,")
        {
            return format!(
                "{} {fraction}{random_suffix}",
                lead
            );
        }
        // "that player discards cards equal to the damage" (Jagged Poppet).
        if !discard.any_number
            && discard.card_filter.is_none()
            && discard.count.has_surface_hint(ValueSurfaceHint::EqualTo)
            && matches!(
                discard.count.unhinted(),
                Value::EventValue(EventValueSpec::Amount)
            )
        {
            return format!(
                "{} cards equal to the damage{random_suffix}",
                lead
            );
        }
        if !discard.any_number
            && discard.count.has_surface_hint(ValueSurfaceHint::ForEach)
            && let Some(for_each) = describe_create_for_each_count(&discard.count)
        {
            return format!(
                "{} a card for each {for_each}{random_suffix}",
                lead
            );
        }
        if !discard.any_number
            && additional_cost_color_discard_surface(
                &discard.count,
                discard.card_filter.as_ref(),
            )
            .is_none()
            && !matches!(
                (&discard.count, discard.card_filter.as_ref()),
                (Value::Count(count_filter), Some(card_filter)) if count_filter == card_filter
            )
            && let Some(where_x) = describe_where_x_basis(&discard.count)
        {
            return format!(
                "{} X cards{random_suffix}, where X is {where_x}",
                lead
            );
        }
        let discard_count = discard_sequence_count(discard);
        return format!(
            "{} {}{}",
            lead,
            discard_count,
            random_suffix
        );
    }
    if let Some(discard_hand) = effect.downcast_ref::<crate::effects::DiscardHandEffect>() {
        let lead = player_clause_lead(discard_hand, &discard_hand.player, "discard", "discards");
        let hand = if discard_hand.player == PlayerFilter::You {
            "your hand"
        } else {
            "their hand"
        };
        return format!(
            "{} {}",
            lead,
            hand
        );
    }
    if let Some(add_mana) = effect.downcast_ref::<crate::effects::AddManaEffect>() {
        let mana = describe_add_mana_symbols(add_mana);
        if matches!(add_mana.player, PlayerFilter::ChosenPlayer) {
            return format!(
                "A player of your choice adds {}",
                if mana.is_empty() { "{0}" } else { &mana }
            );
        }
        if !matches!(add_mana.player, PlayerFilter::You) {
            let player = describe_player_filter(&add_mana.player);
            return format!(
                "{} {} {}",
                player,
                player_verb(&player, "add", "adds"),
                if mana.is_empty() { "{0}" } else { &mana }
            );
        }
        return format!(
            "{} {}{}",
            crate::compiled_text::normalize_common::your_mana_lead(),
            if mana.is_empty() { "{0}" } else { &mana },
            describe_add_mana_destination_suffix(&add_mana.player)
        );
    }
    if let Some(add_colorless) = effect.downcast_ref::<crate::effects::AddColorlessManaEffect>() {
        return format!(
            "Add {} colorless mana{}",
            describe_value(&add_colorless.amount),
            describe_add_mana_destination_suffix(&add_colorless.player)
        );
    }
    if let Some(add_scaled) = effect.downcast_ref::<crate::effects::AddScaledManaEffect>() {
        // "that player adds {C} for each counter on it" (Cheering Crowd):
        // another player's scaled mana reads in subject form, not as a
        // trailing "to that player's mana pool".
        if !matches!(add_scaled.player, PlayerFilter::You) {
            let mut own = add_scaled.clone();
            own.player = PlayerFilter::You;
            let own_text = describe_effect(&Effect::new(own));
            if let Some(rest) = own_text.strip_prefix("Add ") {
                let player = describe_player_filter(&add_scaled.player);
                return format!(
                    "{} {} {rest}",
                    capitalize_first(&player),
                    player_verb(&player, "add", "adds")
                );
            }
        }
        let mana = add_scaled
            .mana
            .iter()
            .copied()
            .map(describe_mana_symbol)
            .collect::<Vec<_>>()
            .join("");
        let mana_text = if mana.is_empty() { "{0}" } else { &mana };
        let amount = add_scaled.amount.unhinted();
        if add_scaled
            .amount
            .has_surface_hint(ValueSurfaceHint::CountersRemovedThisWay)
            && matches!(add_scaled.amount.unhinted(), Value::X)
        {
            return format!(
                "Add {mana_text} for each counter removed this way{}",
                describe_add_mana_destination_suffix(&add_scaled.player)
            );
        }
        // "Add {W} for each storage counter removed this way": a typed
        // removed-counter outcome count authored per counter (storage lands,
        // mana batteries) keeps its per-counter surface instead of "that much".
        if add_scaled
            .amount
            .has_surface_hint(ValueSurfaceHint::CountersRemovedThisWay)
            && let Value::PriorEffectMetric { query, .. } | Value::PendingPriorEffectMetric(query) =
                amount
            && query.action == Some(ironsmith_core::PriorEffectAction::Removed)
            && query.metric == ironsmith_core::EffectMetric::Count
            && query.filter.is_none()
            && query.player.is_none()
        {
            let counter = match query.counter_type {
                Some(counter_type) => format!("{} counter", describe_counter_type(counter_type)),
                None => "counter".to_string(),
            };
            return format!(
                "Add {mana_text} for each {counter} removed this way{}",
                describe_add_mana_destination_suffix(&add_scaled.player)
            );
        }
        if let Some(phrase) = describe_for_each_effect_metric(&add_scaled.amount) {
            return format!(
                "Add {mana_text} for each {phrase}{}",
                describe_add_mana_destination_suffix(&add_scaled.player)
            );
        }
        if let Value::Count(filter) = amount {
            let mut display_filter = filter.clone();
            if display_filter.card_types == [CardType::Creature]
                && !display_filter.subtypes.is_empty()
            {
                display_filter.card_types.clear();
            }
            let has_tagged_shared_subtype = filter.tagged_constraints.iter().any(|constraint| {
                matches!(constraint.tag.as_str(), "__it__" | "triggering")
                    && constraint.relation
                        == crate::filter::TaggedOpbjectRelation::SharesSubtypeWithTagged
            });
            if has_tagged_shared_subtype {
                // The counted set is plural, so its relative clause agrees
                // ("creatures you control that share a creature type").
                let mut plural_filter = filter.clone();
                plural_filter.set_plural_object_noun_surface(true);
                let count_subject =
                    pluralize_noun_phrase(&describe_for_each_count_filter(&plural_filter));
                return format!(
                    "Add an amount of {} equal to the number of {}{}",
                    mana_text,
                    count_subject,
                    describe_add_mana_destination_suffix(&add_scaled.player)
                );
            }
            return format!(
                "Add {} for each {}{}",
                mana_text,
                describe_for_each_count_filter(&display_filter),
                describe_add_mana_destination_suffix(&add_scaled.player)
            );
        }
        if let Value::CountersOnSource(counter_type) = amount {
            return format!(
                "Add {} for each {} counter on this source{}",
                mana_text,
                describe_counter_type(*counter_type),
                describe_add_mana_destination_suffix(&add_scaled.player)
            );
        }
        if let Value::CountersOn(spec, Some(counter_type)) = amount {
            return format!(
                "Add {} for each {} counter on {}{}",
                mana_text,
                describe_counter_type(*counter_type),
                describe_choose_spec(spec),
                describe_add_mana_destination_suffix(&add_scaled.player)
            );
        }
        // "add an amount of {G} equal to the number of counters on her"
        // (Jadzia Dax): only the authored "for each" wording carries the
        // ForEach surface hint.
        if let Value::CountersOn(spec, None) = amount
            && !add_scaled.amount.has_surface_hint(ValueSurfaceHint::ForEach)
        {
            return format!(
                "Add an amount of {} equal to the number of counters on {}{}",
                mana_text,
                describe_choose_spec(spec),
                describe_add_mana_destination_suffix(&add_scaled.player)
            );
        }
        if let Value::CountersOn(spec, None) = amount {
            return format!(
                "Add {} for each counter on {}{}",
                mana_text,
                describe_choose_spec(spec),
                describe_add_mana_destination_suffix(&add_scaled.player)
            );
        }
        if let Some((party_filter, multiplier)) = party_size_multiplier(amount) {
            let party_owner = describe_possessive_player_filter(&party_filter);
            if multiplier <= 1 {
                return format!(
                    "Add {} for each creature in {} party{}",
                    mana_text,
                    party_owner,
                    describe_add_mana_destination_suffix(&add_scaled.player)
                );
            }
            return format!(
                "Add {} {} times for each creature in {} party{}",
                mana_text,
                multiplier,
                party_owner,
                describe_add_mana_destination_suffix(&add_scaled.player)
            );
        }
        if let Value::Devotion { player, color } = amount {
            let color_name = color.name().to_string();
            return format!(
                "Add an amount of {} equal to {} devotion to {}",
                mana_text,
                describe_possessive_player_filter(player),
                color_name
            );
        }
        if let Value::LifeLostThisTurn(player) = amount {
            let life_text = match player {
                PlayerFilter::You => "for each 1 life you have lost this turn".to_string(),
                PlayerFilter::Opponent => {
                    "for each 1 life your opponents have lost this turn".to_string()
                }
                _ => format!(
                    "for each 1 life {} lost this turn",
                    describe_player_filter(player)
                ),
            };
            return format!(
                "Add {} {}{}",
                mana_text,
                life_text,
                describe_add_mana_destination_suffix(&add_scaled.player)
            );
        }
        if let Value::MaxCardsDrawnThisTurn(player) = amount {
            let drawn_text = match player {
                PlayerFilter::You => "for each card you've drawn this turn".to_string(),
                PlayerFilter::Opponent => {
                    "for each card the opponent who drew the most cards has drawn this turn"
                        .to_string()
                }
                _ => format!("equal to {}", describe_value(amount)),
            };
            return format!(
                "Add {} {}{}",
                mana_text,
                drawn_text,
                describe_add_mana_destination_suffix(&add_scaled.player)
            );
        }
        if let Value::PowerOf(spec) = amount {
            return format!(
                "Add an amount of {} equal to the power of {}{}",
                mana_text,
                describe_choose_spec(spec),
                describe_add_mana_destination_suffix(&add_scaled.player)
            );
        }
        if let Value::ManaValueOf(spec) = amount {
            let amount_text = if add_scaled.amount.surface_hints().iter().any(|hint| {
                matches!(hint, ValueSurfaceHint::SacrificedObject(_))
            }) {
                describe_value(&add_scaled.amount)
            } else {
                let described = describe_choose_spec(spec);
                if described == "it" {
                    "its mana value".to_string()
                } else {
                    format!("the mana value of {described}")
                }
            };
            return format!(
                "Add an amount of {} equal to {}{}",
                mana_text,
                amount_text,
                describe_add_mana_destination_suffix(&add_scaled.player)
            );
        }
        if is_effect_count_reference(amount, None)
            || add_scaled.amount.has_surface_hint(ValueSurfaceHint::ThatMany)
        {
            return format!(
                "Add that much {}{}",
                mana_text,
                describe_add_mana_destination_suffix(&add_scaled.player)
            );
        }
        // "add twice that much {G}" (Fangorn, Tree Shepherd)
        if let Value::Scaled(inner, 2) = amount
            && (is_effect_count_reference(inner, None)
                || matches!(inner.as_ref(), Value::EventValue(EventValueSpec::LifeAmount)))
        {
            return format!(
                "Add twice that much {}{}",
                mana_text,
                describe_add_mana_destination_suffix(&add_scaled.player)
            );
        }
        if matches!(
            amount,
            Value::EventValue(EventValueSpec::LifeAmount)
        ) {
            return format!(
                "Add that much {}{}",
                mana_text,
                describe_add_mana_destination_suffix(&add_scaled.player)
            );
        }
        if let Some(offset) = effect_count_reference_offset(amount, None) {
            let amount_text = if offset == 0 {
                "that much".to_string()
            } else if offset > 0 {
                format!("that much plus {}", offset)
            } else {
                format!("that much minus {}", -offset)
            };
            return format!(
                "Add {} {}{}",
                amount_text,
                mana_text,
                describe_add_mana_destination_suffix(&add_scaled.player)
            );
        }
        if let Value::EventValueOffset(EventValueSpec::LifeAmount, offset) = amount {
            let amount_text = if *offset == 0 {
                "that much".to_string()
            } else if *offset > 0 {
                format!("that much plus {}", offset)
            } else {
                format!("that much minus {}", -offset)
            };
            return format!(
                "Add {} {}{}",
                amount_text,
                mana_text,
                describe_add_mana_destination_suffix(&add_scaled.player)
            );
        }
        // "Add {C} for each {S} spent to cast this spell." (Tundra
        // Fumarole): snow mana is printed as the {S} symbol.
        if let Value::ManaFromSourceSpentToCastThisSpell {
            source_filter,
            include_source_noun: false,
            reference,
        } = amount
            && source_filter.description() == "snow permanent"
        {
            return format!(
                "Add {} for each {{S}} spent to {} {}{}",
                mana_text,
                reference.payment_verb(),
                reference.text(),
                describe_add_mana_destination_suffix(&add_scaled.player)
            );
        }
        return format!(
            "Add an amount of {} equal to {}{}",
            mana_text,
            describe_value(amount),
            describe_add_mana_destination_suffix(&add_scaled.player)
        );
    }
    if let Some(mill) = effect.downcast_ref::<crate::effects::MillEffect>() {
        // "mill three cards for each time it was kicked" (Urborg Lhurgoyf).
        if mill.player == PlayerFilter::You
            && let Value::Scaled(inner, multiplier) = mill.count.unhinted()
            && matches!(inner.as_ref(), Value::KickCount)
            && *multiplier > 1
        {
            let count = small_number_word(*multiplier as u32)
                .unwrap_or_else(|| multiplier.to_string());
            return format!("Mill {count} cards for each time it was kicked");
        }
        if mill.player == PlayerFilter::You {
            if mill.count == Value::X {
                return "Mill X cards".to_string();
            }
            if value_prefers_where_x(&mill.count)
                && let Some(where_x) =
                    describe_mill_where_x_basis_for_player(&mill.count, &mill.player)
            {
                return format!("Mill X cards, where X is {where_x}");
            }
            let count_text = describe_mill_count_for_player(&mill.count, &mill.player);
            if let Some(rest) = count_text.strip_prefix("the number of ") {
                let basis = singularize_for_each_basis(rest.strip_suffix(" cards").unwrap_or(rest));
                return format!("Mill a card for each {basis}");
            }
            return format!("Mill {count_text}");
        }
        let player = describe_player_filter(&mill.player);
        // "that player mills a card for each 1 damage dealt to them" (Anowon,
        // the Ruin Thief).
        if mill.count.has_surface_hint(ironsmith_core::ValueSurfaceHint::ForEachOneDamage)
            && matches!(mill.count.unhinted(), Value::EventValue(EventValueSpec::Amount))
        {
            return format!(
                "{} {} a card for each 1 damage dealt to them",
                player,
                player_verb(&player, "mill", "mills")
            );
        }
        if mill.count == Value::X {
            return format!(
                "{} {} X cards",
                player,
                player_verb(&player, "mill", "mills")
            );
        }
        if value_prefers_where_x(&mill.count)
            && let Some(where_x) =
                describe_mill_where_x_basis_for_player(&mill.count, &mill.player)
        {
            return format!(
                "{} {} X cards, where X is {where_x}",
                player,
                player_verb(&player, "mill", "mills")
            );
        }
        let count_text = describe_mill_count_for_player(&mill.count, &mill.player);
        if let Some(rest) = count_text.strip_prefix("the number of ") {
            let basis = singularize_for_each_basis(rest.strip_suffix(" cards").unwrap_or(rest));
            return format!(
                "{} {} a card for each {}",
                player,
                player_verb(&player, "mill", "mills"),
                basis
            );
        }
        return format!(
            "{} {} {}",
            player,
            player_verb(&player, "mill", "mills"),
            count_text
        );
    }
    if let Some(tap) = effect.downcast_ref::<crate::effects::TapEffect>() {
        if let Some(name) = &tap.named_payment {
            let mut ordinary = tap.clone(); ordinary.named_payment = None;
            return format!("{} as payment named \"{name}\"", describe_effect(&Effect::new(ordinary)));
        }
        if let Some(text) = describe_dynamic_count_tap(tap) {
            if let Some(actor) = &tap.actor {
                let player = describe_player_filter(actor);
                return format!("{} {} {}", player, player_verb(&player, "tap", "taps"), text.strip_prefix("Tap ").unwrap_or(&text));
            }
            return text;
        }
        // "Tap each creature dealt damage this way" (Aurelia's Fury).
        if tap.actor.is_none()
            && let ChooseSpec::All(filter) = &tap.target
            && let [card_type] = filter.card_types.as_slice()
            && let Some(action) = describe_tagged_this_way_action(filter)
        {
            let mut rest = filter.clone();
            rest.tagged_constraints.clear();
            rest.zone = None;
            let noun = if rest == ObjectFilter::default().with_type(*card_type) {
                describe_card_type_word_local(*card_type).to_string()
            } else {
                strip_leading_article(&rest.description()).to_string()
            };
            return format!("Tap each {noun} {action} this way");
        }
        let where_clause = choose_spec_dynamic_count_value_where_clause(&tap.target)
            .or_else(|| choose_spec_filter_where_x_clause(&tap.target))
            .unwrap_or_default();
        if let Some(actor) = &tap.actor {
            let player = describe_player_filter(actor);
            return format!("{} {} {}{where_clause}", player, player_verb(&player, "tap", "taps"), describe_choose_spec(&tap.target));
        }
        return format!("Tap {}{where_clause}", describe_choose_spec(&tap.target));
    }
    if let Some(untap) = effect.downcast_ref::<crate::effects::UntapEffect>() {
        let where_clause = choose_spec_dynamic_count_value_where_clause(&untap.target)
            .or_else(|| choose_spec_filter_where_x_clause(&untap.target))
            .unwrap_or_default();
        let target = match untap.target.base() {
            ChooseSpec::Object(filter) | ChooseSpec::All(filter)
                if filter.has_plural_pronoun_reference_surface() =>
            {
                "them".to_string()
            }
            // "Untap those permanents" (Scrambleverse): a plural demonstrative
            // back-reference to a set established earlier in the program.
            ChooseSpec::All(filter)
                if filter.has_plural_object_noun_surface()
                    && filter.demonstrative_antecedent_surface().is_some_and(|surface| {
                        matches!(
                            surface,
                            ironsmith_core::DemonstrativeAntecedentSurface::Permanent
                                | ironsmith_core::DemonstrativeAntecedentSurface::Creature
                                | ironsmith_core::DemonstrativeAntecedentSurface::Artifact
                                | ironsmith_core::DemonstrativeAntecedentSurface::Land
                        )
                    }) =>
            {
                let surface = filter
                    .demonstrative_antecedent_surface()
                    .expect("checked by the guard");
                format!("those {}s", surface.phrase().trim_start_matches("that "))
            }
            _ => describe_choose_spec(&untap.target),
        };
        if let Some(actor) = &untap.actor {
            let player = describe_player_filter(actor);
            return format!("{} {} {target}{where_clause}", player, player_verb(&player, "untap", "untaps"));
        }
        return format!("Untap {target}{where_clause}");
    }
    if let Some(phase_out) = effect.downcast_ref::<crate::effects::PhaseOutEffect>() {
        if let ChooseSpec::All(filter) = phase_out.spec.base()
            && filter
                .static_abilities
                .contains(&crate::static_abilities::StaticAbilityId::Phasing)
        {
            let mut without_phasing = filter.clone();
            without_phasing
                .static_abilities
                .retain(|ability| *ability != crate::static_abilities::StaticAbilityId::Phasing);
            let desc = describe_choose_spec(&ChooseSpec::All(without_phasing));
            return format!("{} with phasing phase out", capitalize_first(&desc));
        }
        let target = describe_choose_spec(&phase_out.spec);
        if let crate::effects::PhaseOutDuration::UntilVisitRollAtMost(max_result) = phase_out.duration {
            let subject = match phase_out.spec.base() {
                ChooseSpec::Tagged(_) => "That creature".to_string(),
                _ => capitalize_first(&target),
            };
            return format!(
                "{subject} phases out until you roll a {max_result} or less while rolling to visit your Attractions"
            );
        }
        if phase_out.duration==crate::effects::PhaseOutDuration::UntilEndOfTurn {
            let verb=if matches!(phase_out.spec.base(),ChooseSpec::All(_)){"phase"}else{"phases"};
            return format!("{} {verb} out until end of turn",capitalize_first(&target));
        }
        if let crate::effects::PhaseOutDuration::UntilControllerCastsNthSpellInTurn(nth) = phase_out.duration {
            let ordinal = ironsmith_core::ordinal_word(nth).unwrap_or_else(|| format!("{nth}th"));
            let verb = if matches!(phase_out.spec.base(), ChooseSpec::All(_)) { "phase" } else { "phases" };
            return format!("{} {verb} out until you cast your {ordinal} spell in a turn", capitalize_first(&target));
        }
        if phase_out.duration.is_until_source_leaves() {
            let source = phase_out
                .source_surface
                .as_ref()
                .map(crate::target::SourceReferenceSurface::display_text)
                .unwrap_or_else(|| "this permanent".to_string());
            if phase_out.duration == crate::effects::PhaseOutDuration::UntilSourceUntapsOrLeaves {
                return format!("{target} phases out. It can't phase in for as long as {source} remains tapped. When {source} becomes untapped or leaves the battlefield, that permanent phases in");
            }
            if phase_out.duration == crate::effects::PhaseOutDuration::UntilSourceLeavesThenTapped {
                return format!("Phase out {target} until {source} leaves the battlefield. Tap that creature as it phases in this way");
            }
            return format!("Phase out {target} until {source} leaves the battlefield");
        }
        if matches!(phase_out.spec.base(), ChooseSpec::All(_)) {
            return format!("{} phase out", capitalize_first(&target));
        }
        if target == "equipped creature" {
            return "Equipped creature phases out".to_string();
        }
        // "Any number of target creatures you control phase out." (No More,
        // Clever Concealment): an open-ended target set is the subject of the
        // plural verb, like an `All` set above.
        if phase_out.spec.is_target() && phase_out.spec.count().is_any_number() {
            return format!("{} phase out", capitalize_first(&target));
        }
        return format!("Phase out {target}");
    }
    if let Some(phase_in) = effect.downcast_ref::<crate::effects::PhaseInEffect>() {
        if let Some(out) = &phase_in.simultaneous_phase_out {
            let incoming = describe_choose_spec(&phase_in.spec);
            let outgoing = describe_choose_spec(&ChooseSpec::all(out.clone()));
            let incoming = incoming.strip_prefix("all ").unwrap_or(&incoming);
            return format!("Simultaneously, all phased-out {incoming} phase in and {outgoing} phase out");
        }
        if matches!(phase_in.spec.base(), ChooseSpec::All(_)) {
            let desc = describe_choose_spec(&phase_in.spec);
            let base = desc.strip_prefix("all ").unwrap_or(desc.as_str());
            return format!("Phase in all phased-out {base}");
        }
        return format!("Phase in {}", describe_choose_spec(&phase_in.spec));
    }
    if let Some(attach) = effect.downcast_ref::<crate::effects::AttachToEffect>() {
        return format!(
            "Attach {} to {}",
            crate::compiled_text::source_bound_reference("this source"),
            describe_choose_spec(&attach.target)
        );
    }
    if let Some(reconfigure) = effect.downcast_ref::<crate::effects::ReconfigureEffect>() {
        if matches!(reconfigure.target.base(), ChooseSpec::Source) {
            return "Unattach this source".to_string();
        }
        return format!(
            "Attach {} to {}",
            crate::compiled_text::source_bound_reference("this source"),
            describe_choose_spec(&reconfigure.target)
        );
    }
    if let Some(attach) = effect.downcast_ref::<crate::effects::AttachObjectsEffect>() {
        let triggering_tag = TagKey::from("triggering");
        if choose_spec_references_exact_tag(&attach.objects, &triggering_tag)
            && matches!(&attach.target, ChooseSpec::Tagged(tag) if tag.as_str().starts_with("created_"))
        {
            return "Attach it to the token".to_string();
        }
        if attach.objects == ChooseSpec::Source
            && matches!(&attach.target, ChooseSpec::Tagged(tag) if tag.as_str().starts_with("amassed_"))
        {
            return format!("Attach {} to the amassed Army", crate::compiled_text::source_bound_reference("this source"));
        }
        let target = describe_choose_spec(&attach.target);
        let target = if attach.individual_targets {
            pluralize_noun_phrase(&target)
        } else if attach.target.is_target() {
            target
        } else {
            target
                .strip_suffix(" of your choice")
                .unwrap_or(&target)
                .to_string()
        };
        let objects = if attach.objects == ChooseSpec::Source {
            crate::compiled_text::source_bound_this_src()
        } else {
            describe_attach_objects_spec(&attach.objects)
        };
        return format!("Attach {objects} to {target}");
    }
    if let Some(unattach) = effect.downcast_ref::<crate::effects::UnattachObjectsEffect>() {
        if let Some(text) = describe_unattach_all_equipment_from_tagged(&unattach.objects) {
            return text;
        }
        return format!("Unattach {}", describe_choose_spec(&unattach.objects));
    }
    if let Some(sacrifice) = sacrifice_view(effect) {
        return describe_sacrifice_effect(sacrifice);
    }
    if let Some(sacrifice_target) = effect.downcast_ref::<crate::effects::SacrificeTargetEffect>() {
        if let ChooseSpec::Object(filter) = sacrifice_target.target.unhinted() {
            if filter_is_exactly_one_tagged_object(filter) {
                // "enchanted permanent's controller sacrifices it" (Reality
                // Acid): the named sacrificer is that same object's controller.
                if let Some(PlayerFilter::ControllerOf(crate::filter::ObjectRef::Tagged(tag))) =
                    sacrifice_target.player.as_ref()
                    && filter
                        .tagged_constraints
                        .first()
                        .is_some_and(|constraint| constraint.tag == *tag)
                {
                    // "that creature's controller sacrifices it" (Animate
                    // Dead): the authored possessive antecedent rides on the
                    // target's source-reference hint.
                    let authored = match sacrifice_target.target.source_reference_surface() {
                        Some(crate::target::SourceReferenceSurface::ThisPermanentType(noun))
                            if noun.starts_with("that ") =>
                        {
                            Some(format!("{}'s controller", capitalize_first(noun)))
                        }
                        _ => None,
                    };
                    let subject = match tag.as_str() {
                        "enchanted" => format!(
                            "{}'s controller",
                            capitalize_first(&ironsmith_core::filter_model::enchanted_object_reference("permanent"))
                        ),
                        "equipped" => "Equipped creature's controller".to_string(),
                        _ => authored.unwrap_or_else(|| "Its controller".to_string()),
                    };
                    return format!("{subject} sacrifices it");
                }
                if filter.has_plural_pronoun_reference_surface() {
                    return "Sacrifice them".to_string();
                }
                if filter.has_plural_object_noun_surface() && filter.token {
                    return "Sacrifice those tokens".to_string();
                }
                return "Sacrifice it".to_string();
            }
            // "enchanted creature's controller sacrifices it" (Parasitic
            // Implant): the host's controller, not you, makes the sacrifice.
            if let Some(PlayerFilter::ControllerOf(crate::filter::ObjectRef::Tagged(tag))) =
                sacrifice_target.player.as_ref()
                && let [constraint] = filter.tagged_constraints.as_slice()
                && constraint.tag == *tag
                && matches!(tag.as_str(), "enchanted" | "equipped")
            {
                let noun = match filter.card_types.as_slice() {
                    [CardType::Creature] => "creature",
                    [CardType::Artifact] => "artifact",
                    [CardType::Land] => "land",
                    _ => "permanent",
                };
                return format!(
                    "{} {noun}'s controller sacrifices it",
                    capitalize_first(tag.as_str())
                );
            }
            let mut chosen_creature = filter.clone();
            let chosen_constraints = chosen_creature
                .tagged_constraints
                .iter()
                .filter(|constraint| {
                    constraint.tag.as_str() == ironsmith_core::CHOSEN_OBJECTS_TAG
                        && constraint.relation
                            == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                })
                .count();
            chosen_creature.tagged_constraints.retain(|constraint| {
                constraint.tag.as_str() != ironsmith_core::CHOSEN_OBJECTS_TAG
                    || constraint.relation
                        != crate::filter::TaggedOpbjectRelation::IsTaggedObject
            });
            chosen_creature.union_surface = Default::default();
            if chosen_constraints == 1
                && chosen_creature
                    == ObjectFilter::creature().in_zone(crate::zone::Zone::Battlefield)
            {
                return "Sacrifice the chosen creature".to_string();
            }
        }
        if sacrifice_target.target.is_target()
            && sacrifice_target.target.count().is_single()
            && matches!(
                sacrifice_target.target.base(),
                ChooseSpec::Object(filter) if filter.controller.is_none()
            )
        {
            return format!(
                "{}'s controller sacrifices it",
                capitalize_first(&describe_choose_spec(&sacrifice_target.target))
            );
        }
        return format!(
            "Sacrifice {}",
            describe_choose_spec(&sacrifice_target.target)
        );
    }
    if let Some(return_to_hand) = effect.downcast_ref::<crate::effects::ReturnToHandEffect>() {
        // "Return up to X cards from among cards exiled with this artifact
        // to their owners' hands, where X is the result" (Bag of Devouring):
        // the pool is the source's linked exile.
        if let ChooseSpec::WithCountValue(inner, count, value) = return_to_hand.spec.unhinted()
            && matches!(inner.base(), ChooseSpec::Tagged(tag) if tag.as_str() == crate::tag::SOURCE_EXILED_TAG)
            && count.dynamic_x
        {
            let up_to = if count.up_to_x { "up to " } else { "" };
            let where_x = describe_where_x_basis(value)
                .map(|basis| format!(", where X is {basis}"))
                .unwrap_or_default();
            return format!(
                "Return {up_to}X cards from among cards exiled with this permanent to their owners' hands{where_x}"
            );
        }
        if is_target_nonland_permanent_or_suspended_card(&return_to_hand.spec)
            && return_to_hand.destination_player_surface.is_none()
            && return_to_hand.actor_surface.is_none()
            && return_to_hand.exiled_with_source_surface.is_none()
        {
            return "Return target nonland permanent or suspended card to its owner's hand"
                .to_string();
        }
        if let Some(actor) = &return_to_hand.actor_surface {
            let mut canonical_return = return_to_hand.clone();
            canonical_return.actor_surface = None;
            let action = lowercase_first(&describe_effect(&Effect::new(canonical_return)));
            let subject = if matches!(
                return_to_hand.spec.base(),
                ChooseSpec::Object(filter)
                    if filter.has_iterated_actor_pronoun_surface()
            )
            {
                "they".to_string()
            } else {
                describe_player_filter(actor)
            };
            let action = if matches!(subject.as_str(), "you" | "they") {
                normalize_you_verb_phrase(&action)
            } else {
                normalize_third_person_verb_phrase(&action)
            };
            return format!("{} {action}", capitalize_first(&subject));
        }
        if let Some(surface) = &return_to_hand.exiled_with_source_surface {
            return describe_exiled_with_source_move(
                surface,
                Zone::Hand,
                return_to_hand.destination_player_surface.as_ref(),
                None,
                false,
                None,
            );
        }
        let contextual_hand = return_to_hand
            .destination_player_surface
            .as_ref()
            .map(|player| format!("{} hand", describe_possessive_player_filter(player)));
        if let ChooseSpec::All(filter) = return_to_hand.spec.base()
            && has_vote_winners_tag(filter)
        {
            let destination = contextual_hand.as_deref()
                .unwrap_or_else(|| owner_hand_phrase_for_spec(&return_to_hand.spec));
            return format!(
                "Return each card with the most votes or tied for most votes to {destination}"
            );
        }
        if let ChooseSpec::Target(inner) = &return_to_hand.spec
            && let ChooseSpec::Object(filter) = inner.as_ref()
            && filter.zone == Some(Zone::Exile)
            && filter.owner == Some(PlayerFilter::You)
            && filter.alternative_cast == Some(crate::filter::AlternativeCastKind::Flashback)
        {
            return "Return target exiled card with flashback you own to your hand".to_string();
        }
        if let ChooseSpec::All(filter) = &return_to_hand.spec {
            if let Some(text) = source_and_source_exiled_return_text(filter) {
                return text;
            }
            if is_source_exiled_cards_filter(filter) {
                return "Return the exiled cards to their owners' hands".to_string();
            }
        }
        if let ChooseSpec::Object(filter) = &return_to_hand.spec
            && let Some(text) = source_and_source_exiled_return_text(filter)
        {
            return text;
        }
        if let Some(owner) = graveyard_owner_from_spec(&return_to_hand.spec) {
            let target_text = describe_choose_spec_without_graveyard_zone(&return_to_hand.spec);
            let from_text = match &owner {
                Some(owner) => format!(
                    "{} graveyard",
                    describe_possessive_graveyard_owner_filter(owner)
                ),
                None => "a graveyard".to_string(),
            };
            let to_text = contextual_hand.clone().unwrap_or_else(|| match &owner {
                Some(owner) => format!("{} hand", describe_possessive_player_filter(owner)),
                None => owner_hand_phrase_for_spec(&return_to_hand.spec).to_string(),
            });
            if let ChooseSpec::All(filter) | ChooseSpec::Object(filter) =
                return_to_hand.spec.base()
            {
                let history_clause =
                    graveyard_entry_history_clause_for_spec(&return_to_hand.spec);
                if filter.has_return_destination_first_surface() {
                    // "Return to your hand all cards in your graveyard that
                    // you cycled or discarded this turn" (Shadow of the
                    // Grave): the cycle/discard history follows the zone as a
                    // relative clause.
                    if let ChooseSpec::All(filter) = &return_to_hand.spec
                        && let Some(actor) = &filter.discarded_or_cycled_this_turn_by
                    {
                        let mut objects = filter.clone();
                        objects.discarded_or_cycled_this_turn_by = None;
                        let target_text =
                            describe_choose_spec_without_graveyard_zone(&ChooseSpec::All(objects));
                        return format!(
                            "Return to {to_text} {target_text} in {from_text}{history_clause} that {} cycled or discarded this turn",
                            describe_player_filter(actor)
                        );
                    }
                    return format!(
                        "Return to {to_text} {target_text} in {from_text}{}",
                        history_clause
                    );
                }
                if !history_clause.is_empty() {
                    return format!(
                        "Return {target_text} from {from_text}{history_clause} to {to_text}"
                    );
                }
            }
            if owner.is_none() && return_spans_every_graveyard() {
                return format!("Return {target_text} in graveyards to {to_text}");
            }
            return format!("Return {target_text} from {from_text} to {to_text}");
        }
        if contextual_hand.is_none() && is_you_owned_battlefield_object_spec(&return_to_hand.spec) {
            return format!(
                "Return {} to your hand",
                describe_choose_spec(&return_to_hand.spec)
            );
        }
        if let Some(exception_text) = describe_return_to_hand_excluded_subtypes(return_to_hand) {
            return format!("Return {exception_text}");
        }
        let where_clause = choose_spec_dynamic_count_value_where_clause(&return_to_hand.spec)
            .or_else(|| choose_spec_filter_where_x_clause(&return_to_hand.spec))
            .unwrap_or_default();
        let tagged_set_is_plural = matches!(return_to_hand.spec.base(), ChooseSpec::Tagged(_))
            && (matches!(
                return_to_hand.set_quantifier_surface,
                Some(
                    ironsmith_core::SetQuantifierSurface::Each
                        | ironsmith_core::SetQuantifierSurface::Those
                )
            ) || return_to_hand
                .set_reference_surface
                .as_deref()
                .is_some_and(subject_is_plural)
                // "Return those creatures to their owners' hands" (Run Away
                // Together): the tag names a declared multi-target set.
                || matches!(
                    return_to_hand.spec.base(),
                    ChooseSpec::Tagged(tag)
                        if declared_tag_target_subject(tag.as_str()).is_some()
                            && !declared_tag_is_single_target(tag.as_str())
                ));
        // "You may return one of those Dragons to its owner's hand" (Zurgo
        // and Ojutai): one object chosen from a referenced plural set.
        let one_of_referenced_set = match &return_to_hand.spec {
            ChooseSpec::WithCount(inner, count)
                if count.is_single()
                    && return_to_hand.set_quantifier_surface
                        == Some(ironsmith_core::SetQuantifierSurface::Those) =>
            {
                match (inner.base(), return_to_hand.set_reference_surface.as_deref()) {
                    (ChooseSpec::Object(filter), Some(reference))
                        if reference.starts_with("those ")
                            && filter.tagged_constraints.iter().any(|constraint| {
                                constraint.relation
                                    == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                            }) =>
                    {
                        let mut words = reference.split(' ').map(str::to_string).collect::<Vec<_>>();
                        for word in words.iter_mut() {
                            if filter.subtypes.iter().any(|subtype| {
                                let name = subtype.to_string().to_ascii_lowercase();
                                *word == name || *word == format!("{name}s")
                            }) {
                                let mut chars = word.chars();
                                if let Some(first) = chars.next() {
                                    *word = first.to_uppercase().chain(chars).collect();
                                }
                            }
                        }
                        Some(format!("one of {}", words.join(" ")))
                    }
                    _ => None,
                }
            }
            _ => None,
        };
        let target_text = if let Some(one_of) = one_of_referenced_set {
            one_of
        } else if matches!(return_to_hand.spec.base(), ChooseSpec::Tagged(_)) {
            return_to_hand
                .set_reference_surface
                .clone()
                .or_else(|| {
                    matches!(
                        return_to_hand.set_quantifier_surface,
                        Some(
                            ironsmith_core::SetQuantifierSurface::Each
                                | ironsmith_core::SetQuantifierSurface::Those
                        )
                    )
                    .then(|| {
                        if return_to_hand.set_quantifier_surface
                            == Some(ironsmith_core::SetQuantifierSurface::Those)
                        {
                            "those objects".to_string()
                        } else {
                            "each of them".to_string()
                        }
                    })
                })
                .unwrap_or_else(|| describe_choose_spec(&return_to_hand.spec))
        } else {
            describe_choose_spec(&return_to_hand.spec)
        };
        // A filter that already spells its quantity out ("power greater than
        // the number of cards in that player's hand") has no X to define.
        let where_clause = if target_text
            .split(|ch: char| !ch.is_ascii_alphanumeric())
            .any(|word| word == "X")
        {
            where_clause
        } else {
            String::new()
        };
        let destination_text = contextual_hand
            .as_deref()
            .unwrap_or_else(|| {
                if tagged_set_is_plural {
                    "their owners' hands"
                } else {
                    owner_hand_phrase_for_spec(&return_to_hand.spec)
                }
            });
        if matches!(
            &return_to_hand.spec,
            ChooseSpec::All(filter) if filter.has_return_destination_first_surface()
        ) {
            return format!(
                "Return to {} {}{}",
                destination_text, target_text, where_clause
            );
        }
        return format!(
            "Return {} to {}{}",
            target_text,
            destination_text,
            where_clause
        );
    }
    if let Some(return_from_gy) =
        effect.downcast_ref::<crate::effects::ReturnFromGraveyardToHandEffect>()
    {
        if let Some(actor) = &return_from_gy.actor_surface {
            let mut canonical_return = return_from_gy.clone();
            canonical_return.actor_surface = None;
            let action = lowercase_first(&describe_effect(&Effect::new(canonical_return)));
            let subject = describe_player_filter(actor);
            let action = if subject == "you" {
                normalize_you_verb_phrase(&action)
            } else {
                normalize_third_person_verb_phrase(&action)
            };
            return format!("{} {action}", capitalize_first(&subject));
        }
        let contextual_graveyard = return_from_gy
            .graveyard_player_surface
            .as_ref()
            .map(|player| format!("{} graveyard", describe_possessive_player_filter(player)));
        let contextual_hand = return_from_gy
            .destination_player_surface
            .as_ref()
            .map(|player| format!("{} hand", describe_possessive_player_filter(player)));
        let random_suffix = if return_from_gy.random {
            " at random"
        } else {
            ""
        };
        // "Return any number of cards with total mana value X or less ...,
        // where X is the total of those results" (Pair o' Dice Lost).
        let where_clause = choose_spec_dynamic_count_value_where_clause(&return_from_gy.target)
            .or_else(|| choose_spec_filter_where_x_clause(&return_from_gy.target))
            .unwrap_or_default();
        if matches!(return_from_gy.target.base(), ChooseSpec::Source) {
            return format!(
                "Return this card{random_suffix} from {} to {}{where_clause}",
                contextual_graveyard.as_deref().unwrap_or("a graveyard"),
                contextual_hand.as_deref().unwrap_or("its owner's hand"),
            );
        }
        if let ChooseSpec::Object(filter) = return_from_gy.target.base()
            && filter.has_return_destination_first_surface()
        {
            let mut target_text =
                describe_choose_spec_without_graveyard_zone(&return_from_gy.target);
            if filter.tagged_constraints.len() == 1
                && filter.tagged_constraints[0].tag.as_str() == "triggering"
                && filter.tagged_constraints[0].relation
                    == crate::filter::TaggedOpbjectRelation::ManaValueLtTagged
                && let Some(head) = target_text.strip_suffix(" with lesser mana value than it")
            {
                target_text = format!("{head} with lesser mana value");
            }
            let from_text = contextual_graveyard
                .clone()
                .unwrap_or_else(|| "a graveyard".to_string());
            let to_text = contextual_hand
                .clone()
                .unwrap_or_else(|| owner_hand_phrase_for_spec(&return_from_gy.target).to_string());
            let target_text = if let Some((head, qualifier)) = target_text.split_once(" with ") {
                format!("{head} in {from_text} with {qualifier}")
            } else {
                format!("{target_text} in {from_text}")
            };
            let history_clause =
                graveyard_entry_history_clause_for_spec(&return_from_gy.target);
            return format!(
                "Return to {to_text} {target_text}{history_clause}{random_suffix}{where_clause}"
            );
        }
        if let Some(owner) = graveyard_owner_from_spec(&return_from_gy.target) {
            let target_text = describe_choose_spec_without_graveyard_zone(&return_from_gy.target);
            let from_text = match &owner {
                Some(owner) => format!(
                    "{} graveyard",
                    describe_possessive_graveyard_owner_filter(owner)
                ),
                None => "a graveyard".to_string(),
            };
            let to_text = contextual_hand.clone().unwrap_or_else(|| match &owner {
                Some(owner) => format!("{} hand", describe_possessive_player_filter(owner)),
                None => owner_hand_phrase_for_spec(&return_from_gy.target).to_string(),
            });
            let history_clause =
                graveyard_entry_history_clause_for_spec(&return_from_gy.target);
            return format!(
                "Return {target_text}{random_suffix} from {from_text}{history_clause} to {to_text}{where_clause}"
            );
        }
        let history_clause = graveyard_entry_history_clause_for_spec(&return_from_gy.target);
        return format!(
            "Return {}{} from {}{} to {}{}",
            describe_choose_spec_without_graveyard_zone(&return_from_gy.target),
            random_suffix,
            contextual_graveyard.as_deref().unwrap_or("a graveyard"),
            history_clause,
            contextual_hand
                .as_deref()
                .unwrap_or_else(|| owner_hand_phrase_for_spec(&return_from_gy.target)),
            where_clause
        );
    }
    if let Some(shuffle_library) = effect.downcast_ref::<crate::effects::ShuffleLibraryEffect>() {
        if matches!(
            &shuffle_library.player,
            PlayerFilter::Target(inner) if matches!(inner.as_ref(), PlayerFilter::Any)
        ) {
            return "Target player shuffles".to_string();
        }
        // A shuffle of an already-announced target opponent's library
        // ("Then that player shuffles", Knowledge Exploitation): the target
        // was declared by the earlier search, so this is a back-reference.
        if shuffle_library.target_spec.is_some()
            && matches!(
                &shuffle_library.player,
                PlayerFilter::Target(inner) if matches!(inner.as_ref(), PlayerFilter::Opponent)
            )
        {
            return "That player shuffles".to_string();
        }
        // "Then that player shuffles" (Mindblaze): the anaphoric alias of an
        // earlier target player performs the shuffle.
        if matches!(&shuffle_library.player, PlayerFilter::AliasedTarget(_)) {
            return "That player shuffles".to_string();
        }
        // "search its controller's graveyard, hand, and library ... Then that
        // player shuffles" (Deicide): the object's controller shuffles.
        if matches!(
            &shuffle_library.player,
            PlayerFilter::AliasedControllerOf(crate::filter::ObjectRef::Target)
        ) {
            return "That player shuffles".to_string();
        }
        return format!(
            "Shuffle {} library",
            describe_possessive_player_filter(&shuffle_library.player)
        );
    }
    if let Some(shuffle_hand_and_gy) =
        effect.downcast_ref::<crate::effects::ShuffleHandAndGraveyardIntoLibraryEffect>()
    {
        let subject = describe_player_filter(&shuffle_hand_and_gy.player);
        let verb = player_verb(&subject, "shuffle", "shuffles");
        let possessive = if subject == "you" { "your" } else { "their" };
        let objects = if shuffle_hand_and_gy.include_owned_permanents {
            let owner = if subject == "you" { "you" } else { "they" };
            format!("{} hand, graveyard, and all permanents {owner} own", possessive)
        } else {
            format!("{} hand and graveyard", possessive)
        };
        return format!("{subject} {verb} {objects} into {possessive} library");
    }
    if let Some(shuffle_gy) =
        effect.downcast_ref::<crate::effects::ShuffleGraveyardIntoLibraryEffect>()
    {
        if matches!(
            &shuffle_gy.player,
            PlayerFilter::Target(inner) if matches!(inner.as_ref(), PlayerFilter::Any)
        ) {
            return "Target player shuffles their graveyard into their library".to_string();
        }
        // "its owner shuffles their graveyard into their library" (Emrakul,
        // the Aeons Torn): a referenced object's owner is the acting player.
        if matches!(
            &shuffle_gy.player,
            PlayerFilter::OwnerOf(crate::target::ObjectRef::Tagged(_) | crate::target::ObjectRef::Target)
        ) && !shuffle_gy.explicit_all_cards_from
        {
            return "Its owner shuffles their graveyard into their library".to_string();
        }
        let possessive = describe_possessive_player_filter(&shuffle_gy.player);
        return if shuffle_gy.explicit_all_cards_from {
            format!(
                "Shuffle all cards from {possessive} graveyard into {possessive} library"
            )
        } else {
            format!("Shuffle {possessive} graveyard into {possessive} library")
        };
    }
    if let Some(shuffle_objects) =
        effect.downcast_ref::<crate::effects::ShuffleObjectsIntoLibraryEffect>()
    {
        if shuffle_objects.owner_library_destination
            && shuffle_objects.shuffle_subject_library
            && shuffle_objects.player == PlayerFilter::You
            && let ChooseSpec::All(filter) = shuffle_objects.target.base()
            && let [source, graveyard] = filter.any_of.as_slice()
            && *source == ObjectFilter::source()
        {
            let mut expected_graveyard = ObjectFilter::default().in_zone(Zone::Graveyard);
            expected_graveyard.owner = Some(PlayerFilter::You);
            let mut remainder = filter.clone();
            remainder.any_of.clear();
            if *graveyard == expected_graveyard && remainder == ObjectFilter::default() {
                return "Shuffle this permanent and your graveyard into their owner's library".to_string();
            }
        }
        if shuffle_objects.owner_library_destination {
            let (target_text, singular) = match shuffle_objects.target.base() {
                ChooseSpec::Source | ChooseSpec::Tagged(_) => ("it".to_string(), true),
                _ => (
                    describe_choose_spec(&shuffle_objects.target),
                    shuffle_objects.target.is_single(),
                ),
            };
            let destination = if singular {
                "its owner's library"
            } else {
                "their owners' libraries"
            };
            // "with mana value X or less ..., where X is ..." (Teferi Akosa).
            let where_x = if target_text.contains(" X ") && !target_text.contains("where X is") {
                choose_spec_filter_where_x_clause(
                    &shuffle_objects.target,
                )
                .unwrap_or_default()
            } else {
                String::new()
            };
            return format!("Shuffle {target_text} into {destination}{where_x}");
        }
        if matches!(shuffle_objects.target.base(), ChooseSpec::Source)
            && matches!(
                &shuffle_objects.player,
                PlayerFilter::OwnerOf(crate::filter::ObjectRef::Target)
            )
        {
            return "This creature's owner shuffles it into their library".to_string();
        }
        if shuffle_objects.target.is_single()
            && matches!(
                &shuffle_objects.player,
                PlayerFilter::OwnerOf(crate::filter::ObjectRef::Target)
            )
        {
            if shuffle_objects.possessive_owner_subject {
                return format!(
                    "{}'s owner shuffles it into their library",
                    capitalize_first(&describe_choose_spec(&shuffle_objects.target))
                );
            }
            return format!(
                "The owner of {} shuffles it into their library",
                describe_choose_spec(&shuffle_objects.target)
            );
        }
        if matches!(shuffle_objects.target.base(), ChooseSpec::Source)
            && matches!(&shuffle_objects.player, PlayerFilter::You)
        {
            // An authored source surface ("Shuffle this card into your
            // library") names the source card directly.
            if matches!(shuffle_objects.target, ChooseSpec::SurfaceHinted { .. }) {
                return format!(
                    "Shuffle {} into your library",
                    describe_choose_spec(&shuffle_objects.target)
                );
            }
            return "Shuffle it into its owner's library".to_string();
        }
        if let (
            ChooseSpec::Tagged(target_tag),
            PlayerFilter::OwnerOf(crate::filter::ObjectRef::Tagged(owner_tag)),
        ) = (&shuffle_objects.target, &shuffle_objects.player)
            && target_tag == owner_tag
        {
            // The owner is the shuffling player here; "into its owner's
            // library" with the controller acting sets
            // `owner_library_destination` instead.
            return "Its owner shuffles it into their library".to_string();
        }
        if let Some(owner) = graveyard_owner_from_spec(&shuffle_objects.target) {
            let owner_matches = match &owner {
                Some(owner) => owner == &shuffle_objects.player,
                None => true,
            };
            if owner_matches {
                let target_text =
                    describe_choose_spec_without_graveyard_zone(&shuffle_objects.target);
                let from_text = match &owner {
                    Some(owner) => {
                        format!(
                            "{} graveyard",
                            describe_possessive_graveyard_owner_filter(owner)
                        )
                    }
                    None => "a graveyard".to_string(),
                };
                let library = match &owner {
                    Some(owner) => {
                        format!("{} library", describe_possessive_player_filter(owner))
                    }
                    None => owner_library_phrase_for_spec(&shuffle_objects.target).to_string(),
                };
                // "Shuffle this card into your library from your graveyard"
                // (Kogla and Yidaro): the source card names its destination
                // first.
                if matches!(
                    shuffle_objects.target.base(),
                    ChooseSpec::Object(filter) | ChooseSpec::All(filter) if filter.source
                ) {
                    return format!("Shuffle {target_text} into {library} from {from_text}");
                }
                return format!("Shuffle {target_text} from {from_text} into {library}");
            }
        }
        // "then that player shuffles their hand into their library" (Jace,
        // the Mind Sculptor): another player shuffles their own whole hand.
        if shuffle_objects.player != PlayerFilter::You
            && let ChooseSpec::All(filter) = shuffle_objects.target.base()
            && filter.zone == Some(Zone::Hand)
            && filter.owner.as_ref().is_some_and(|owner| {
                owner == &shuffle_objects.player
                    || matches!(
                        (owner, &shuffle_objects.player),
                        (PlayerFilter::Target(left), PlayerFilter::AliasedTarget(right))
                            | (PlayerFilter::AliasedTarget(left), PlayerFilter::Target(right))
                            if left == right
                    )
            })
            && {
                let mut rest = filter.clone();
                rest.zone = None;
                rest.owner = None;
                rest.union_surface = ObjectFilter::default().union_surface;
                rest == ObjectFilter::default()
            }
        {
            return format!(
                "{} shuffles their hand into their library",
                capitalize_first(&describe_player_filter(&shuffle_objects.player))
            );
        }
        return format!(
            "Shuffle {} into {} library",
            describe_choose_spec(&shuffle_objects.target),
            describe_possessive_player_filter(&shuffle_objects.player)
        );
    }
    if let Some(reorder_gy) = effect.downcast_ref::<crate::effects::ReorderGraveyardEffect>() {
        if reorder_gy.at_random {
            return format!(
                "Reorder {} graveyard at random",
                describe_possessive_player_filter(&reorder_gy.player)
            );
        }
        return format!(
            "Reorder {} graveyard as you choose",
            describe_possessive_player_filter(&reorder_gy.player)
        );
    }
    if effect
        .downcast_ref::<crate::effects::ReorderLibraryTopEffect>()
        .is_some()
    {
        return "Put them back in any order".to_string();
    }
    if let Some(search_library) = effect.downcast_ref::<crate::effects::SearchLibraryEffect>() {
        let library_position = || {
            search_library
                .library_position_from_top
                .as_ref()
                .map(|position| library_position_from_top_text(position, true))
                .unwrap_or_else(|| "on top".to_string())
        };
        let destination = match search_library.destination {
            Zone::Hand if search_library.player == PlayerFilter::You
                && search_library.chooser == PlayerFilter::You =>
            {
                "into your hand".to_string()
            }
            // "that player ... searches their library for a card, puts it
            // into their hand" (Mornsong Aria): the iterated player searches
            // and keeps the card.
            Zone::Hand if search_library.player == PlayerFilter::IteratedPlayer
                && search_library.chooser == PlayerFilter::IteratedPlayer =>
            {
                "into their hand".to_string()
            }
            Zone::Hand => "into hand".to_string(),
            Zone::Battlefield => "onto the battlefield".to_string(),
            Zone::Library => format!("{} of library", library_position()),
            Zone::Graveyard if search_library.player == PlayerFilter::You
                && search_library.chooser == PlayerFilter::You =>
            {
                "into your graveyard".to_string()
            }
            Zone::Graveyard => "into their graveyard".to_string(),
            Zone::Exile => "into exile".to_string(),
            Zone::Stack => "onto the stack".to_string(),
            Zone::Command => "into the command zone".to_string(),
            Zone::Ante => "into ante".to_string(),
            Zone::OutsideGame => "outside the game".to_string(),
        };
        // "put it into your hand or graveyard" (Dina's Guidance): the
        // searcher picks between the two destinations after the reveal.
        let destination = match (search_library.destination, search_library.alternative_destination) {
            (Zone::Hand, Some(Zone::Graveyard)) | (Zone::Graveyard, Some(Zone::Hand)) => {
                "into your hand or graveyard".to_string()
            }
            _ => destination,
        };
        let mut display_filter = search_library.filter.clone();
        if display_filter.owner.as_ref() == Some(&search_library.player) {
            display_filter.owner = None;
        }
        if display_filter.zone == Some(Zone::Library) {
            display_filter.zone = None;
        }
        let filter_desc = if is_generic_owned_card_search_filter(&display_filter) {
            "a card".to_string()
        } else {
            describe_single_search_filter_in_zone(&display_filter, Zone::Library)
        };
        let chooser = describe_player_filter(&search_library.chooser);
        let chooser_searches_own_library = search_library.chooser == search_library.player
            && search_library.chooser != PlayerFilter::You;
        let search_prefix = if chooser_searches_own_library {
            format!(
                "{} searches their library",
                capitalize_first(&chooser)
            )
        } else if search_library.chooser == PlayerFilter::You {
            format!(
                "Search {} library",
                describe_possessive_player_filter(&search_library.player)
            )
        } else {
            format!(
                "{} searches {} library",
                capitalize_first(&chooser),
                describe_possessive_player_filter(&search_library.player)
            )
        };
        if search_library.destination == Zone::Library {
            let reveal_clause = if search_library.reveal {
                if chooser_searches_own_library {
                    ", reveals it"
                } else {
                    ", reveal it"
                }
            } else {
                ""
            };
            let finish = if chooser_searches_own_library {
                "then shuffles and puts"
            } else {
                "then shuffle and put"
            };
            return format!(
                "{search_prefix} for {filter_desc}{reveal_clause}, {finish} {} {}",
                search_library.result_reference_surface.as_str(),
                library_position()
            );
        }
        if search_library.reveal && search_library.destination != Zone::Battlefield {
            let verbs = if chooser_searches_own_library {
                ("reveals", "puts", "shuffles")
            } else {
                ("reveal", "put", "shuffle")
            };
            // A devotion bound's reminder belongs after the whole ability,
            // not inside this clause; the ability renderer appends it.
            return format!(
                "{search_prefix} for {filter_desc}, {} it, {} it {destination}, {}{}",
                verbs.0,
                verbs.1,
                search_shuffle_connective(),
                verbs.2
            );
        }
        let verbs = if chooser_searches_own_library {
            ("puts", "shuffles")
        } else {
            ("put", "shuffle")
        };
        return format!(
            "{search_prefix} for {filter_desc}, {} it {destination}, {}{}",
            verbs.0,
            search_shuffle_connective(),
            verbs.1
        );
    }
    if let Some(search_slots) = effect.downcast_ref::<crate::effects::SearchLibrarySlotsEffect>() {
        let destination = match search_slots.destination {
            Zone::Hand => "into your hand",
            Zone::Battlefield => "onto the battlefield",
            Zone::Library => "on top of your library",
            Zone::Graveyard => "into your graveyard",
            Zone::Exile => "into exile",
            Zone::Stack => "onto the stack",
            Zone::Command => "into the command zone",
            Zone::Ante => "into ante",
            Zone::OutsideGame => "outside the game",
        };
        let multi_zone = search_slots
            .slots
            .iter()
            .any(|slot| slot.filter.zone.is_none());
        let search_origin = if multi_zone {
            format!(
                "{} library and graveyard",
                describe_possessive_player_filter(&search_slots.player)
            )
        } else {
            format!(
                "{} library",
                describe_possessive_player_filter(&search_slots.player)
            )
        };
        if let Some(selection) = describe_basic_land_type_search_slots(search_slots) {
            if search_slots.reveal {
                return format!(
                    "Search {search_origin} for {selection}, reveal those cards, put them {destination}, then shuffle"
                );
            }
            return format!(
                "Search {search_origin} for {selection}, put them {destination}, then shuffle"
            );
        }
        let selections: Vec<String> = search_slots
            .slots
            .iter()
            .map(|slot| {
                let mut display_filter = slot.filter.clone();
                if display_filter.owner.as_ref() == Some(&search_slots.player) {
                    display_filter.owner = None;
                }
                if display_filter.zone == Some(Zone::Library) {
                    display_filter.zone = None;
                }
                let mut selection = display_filter.description();
                if let Some(head) = selection.strip_suffix(" card") {
                    let first_word = head.split_whitespace().next().unwrap_or_default();
                    if !matches!(
                        first_word,
                        "a" | "an" | "the" | "target" | "another" | "each" | "all" | "up" | "any"
                    ) {
                        selection = head.to_string();
                    }
                }
                let selection = title_case_named_card_selection(&selection);
                describe_search_selection_with_cards(&selection)
            })
            .collect();
        let joined = join_with_and(&selections);
        if search_slots.reveal {
            let separator = if selections.len() >= 3 && search_slots.destination == Zone::Hand {
                ". "
            } else {
                ", "
            };
            let reveal_clause = if separator == ". " {
                "Reveal those cards"
            } else if multi_zone && selections.len() == 2 {
                "reveal them"
            } else {
                "reveal those cards"
            };
            return format!(
                "Search {search_origin} for {}{}{reveal_clause}, put them {}, then shuffle",
                joined, separator, destination
            );
        }
        return format!(
            "Search {search_origin} for {}, put them {}, then shuffle",
            joined, destination
        );
    }
    if effect
        .downcast_ref::<crate::effects::RevealTaggedEffect>()
        .is_some()
    {
        return "Reveal it".to_string();
    }
    if let Some(reveal_top) = effect.downcast_ref::<crate::effects::RevealTopEffect>() {
        // Revealing the top card is the semantic action; internal tag keys are
        // scaffolding for later "it/that card" references and should not leak
        // into compiled text.
        //
        // For "you", oracle text is typically imperative ("Reveal ..."). For other players,
        // oracle text typically uses a subject ("defending player reveals ...").
        if reveal_top.player == PlayerFilter::You {
            return "Reveal the top card of your library".to_string();
        }
        let mut subject = describe_player_filter(&reveal_top.player);
        if matches!(
            reveal_top.player,
            PlayerFilter::Defending | PlayerFilter::Attacking | PlayerFilter::DamagedPlayer
        )
            && let Some(rest) = subject.strip_prefix("the ") {
                subject = rest.to_string();
            }
        let verb = player_verb(&subject, "reveal", "reveals");
        let pronoun = if subject == "you" { "your" } else { "their" };
        return format!("{subject} {verb} the top card of {pronoun} library");
    }
    if let Some(look_at_top) = effect.downcast_ref::<crate::effects::LookAtTopCardsEffect>() {
        let owner = if look_at_top.player == PlayerFilter::DamagedPlayer {
            "that player's".to_string()
        } else {
            describe_possessive_player_filter(&look_at_top.player)
        };
        if look_at_top.reveal && look_at_top.player == PlayerFilter::You
            && let Value::PowerOf(source) = look_at_top.count.unhinted()
            && let ChooseSpec::Tagged(tag) = source.unhinted()
            && matches!(ironsmith_core::tag::SacrificeCostTag::parse(tag),
                Some(ironsmith_core::tag::SacrificeCostTag::OriginalResult(_)))
            && look_at_top.count.has_surface_hint(ironsmith_core::ValueSurfaceHint::SacrificedObject(
                ironsmith_core::SacrificedObjectKind::Creature,
            ))
        {
            return format!("Reveal a number of cards from the top of your library equal to {}",
                describe_value(&look_at_top.count));
        }
        if matches!(
            look_at_top.count.unhinted(),
            Value::EventValue(EventValueSpec::Amount)
        ) {
            let top_phrase = format!("that many cards from the top of {owner} library");
            if look_at_top.reveal {
                if look_at_top.player == PlayerFilter::You {
                    return "Reveal that many cards from the top of your library".to_string();
                }
                let subject = describe_player_filter(&look_at_top.player);
                let verb = player_verb(&subject, "reveal", "reveals");
                return format!("{subject} {verb} {top_phrase}");
            }
            return format!("Look at {top_phrase}");
        }
        let (count_text, noun, where_clause) =
            describe_top_count_noun_and_where_clause(&look_at_top.count);
        let top_phrase = if look_at_top.count == Value::Fixed(1) {
            format!("top {noun}")
        } else {
            format!("top {count_text} {noun}")
        };
        if look_at_top.reveal {
            if look_at_top.player == PlayerFilter::You {
                return format!("Reveal the {top_phrase} of your library{where_clause}");
            }
            let subject = describe_player_filter(&look_at_top.player);
            let verb = player_verb(&subject, "reveal", "reveals");
            return format!("{subject} {verb} the {top_phrase} of {owner} library{where_clause}");
        }
        // "Target player looks at the top three cards of their library": a
        // private look by a player other than you names that player.
        if look_at_top.viewer != PlayerFilter::You {
            let subject = describe_player_filter(&look_at_top.viewer);
            let verb = player_verb(&subject, "look", "looks");
            let library = if look_at_top.viewer == look_at_top.player {
                "their".to_string()
            } else {
                owner
            };
            return format!(
                "{} {verb} at the {top_phrase} of {library} library{where_clause}",
                capitalize_first(&subject)
            );
        }
        return format!("Look at the {top_phrase} of {owner} library{where_clause}");
    }
    if let Some(rearrange) =
        effect.downcast_ref::<crate::effects::RearrangeLookedCardsInLibraryEffect>()
    {
        let count_text = match (rearrange.count.min, rearrange.count.max) {
            (0, Some(1)) => "up to one".to_string(),
            (min, Some(max)) if min == max => {
                small_number_word(max as u32).unwrap_or_else(|| max.to_string())
            }
            (0, Some(max)) => format!("up to {max}"),
            (min, Some(max)) => format!("between {min} and {max}"),
            (min, None) => format!("at least {min}"),
        };
        return format!(
            "Put {count_text} of those cards on top of your library and the rest on the bottom of your library in any order"
        );
    }
    if let Some(look_at_hand) = effect.downcast_ref::<crate::effects::LookAtHandEffect>() {
        if look_at_hand.reveal {
            if matches!(
                look_at_hand.target.base(),
                crate::target::ChooseSpec::Player(PlayerFilter::You)
            ) {
                return "Reveal your hand".to_string();
            }
            let subject = capitalize_first(&describe_choose_spec(&look_at_hand.target));
            let reveal_verb = player_verb(&subject, "reveal", "reveals");
            return format!("{subject} {reveal_verb} their hand");
        }
        let owner = describe_possessive_choose_spec(&look_at_hand.target);
        return format!("Look at {owner} hand");
    }
    if let Some(look_at_objects) = effect.downcast_ref::<crate::effects::LookAtObjectsEffect>() {
        if look_at_objects.permit_while_exiled
            && look_at_objects.filter.has_plural_object_noun_surface()
        {
            return format!(
                "{} may look at those cards for as long as they remain exiled",
                describe_player_filter(&look_at_objects.viewer)
            );
        }
        if look_at_objects.permit_while_exiled {
            return format!("{} may look at that card for as long as it remains exiled", describe_player_filter(&look_at_objects.viewer));
        }
        // "Look at any face-down creatures they control" — a target-player
        // face-down creature scope reads as a pronoun back-reference.
        let targets_player_face_down = look_at_objects.filter.face_down == Some(true)
            && look_at_objects.filter.card_types == [CardType::Creature]
            && matches!(
                &look_at_objects.filter.controller,
                Some(PlayerFilter::Target(_) | PlayerFilter::AliasedTarget(_))
            );
        if targets_player_face_down {
            return "Look at any face-down creatures they control".to_string();
        }
        // "Look at each face-down creature that's attacking or blocking":
        // every face-down permanent the filter selects, whoever controls it.
        if look_at_objects.filter.face_down == Some(true)
            && look_at_objects.filter.zone == Some(Zone::Battlefield)
            && look_at_objects.filter.tagged_constraints.is_empty()
            && look_at_objects.filter.controller.is_none()
        {
            let description = look_at_objects.filter.description();
            let noun = description
                .strip_prefix("a ")
                .or_else(|| description.strip_prefix("an "))
                .unwrap_or(&description);
            return format!("Look at each {noun}");
        }
        // "look at the exiled cards": the cards this resolution exiled.
        if look_at_objects.filter.zone == Some(Zone::Exile)
            && matches!(
                look_at_objects.filter.tagged_constraints.as_slice(),
                [constraint] if constraint.tag.as_str() == crate::tag::SOURCE_EXILED_TAG
                    && constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
            )
        {
            let mut rest = look_at_objects.filter.clone();
            rest.zone = None;
            rest.tagged_constraints.clear();
            if rest == ObjectFilter::default() {
                return "Look at the exiled cards".to_string();
            }
        }
        // "Exile the top card of your library face down and look at it"
        // (Ugin, the Ineffable): a bare back-reference to the object a prior
        // instruction tagged is that object, not an untyped "permanent".
        if let [constraint] = look_at_objects.filter.tagged_constraints.as_slice()
            && constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
        {
            let mut rest = look_at_objects.filter.clone();
            rest.tagged_constraints.clear();
            if rest == ObjectFilter::default() {
                return "Look at it".to_string();
            }
        }
        return format!("Look at {}", look_at_objects.filter.description());
    }
    if let Some(apply_continuous) = effect.downcast_ref::<crate::effects::ApplyContinuousEffect>()
        && let Some(text) = describe_apply_continuous_effect(apply_continuous) {
            // A permanent characteristic set on an object this effect just
            // put onto the battlefield is stated, not narrated: "It's a
            // Forest land." / "They're black Zombies ..." (Yedora, Missy,
            // Grave Betrayal, Grimoire of the Dead).
            let just_moved = apply_continuous.until == Until::Forever
                && apply_continuous.target_spec.as_ref().is_some_and(|spec| {
                    matches!(spec.unhinted(), ChooseSpec::Tagged(tag)
                        if tag.as_str().starts_with("moved_")
                            || tag.as_str().starts_with("returned_"))
                });
            if just_moved && !text.contains(" copy of ") && !text.contains(" until ") {
                if let Some(rest) = text.strip_prefix("It becomes ") {
                    return format!("It's {rest}");
                }
                if let Some(rest) = text.strip_prefix("it becomes ") {
                    return format!("it's {rest}");
                }
                if let Some(rest) = text.strip_prefix("They become ") {
                    // "They are Food artifacts with ..." (Supper for Spiders):
                    // the plural subject keeps a plural type noun.
                    if let Some((head, tail)) = rest.split_once(" artifact with \"")
                        && !head.contains(' ')
                    {
                        return format!("They are {head} artifacts with \"{tail}");
                    }
                    // "They're an artifact." (Tom, Bert, and William): one
                    // plural-named object keeps the singular type noun.
                    if matches!(rest, "artifact" | "enchantment" | "land" | "creature") {
                        return format!("They're {}", with_indefinite_article(rest));
                    }
                    return format!("They're {rest}");
                }
                if let Some(rest) = text.strip_prefix("they become ") {
                    return format!("they're {rest}");
                }
                // The single card just returned (Princess Yue, Necromantic
                // Selection): "It's a black Zombie in addition to its other
                // colors and types."
                if let Some(rest) = text.strip_prefix("Those permanents become ")
                    && matches!(apply_continuous.target_spec.as_ref().map(ChooseSpec::unhinted),
                        Some(ChooseSpec::Tagged(tag)) if tag.as_str().starts_with("returned_"))
                {
                    let article = if rest.starts_with("a ") || rest.starts_with("an ") {
                        ""
                    } else if rest.starts_with(['a', 'e', 'i', 'o', 'u']) {
                        "an "
                    } else {
                        "a "
                    };
                    return format!("It's {article}{rest}");
                }
            }
            return text;
        }
    if let Some(grant_all) = effect.downcast_ref::<crate::effects::GrantAbilitiesAllEffect>() {
        if grant_all.abilities.len() == 1
            && grant_all.abilities[0].id()
                == crate::static_abilities::StaticAbilityId::CanAttackAsThoughNoDefender
            && matches!(grant_all.duration, Until::EndOfTurn)
        {
            let mut subject_filter = grant_all.filter.clone();
            subject_filter.set_set_quantifier_surface(None);
            let subject = pluralize_noun_phrase(&subject_filter.description());
            let this_turn = if crate::compiled_text::turn_duration_is_shared() { "" } else { " this turn" };
            return format!(
                "{subject} can attack{this_turn} as though they didn't have defender"
            );
        }
        if let Some(text) = describe_attack_block_if_able_grant(
            &grant_all.abilities,
            &grant_all.duration,
            &grant_all.filter.description(),
        ) {
            return text;
        }
        let self_subject = granted_ability_self_subject_for_filter(&grant_all.filter);
        return format!(
            "{} gains {} {}",
            grant_all.filter.description(),
            grant_all
                .abilities
                .iter()
                .map(|ability| {
                    ability
                        .granted_inline_ability()
                        .map(|inline| describe_granted_ability_phrase(inline, self_subject))
                        .unwrap_or_else(|| {
                            strip_redundant_granted_subject(
                                lowercase_first(&ability.display()),
                                self_subject,
                            )
                        })
                })
                .collect::<Vec<_>>()
                .join(", "),
            describe_until(&grant_all.duration)
        );
    }
    if let Some(grant_target) = effect.downcast_ref::<crate::effects::GrantAbilitiesTargetEffect>()
    {
        if let Some(source)=&grant_target.keyword_from {
            return format!("{} gains each of {} that {} {} {}",capitalize_first(&describe_choose_spec(&grant_target.target)),
                source.keywords.iter().map(|keyword|crate::compiled_text::render_effects::structural_bundles::keyword_label_from_static_ability_id(*keyword)
                    .map(str::to_string).unwrap_or_else(||format!("{keyword:?}").to_lowercase())).collect::<Vec<_>>().join(", "),describe_choose_spec(&source.source),
                if source.last_known {"had"}else{"has"},describe_until(&grant_target.duration));
        }
        if let Some(source) = &grant_target.activated_from {
            let mut text = format!("{} gains all activated abilities of {} {}",
                capitalize_first(&describe_choose_spec(&grant_target.target)),
                describe_choose_spec(source), describe_until(&grant_target.duration));
            // "You may spend blue mana as though it were mana of any color to
            // activate those abilities." (Grell Philosopher)
            if let Some(symbol) = grant_target.activated_from_symbol_as_any_color {
                let color = match symbol {
                    crate::mana::ManaSymbol::White => "white",
                    crate::mana::ManaSymbol::Blue => "blue",
                    crate::mana::ManaSymbol::Black => "black",
                    crate::mana::ManaSymbol::Red => "red",
                    crate::mana::ManaSymbol::Green => "green",
                    _ => "colorless",
                };
                text.push_str(&format!(
                    ". You may spend {color} mana as though it were mana of any color to activate those abilities"
                ));
            }
            return text;
        }
        if grant_target.abilities.len() == 1
            && matches!(grant_target.abilities[0].id(), crate::static_abilities::StaticAbilityId::CanBlockAnyNumber | crate::static_abilities::StaticAbilityId::CanBlockAdditionalCreatureEachCombat)
            && matches!(grant_target.duration, Until::EndOfTurn)
        {
            let target = capitalize_first(&describe_choose_spec(&grant_target.target));
            let rule = lowercase_first(&grant_target.abilities[0].display());
            return format!(
                "{target} {} this turn",
                one_turn_additional_block_rule(rule.trim_end_matches(" each combat"))
            );
        }
        if grant_target.abilities.len() == 1
            && grant_target.abilities[0].id()
                == crate::static_abilities::StaticAbilityId::CanAttackAsThoughNoDefender
            && matches!(grant_target.duration, Until::EndOfTurn)
        {
            let target = capitalize_first(&describe_choose_spec(&grant_target.target));
            let pronoun = if choose_spec_is_plural(&grant_target.target) {
                "they"
            } else {
                "it"
            };
            let this_turn = if crate::compiled_text::turn_duration_is_shared() { "" } else { " this turn" };
            return format!(
                "{target} can attack{this_turn} as though {pronoun} didn't have defender"
            );
        }
        if let Some(text) = describe_attack_block_if_able_grant(
            &grant_target.abilities,
            &grant_target.duration,
            &describe_choose_spec(&grant_target.target),
        ) {
            return text;
        }
        let self_subject = granted_ability_self_subject_for_choose_spec(&grant_target.target);
        return format!(
            "{} gains {} {}",
            describe_choose_spec(&grant_target.target),
            grant_target
                .abilities
                .iter()
                .map(|ability| {
                    ability
                        .granted_inline_ability()
                        .map(|inline| describe_granted_ability_phrase(inline, self_subject))
                        .unwrap_or_else(|| {
                            strip_redundant_granted_subject(
                                lowercase_first(&ability.display()),
                                self_subject,
                            )
                        })
                })
                .collect::<Vec<_>>()
                .join(", "),
            describe_until(&grant_target.duration)
        );
    }
    if let Some(grant_object) = effect.downcast_ref::<crate::effects::GrantObjectAbilityEffect>() {
        let self_subject = granted_ability_self_subject_for_choose_spec(&grant_object.target);
        return format!(
            "Grant {} to {}",
            describe_inline_ability_with_self_subject(&grant_object.ability, self_subject),
            describe_choose_spec(&grant_object.target)
        );
    }
    if let Some(modify_pt) = effect.downcast_ref::<crate::effects::ModifyPowerToughnessEffect>() {
        if let Some(relative) = describe_target_controller_hand_difference_pt(modify_pt) {
            return relative;
        }
        if let Some(scale_text) = describe_dynamic_pt_scale_action(
            &modify_pt.target,
            &modify_pt.power,
            &modify_pt.toughness,
            &modify_pt.duration,
        ) {
            return scale_text;
        }
        let power_text = describe_where_x_basis(&modify_pt.power)
            .unwrap_or_else(|| describe_value(&modify_pt.power));
        let toughness_text = describe_where_x_basis(&modify_pt.toughness)
            .unwrap_or_else(|| describe_value(&modify_pt.toughness));
        let for_each_text = match (&modify_pt.power, &modify_pt.toughness) {
            (Value::Count(power_filter), Value::Count(toughness_filter))
                if power_filter == toughness_filter =>
            {
                Some(describe_for_each_count_filter(power_filter))
            }
            (
                Value::BasicLandTypesAmong(power_filter),
                Value::BasicLandTypesAmong(toughness_filter),
            ) if power_filter == toughness_filter => Some(
                describe_basic_land_types_among(power_filter),
            ),
            (
                Value::CreatureTypesAmong(power_filter),
                Value::CreatureTypesAmong(toughness_filter),
            ) if power_filter == toughness_filter => Some(format!(
                "creature type among {}",
                describe_count_filter_value_subject(power_filter)
            )),
            (Value::CardTypesAmong(power_filter), Value::CardTypesAmong(toughness_filter))
                if power_filter == toughness_filter =>
            {
                Some(format!(
                    "card type among {}",
                    describe_count_filter_value_subject(power_filter)
                ))
            }
            (
                Value::CountersOnSource(power_counter),
                Value::CountersOnSource(toughness_counter),
            ) if power_counter == toughness_counter => {
                Some(format!("{} counter on it", power_counter.description()))
            }
            _ => None,
        };
        if let Some(for_each_text) = for_each_text {
            return format!(
                "{} gets +1/+1 for each {} {}",
                describe_choose_spec(&modify_pt.target),
                for_each_text,
                describe_until(&modify_pt.duration)
            );
        }
        // Literal and X-scaled deltas read directly ("-0/-X"); only a
        // computed quantity needs a where-X clause.
        let direct_pt = [&modify_pt.power, &modify_pt.toughness]
            .iter()
            .all(|value| matches!(value, Value::Fixed(_) | Value::X | Value::XTimes(_)));
        if !direct_pt
            && !matches!(modify_pt.power, Value::Fixed(_))
            && power_text == toughness_text
        {
            return format!(
                "{} gets +X/+X {}, where X is {}",
                describe_choose_spec(&modify_pt.target),
                describe_until(&modify_pt.duration),
                power_text
            );
        }
        if !direct_pt
            && !matches!(modify_pt.power, Value::Fixed(_))
            && matches!(modify_pt.toughness, Value::Fixed(0))
        {
            if let Value::CountersOnSource(counter_type) = &modify_pt.power {
                return format!(
                    "{} gets +1/+0 for each {} counter on it {}",
                    describe_choose_spec(&modify_pt.target),
                    counter_type.description(),
                    describe_until(&modify_pt.duration)
                );
            }
            return format!(
                "{} gets +X/+0 {}, where X is {}",
                describe_choose_spec(&modify_pt.target),
                describe_until(&modify_pt.duration),
                power_text
            );
        }
        if !direct_pt
            && !matches!(modify_pt.toughness, Value::Fixed(_))
            && matches!(modify_pt.power, Value::Fixed(0))
        {
            return format!(
                "{} gets +0/+X {}, where X is {}",
                describe_choose_spec(&modify_pt.target),
                describe_until(&modify_pt.duration),
                toughness_text
            );
        }
        return format!(
            "{} gets {}/{} {}",
            describe_choose_spec(&modify_pt.target),
            describe_signed_value(&modify_pt.power),
            describe_toughness_delta_with_power_context(&modify_pt.power, &modify_pt.toughness),
            describe_until(&modify_pt.duration)
        );
    }
    if let Some(set_base_pt) = effect.downcast_ref::<crate::effects::SetBasePowerToughnessEffect>()
    {
        // "This creature's power becomes the total power of those creatures
        // and its toughness becomes their total toughness." (Dracoplasm)
        if let (Value::TotalPower(power_set), Value::TotalToughness(toughness_set)) =
            (set_base_pt.power.unhinted(), set_base_pt.toughness.unhinted())
            && power_set == toughness_set
            && describe_until(&set_base_pt.duration).trim().is_empty()
        {
            let subject = describe_choose_spec(&set_base_pt.target);
            return format!(
                "{}'s power becomes {} and its toughness becomes their total toughness",
                subject.trim(),
                describe_value(&set_base_pt.power)
            );
        }
        if set_base_pt.power.unhinted() == set_base_pt.toughness.unhinted()
            && let Some(where_x) = describe_where_x_basis(&set_base_pt.power)
        {
            return format!(
                "{} has base power and toughness X/X {}, where X is {where_x}",
                describe_choose_spec(&set_base_pt.target),
                describe_until(&set_base_pt.duration)
            );
        }
        return format!(
            "{} has base power and toughness {} {}",
            describe_choose_spec(&set_base_pt.target),
            describe_base_power_toughness_pair(&set_base_pt.power, &set_base_pt.toughness),
            describe_until(&set_base_pt.duration)
        );
    }
    if let Some(modify_pt_all) =
        effect.downcast_ref::<crate::effects::ModifyPowerToughnessAllEffect>()
    {
        // "creatures you control get +1/+1 for each basic land type among
        // lands you control until end of turn" (Tromp the Domains).
        if let Some(for_each_text) =
            describe_basic_land_type_pt_for_each(&modify_pt_all.power, &modify_pt_all.toughness)
        {
            return format!(
                "{} get {for_each_text} {}",
                describe_object_filter_with_fixed_pt_shorthand(&modify_pt_all.filter),
                describe_until(&modify_pt_all.duration)
            );
        }
        return format!(
            "{} get {}/{} {}",
            describe_object_filter_with_fixed_pt_shorthand(&modify_pt_all.filter),
            describe_signed_value(&modify_pt_all.power),
            describe_toughness_delta_with_power_context(
                &modify_pt_all.power,
                &modify_pt_all.toughness,
            ),
            describe_until(&modify_pt_all.duration)
        );
    }
    if let Some(modify_pt_each) =
        effect.downcast_ref::<crate::effects::ModifyPowerToughnessForEachEffect>()
    {
        let target_text = describe_choose_spec(&modify_pt_each.target);
        let gets_verb = if choose_spec_is_plural(&modify_pt_each.target) {
            "get"
        } else {
            "gets"
        };
        // "for each of its colors": the count reads the pumped object.
        let each_text = match modify_pt_each.count.unhinted() {
            Value::ColorsOf(spec) if **spec == modify_pt_each.target => {
                "of its colors".to_string()
            }
            _ => describe_create_for_each_count(&modify_pt_each.count)
                .unwrap_or_else(|| describe_value(&modify_pt_each.count)),
        };
        let additional = if value_has_surface_hint(
            &modify_pt_each.count,
            ValueSurfaceHint::AdditionalPowerToughnessModifier,
        ) {
            "an additional "
        } else {
            ""
        };
        let power = describe_signed_i32(modify_pt_each.power_per);
        let toughness = describe_signed_i32(modify_pt_each.toughness_per);
        let duration = describe_until(&modify_pt_each.duration);
        if modify_pt_each
            .count
            .has_surface_hint(ValueSurfaceHint::CardsDiscardedThisWay)
            || modify_pt_each
                .count
                .has_surface_hint(ValueSurfaceHint::DurationBeforeForEach)
        {
            return format!(
                "{target_text} {gets_verb} {additional}{power}/{toughness} {duration} for each {each_text}"
            );
        }
        return format!(
            "{target_text} {gets_verb} {additional}{power}/{toughness} for each {each_text} {duration}"
        );
    }
    if let Some(bid_life) = effect.downcast_ref::<crate::effects::BidLifeEffect>() {
        let opening = match bid_life.starting_bid {
            crate::effects::LifeBidStart::Fixed(amount) => amount.to_string(),
            crate::effects::LifeBidStart::ControllerChooses => "any number".to_string(),
        };
        let Some(target) = &bid_life.target else {
            let reward = bid_life
                .winner_effects
                .iter()
                .map(|effect| {
                    // Winner effects run with the high bidder as their
                    // "you", so they keep a stated subject to conjugate.
                    let text = with_stated_controller_subject(|| describe_effect(effect));
                    let text = text.trim().trim_end_matches('.');
                    let mut chars = text.chars();
                    chars.next().map_or_else(String::new, |first| {
                        first.to_lowercase().collect::<String>() + chars.as_str()
                    })
                })
                .collect::<Vec<_>>()
                .join(" and ");
            // "You and target spell's controller bid life. ... If you win
            // the bidding, counter that spell." (Mages' Contest)
            if let Some(opponent) = &bid_life.opponent {
                let opponent = describe_player_filter(opponent);
                let reward = if bid_life.controller_must_win {
                    format!(" If you win the bidding, {reward}.")
                } else if reward.is_empty() {
                    String::new()
                } else {
                    format!(" The high bidder {reward}.")
                };
                return format!(
                    "You and {opponent} bid life. You start the bidding with a bid of {opening}. In turn order, each player may top the high bid. The bidding ends if the high bid stands. The high bidder loses life equal to the high bid.{reward}"
                );
            }
            // Winner effects run with the high bidder as their "you": "The
            // high bidder ... and draws four cards" (Pain's Reward).
            let reward = match reward.strip_prefix("you ") {
                Some(rest) if !rest.contains(" and you ") => {
                    let (verb, tail) = rest.split_once(' ').unwrap_or((rest, ""));
                    let verb = if verb.ends_with('s')
                        || verb.ends_with("sh")
                        || verb.ends_with("ch")
                        || verb.ends_with('x')
                    {
                        format!("{verb}es")
                    } else {
                        format!("{verb}s")
                    };
                    if tail.is_empty() { verb } else { format!("{verb} {tail}") }
                }
                _ => reward,
            };
            return format!(
                "Each player may bid life. You start the bidding with a bid of {opening}. In turn order, each player may top the high bid. The bidding ends if the high bid stands. The high bidder loses life equal to the high bid and {reward}"
            );
        };
        let target = describe_choose_spec(target);
        let starting_bid = opening;
        return format!(
            "Each player may bid life for control of {target}. You start the bidding with a bid of {starting_bid}. In turn order, each player may top the high bid. The bidding ends if the high bid stands. The high bidder loses life equal to the high bid and gains control of the creature. This effect lasts indefinitely"
        );
    }
    if let Some(gain_control) = effect.downcast_ref::<crate::effects::GainControlEffect>() {
        return format!(
            "Gain control of {} {}",
            describe_choose_spec(&gain_control.target),
            describe_until(&gain_control.duration)
        );
    }
    if let Some(exchange_control) = effect.downcast_ref::<crate::effects::ExchangeControlEffect>() {
        let permanent1 = describe_choose_spec(&exchange_control.permanent1);
        let permanent2 = describe_choose_spec(&exchange_control.permanent2);
        if exchange_control.shared_type
            == Some(crate::effects::SharedTypeConstraint::CardType)
            && exchange_control.permanent1.is_target()
            && exchange_control.permanent1.is_single()
            && exchange_control.permanent2.is_target()
            && exchange_control.permanent2.is_single()
            && permanent1.starts_with("target ")
            && permanent1.contains(" or ")
            && (permanent2 == "another target permanent"
                || permanent2 == "target permanent an opponent controls")
        {
            return format!(
                "Exchange control of {permanent1} and {permanent2} that shares one of those types with it"
            );
        }
        let shared_suffix = match exchange_control.shared_type {
            Some(crate::effects::SharedTypeConstraint::CardType) => " that share a card type",
            Some(crate::effects::SharedTypeConstraint::PermanentType) => {
                " that share a permanent type"
            }
            None => "",
        };
        if exchange_control.permanent1.is_target() && !exchange_control.permanent1.is_single() {
            return format!(
                "Exchange control of {}{shared_suffix}",
                permanent1
            );
        }
        return format!(
            "Exchange control of {permanent1} and {permanent2}{shared_suffix}",
        );
    }
    if let Some(exchange_text_boxes) =
        effect.downcast_ref::<crate::effects::ExchangeTextBoxesEffect>()
    {
        if exchange_text_boxes.include_source {
            return format!("Exchange this creature's text box and {}'s", describe_choose_spec(&exchange_text_boxes.target));
        }
        return format!(
            "Exchange the text boxes of {}",
            describe_choose_spec(&exchange_text_boxes.target)
        );
    }
    if let Some(exchange_zones) = effect.downcast_ref::<crate::effects::ExchangeZonesEffect>() {
        return format!(
            "Exchange {} {} and {}",
            describe_possessive_player_filter(&exchange_zones.player),
            exchange_zones.zone1,
            exchange_zones.zone2
        );
    }
    if let Some(transform) = effect.downcast_ref::<crate::effects::TransformEffect>() {
        return format!("Transform {}", describe_transform_target(&transform.target));
    }
    if let Some(linked) = effect.downcast_ref::<crate::effects::LinkExiledCardsEffect>() {
        return format!("Link {} to {} under the {} relationship", describe_choose_spec(&linked.cards), describe_choose_spec(&linked.host), linked.relationship);
    }
    if let Some(linked)=effect.downcast_ref::<crate::effects::CreateLinkedFaceTokenEffect>() {
        return format!("If this permanent's back face is a {}, create a token that's a copy of its back face attached to {}",linked.required_subtype,describe_choose_spec(&linked.attached_to));
    }
    if let Some(merge)=effect.downcast_ref::<crate::effects::MergePermanentsEffect>() {
        let mut text=format!("Merge {} with {}",merge.incoming.description(),merge.host.description());
        if merge.choose_top{text.push_str(", choosing which is on top");}
        match (merge.transfer_counters,merge.transfer_attachments){
            (true,true)=>text.push_str(" and moving all counters and attachments to the merged permanent"),
            (true,false)=>text.push_str(" and moving all counters to the merged permanent"),
            (false,true)=>text.push_str(" and moving all attachments to the merged permanent"),_=>{},
        }
        return text;
    }
    if let Some(meld) = effect.downcast_ref::<crate::effects::MeldEffect>() {
        let result_name = meld
            .result_name
            .split_whitespace()
            .map(capitalize_first)
            .collect::<Vec<_>>()
            .join(" ");
        let mut text = format!("Exile them, then meld them into {result_name}");
        if meld.enters_tapped && meld.enters_attacking {
            text.push_str(". It enters tapped and attacking");
        }
        return text;
    }
    if let Some(convert) = effect.downcast_ref::<crate::effects::ConvertEffect>() {
        return format!("Convert {}", describe_transform_target(&convert.target));
    }
    if let Some(flip) = effect.downcast_ref::<crate::effects::FlipEffect>() {
        return format!("Flip {}", describe_flip_target(&flip.target));
    }
    if let Some(tagged) = effect.downcast_ref::<crate::effects::TaggedEffect>() {
        return describe_effect(&tagged.effect);
    }
    if let Some(tag_all) = effect.downcast_ref::<crate::effects::TagAllEffect>() {
        if is_implicit_reference_tag(tag_all.tag.as_str()) {
            return describe_effect(&tag_all.effect);
        }
        return format!(
            "Tag all affected objects as '{}' then {}",
            tag_all.tag.as_str(),
            describe_effect(&tag_all.effect)
        );
    }
    if let Some(tag_triggering) = effect.downcast_ref::<crate::effects::TagTriggeringObjectEffect>()
    {
        if is_implicit_reference_tag(tag_triggering.tag.as_str()) {
            return String::new();
        }
        return format!(
            "Tag the triggering object as '{}'",
            tag_triggering.tag.as_str()
        );
    }
    if let Some(tag_blockers) = effect.downcast_ref::<crate::effects::TagTriggeringBlockersEffect>()
    {
        if is_implicit_reference_tag(tag_blockers.tag.as_str()) {
            return String::new();
        }
        return format!(
            "Tag the triggering blockers as '{}'",
            tag_blockers.tag.as_str()
        );
    }
    if let Some(tag_attacker) =
        effect.downcast_ref::<crate::effects::TagTriggeringAttackerEffect>()
    {
        if is_implicit_reference_tag(tag_attacker.tag.as_str()) {
            return String::new();
        }
        return format!(
            "Tag the triggering attacker as '{}'",
            tag_attacker.tag.as_str()
        );
    }
    if let Some(tag_other) =
        effect.downcast_ref::<crate::effects::TagOtherBlockParticipantEffect>()
    {
        if is_implicit_reference_tag(tag_other.tag.as_str()) {
            return String::new();
        }
        return format!(
            "Tag the other participant in the triggering block event as '{}'",
            tag_other.tag.as_str()
        );
    }
    if let Some(tag_damage_target) =
        effect.downcast_ref::<crate::effects::TagTriggeringDamageTargetEffect>()
    {
        if is_implicit_reference_tag(tag_damage_target.tag.as_str()) {
            return String::new();
        }
        return format!(
            "Tag the triggering damaged object as '{}'",
            tag_damage_target.tag.as_str()
        );
    }
    if let Some(link)=effect.downcast_ref::<crate::effects::LinkObjectsToGroupEffect>() {
        return link.groups.iter().map(|group|{
            let owner=group.owner.as_ref().map(|owner|format!(" under {}",describe_choose_spec(owner))).unwrap_or_default();
            let rule=if group.combat_together{if group.owner.is_some(){" so all members attack and block if any member or the owner does, if able"}else{" so all members attack and block if any member does, if able"}}else{""};
            format!("Group {}{owner}{rule}",describe_choose_spec(&group.subjects))
        }).collect::<Vec<_>>().join(". ");
    }
    // The spliced-card capture is an invisible binding; the instruction that
    // reads it ("a card spliced onto that spell") carries the surface.
    if effect
        .downcast_ref::<crate::effects::TagSplicedCardsEffect>()
        .is_some()
        || effect
            .downcast_ref::<crate::effects::TagLastDamageSourceEffect>()
            .is_some()
    {
        return String::new();
    }
    if let Some(tag_attached) = effect.downcast_ref::<crate::effects::TagAttachedToSourceEffect>() {
        if matches!(tag_attached.tag.as_str(), "enchanted" | "equipped") {
            return String::new();
        }
        return format!(
            "Tag the object attached to this source as '{}'",
            tag_attached.tag.as_str()
        );
    }
    if let Some(roll_die) = effect.downcast_ref::<crate::effects::RollDieEffect>() {
        let player = describe_player_filter(&roll_die.player);
        let die_text = roll_die
            .die_text
            .clone()
            .unwrap_or_else(|| format!("d{}", roll_die.sides));
        let die_text = if die_text == format!("{}-sided die", roll_die.sides) {
            small_number_word(roll_die.sides)
                .map(|number| format!("{number}-sided die"))
                .unwrap_or(die_text)
        } else { die_text };
        let arithmetic = roll_die.result_modifier.as_ref().map(|modifier| {
            let operation = match modifier {
                ironsmith_core::effect::DieResultModifier::Add(_) => "add",
                ironsmith_core::effect::DieResultModifier::Subtract(_) => "subtract",
            };
            format!(" and {operation} {}", describe_value(modifier.value()))
        }).unwrap_or_default();
        if player == "you" {
            return format!("Roll a {die_text}{arithmetic}");
        }
        return format!(
            "{player} {} a {die_text}{arithmetic}",
            player_verb(&player, "roll", "rolls"),
        );
    }
    if let Some(roll_dice) = effect.downcast_ref::<crate::effects::RollDiceChooseResultEffect>() {
        let player = describe_player_filter(&roll_dice.player);
        let die_text = roll_dice
            .die_text
            .clone()
            .unwrap_or_else(|| format!("d{}", roll_dice.sides));
        let authored_sided_dice = roll_dice.die_text.as_deref()
            .and_then(|text| text.strip_suffix("-sided dice"))
            .and_then(|sides| sides.parse::<u32>().ok())
            .filter(|sides| *sides == roll_dice.sides);
        let die_text = if authored_sided_dice.is_some() {
            format!("{}-sided dice", small_number_word(roll_dice.sides)
                .unwrap_or_else(|| roll_dice.sides.to_string()))
        } else if die_text == format!("{}-sided die", roll_dice.sides) {
            small_number_word(roll_dice.sides)
                .map(|number| format!("{number}-sided die"))
                .unwrap_or(die_text)
        } else {
            die_text
        };
        let count = if authored_sided_dice.is_some() {
            small_number_word(roll_dice.count).unwrap_or_else(|| roll_dice.count.to_string())
        } else {
            match roll_dice.count {
                1 => "one".to_string(),
                2 => "two".to_string(),
                n => n.to_string(),
            }
        };
        if roll_dice.in_order {
            // "Roll a six-sided die twice": ordered first and second results.
            let times = match roll_dice.count {
                2 => "twice".to_string(),
                n => format!("{n} times"),
            };
            if player == "you" {
                return format!("Roll a {die_text} {times}");
            }
            return format!(
                "{player} {} a {die_text} {times}",
                player_verb(&player, "roll", "rolls"),
            );
        }
        if roll_dice.total {
            // "Roll X d6" / "Roll two six-sided dice": the result is the total.
            let count = roll_dice
                .count_value
                .as_ref()
                .map(describe_value)
                .unwrap_or(count);
            let die_text = match die_text.strip_suffix(" die") {
                Some(stem) if count != "one" => format!("{stem} dice"),
                _ => die_text,
            };
            if player == "you" {
                return format!("Roll {count} {die_text}");
            }
            return format!(
                "{player} {} {count} {die_text}",
                player_verb(&player, "roll", "rolls"),
            );
        }
        if roll_dice.ignore_lower
            && let Some(ironsmith_core::Value::PlayersBeingAttacked) =
                roll_dice.count_value.as_ref().map(|value| value.unhinted())
        {
            // "roll a d20 for each player being attacked and ignore all but
            // the highest roll" (Iron Mastiff).
            let verb = if player == "you" {
                "Roll".to_string()
            } else {
                format!("{player} {}", player_verb(&player, "roll", "rolls"))
            };
            return format!(
                "{verb} a {die_text} for each player being attacked and ignore all but the highest roll"
            );
        }
        if roll_dice.ignore_lower {
            if player == "you" {
                return format!("Roll {count} {die_text} and ignore the lower roll");
            }
            return format!(
                "{player} {} {count} {die_text} and ignores the lower roll",
                player_verb(&player, "roll", "rolls"),
            );
        }
        if player == "you" {
            return format!("Roll {count} {die_text} and choose one result");
        }
        return format!(
            "{player} {} {count} {die_text} and chooses one result",
            player_verb(&player, "roll", "rolls"),
        );
    }
    if let Some(flip_coin) = effect.downcast_ref::<crate::effects::FlipCoinEffect>() {
        let player = describe_player_filter(&flip_coin.player);
        let (actor, pronoun) = if player == "you" { ("Flip".to_string(), "you") } else { (format!("{player} flips"), "they") };
        // A count read back from the preceding "choose a number" is that
        // instruction's anaphor ("Flip that many coins").
        let describe_count = |count: &Value| match count.unhinted() {
            Value::PendingPriorEffectMetric(query) | Value::PriorEffectMetric { query, .. }
                if query.action == Some(crate::effect::PriorEffectAction::ChosenNumber)
                    && query.metric == crate::effect::EffectMetric::Count => "that many".to_string(),
            _ => describe_value(count),
        };
        let mut instruction = if flip_coin.opponent_results.is_some() {
            if player == "you" { "Flip a coin for each opponent you have".into() }
                else { format!("{player} flips a coin for each opponent they have") }
        } else if flip_coin.repeat_until_loss {
            match flip_coin.stop_condition {
                Some(ironsmith_core::CoinFlipStopCondition::ChooseToStop) => format!("{actor} a coin until {pronoun} lose a flip or choose to stop flipping"),
                Some(ironsmith_core::CoinFlipStopCondition::CountReached) => format!("{actor} a coin {} times or until {pronoun} lose a flip, whichever comes first", flip_coin.count_value.as_ref().map(describe_count).unwrap_or_else(|| flip_coin.count.to_string())),
                None => format!("{actor} a coin until {pronoun} lose a flip"),
            }
        } else if let Some(count) = &flip_coin.count_value {
            format!("{actor} {} coins", describe_count(count))
        } else if flip_coin.count != 1 {
            format!("{actor} {} coins", small_number_word(flip_coin.count).unwrap_or_else(|| flip_coin.count.to_string()))
        } else {
            format!("{actor} a coin")
        };
        if flip_coin.loss_action == Some(ironsmith_core::CoinFlipLossAction::StopResolution) {
            instruction.push_str(&format!(". If {pronoun} lose a flip, this spell has no effect"));
        }
        return instruction;
    }
    if effect
        .downcast_ref::<crate::effects::TagMatchingObjectsEffect>()
        .is_some()
    {
        return String::new();
    }
    if let Some(with_id) = effect.downcast_ref::<crate::effects::WithIdEffect>() {
        return describe_effect(&with_id.effect);
    }
    if let Some(repeat) = effect.downcast_ref::<crate::effects::RepeatProcessEffect>()
        && !repeat.choice_history.is_empty()
    {
        // Later rounds exclude earlier rounds' choices.
        let body = describe_effect_list(&repeat.effects);
        let body = body.trim().trim_end_matches('.');
        let gate = if repeat.predicate == EffectPredicate::Happened {
            "If you do, repeat"
        } else {
            "Repeat"
        };
        return format!(
            "{body}. {gate} this process except that a card already chosen this way can't be chosen"
        );
    }
    if let Some(repeat) = effect.downcast_ref::<crate::effects::RepeatProcessEffect>() {
        let mut gate = repeat.effects.last();
        while let Some(inner) = gate.and_then(|effect| effect.transparent_child_effect()) {
            gate = Some(inner);
        }
        if let Some(gate) = gate.and_then(|effect| effect.downcast_ref::<crate::effects::ConditionalEffect>())
            && gate.capture_condition_result
        {
            let body = describe_effect_list(&repeat.effects[..repeat.effects.len() - 1]);
            let branch = describe_effect_list(&gate.if_true);
            let continuation = if branch.trim().is_empty() {
                "repeat this process".to_string()
            } else {
                format!("{} and repeat this process", branch.trim().trim_end_matches('.'))
            };
            return format!("{}. If {}, {}", body.trim().trim_end_matches('.'),
                describe_condition(&gate.condition), continuation);
        }
        if let Some(rendered) = describe_prior_result_action_and_repeat_process(repeat) {
            return rendered;
        }
        if let Some(rendered) =
            describe_starting_each_player_optional_repeat_process(repeat)
        {
            return rendered;
        }
        if let Some(rendered) = describe_coin_flip_unless_payment_repeat_process(repeat) {
            return rendered;
        }
        if let Some(rendered) = describe_paired_face_coin_repeat_process(repeat) {
            return rendered;
        }
        if let Some(rendered) = describe_clash_repeat_process(repeat) {
            return rendered;
        }
        if let Some(rendered) = render_iterative_library_repeat_process(repeat) {
            return rendered;
        }
        let body = describe_effect_list(&repeat.effects);
        let body = body.trim().trim_end_matches('.');
        if body.is_empty() {
            return "Repeat this process".to_string();
        }
        if body.ends_with("may repeat this process any number of times")
            || body.ends_with("You may repeat this process any number of times")
            || body.ends_with("you may repeat this process any number of times")
            || body.ends_with("You may repeat this process")
            || body.ends_with("you may repeat this process")
            // A die table's repeat prompt is its re-roll ("You may roll
            // again", Delina, Wild Mage); the loop is already stated.
            || body.ends_with("You may roll again")
        {
            return body.to_string();
        }
        if body.contains("If you do,") || body.contains("if you do,") {
            return format!("{body} and repeat this process");
        }
        // A repeated optional payment is authored as one clause ("you may pay
        // {1}{W} any number of times"), not as a payment plus a repeat step.
        if (body.starts_with("You may pay ") || body.starts_with("you may pay "))
            && !body.contains(". ")
        {
            // "you may pay {G} up to three times" (Tranquil Frillback).
            if let Some(max) = repeat.max_iterations {
                let count = match max {
                    1 => "once".to_string(),
                    2 => "twice".to_string(),
                    n => format!(
                        "{} times",
                        ironsmith_core::cardinal_word(n).unwrap_or_else(|| n.to_string())
                    ),
                };
                return format!("{body} up to {count}");
            }
            return format!("{body} any number of times");
        }
        // An optional body only loops when taken; oracle spells the gate.
        if body.starts_with("You may ") || body.starts_with("you may ") {
            return format!("{body}. If you do, repeat this process");
        }
        if matches!(
            repeat.predicate,
            EffectPredicate::PriorEffectResult(_) | EffectPredicate::ResultObjectsMatch { .. } | EffectPredicate::AffectedObjectsShare { .. }
        ) {
            return format!(
                "{body}. If {}, repeat this process",
                describe_effect_predicate(&repeat.predicate)
            );
        }
        if repeat.predicate == EffectPredicate::Happened {
            return format!("{body}. If you do, repeat this process");
        }
        return format!("{body}. Repeat this process");
    }
    if let Some(prompt) = effect.downcast_ref::<crate::effects::RepeatProcessPromptEffect>() {
        return if let Some(player) = &prompt.decider {
            format!("{} may repeat this process any number of times", describe_player_filter(player))
        } else {
            prompt.description().to_string()
        };
    }
    if effect.downcast_ref::<crate::effects::TagPlayersEffect>().is_some() {
        return String::new();
    }
    // Keeping a spell's choices is bookkeeping for a later copy; the
    // instruction that exiles it carries the authored words.
    if effect
        .downcast_ref::<crate::effects::RetainSpellChoicesEffect>()
        .is_some()
    {
        return String::new();
    }
    if effect
        .downcast_ref::<crate::effects::PutRetainedSpellCopyOntoStackEffect>()
        .is_some()
    {
        return "the player puts it onto the stack as a copy of the original spell".to_string();
    }
    if let Some(roll) = effect.downcast_ref::<crate::effects::RollDieKeepHighestPlayersEffect>() {
        return format!("Each player rolls a d{}", roll.sides);
    }
    if effect
        .downcast_ref::<crate::effects::KeepGreatestManaValuePlayersEffect>()
        .is_some()
    {
        return "If two or more players' cards are tied for greatest, the tied players repeat this process until the tie is broken".to_string();
    }
    if let Some(unblock) =
        effect.downcast_ref::<crate::effects::UnblockSoleBlockedAttackersEffect>()
    {
        let blocker = if matches!(unblock.blocker.base(), ChooseSpec::Source) {
            "this"
        } else {
            "that"
        };
        return format!(
            "Creatures it was blocking that had become blocked by only {blocker} creature this combat become unblocked"
        );
    }
    if let Some(block) = effect.downcast_ref::<crate::effects::BlockAttackerOfChoiceEffect>() {
        let blocker = match block.blocker.base() {
            ChooseSpec::Tagged(_) => "it".to_string(),
            ChooseSpec::Source => "this creature".to_string(),
            _ => describe_choose_spec(&block.blocker),
        };
        let attackers = with_indefinite_article(&block.attackers.description());
        return if block.optional {
            format!("You may have {blocker} block {attackers} of your choice")
        } else {
            // "then it blocks an attacking creature of your choice"
            // (Balduvian Warlord).
            let verb = if blocker == "it" || blocker.starts_with("this ") {
                "blocks"
            } else {
                "block"
            };
            format!("{} {verb} {attackers} of your choice", capitalize_first(&blocker))
        };
    }
    if let Some(reveal) =
        effect.downcast_ref::<crate::effects::RevealSourceInHandUntilOwnersNextTurnEffect>()
    {
        return if reveal.cant_play {
            "Until that player's next turn, that player plays with that card revealed in their hand and can't play it".to_string()
        } else {
            "Until that player's next turn, that player plays with that card revealed in their hand".to_string()
        };
    }
    if let Some(reveal) = effect.downcast_ref::<crate::effects::PlayWithHandRevealedEffect>() {
        let subject = describe_player_filter(&reveal.player);
        let (verb, possessive) = match reveal.player {
            PlayerFilter::You => ("play", "your"),
            PlayerFilter::Opponent | PlayerFilter::Any => ("play", "their"),
            _ => ("plays", "their"),
        };
        return match reveal.duration {
            ironsmith_core::HandRevealDuration::ThisTurn => {
                format!("This turn, {subject} {verb} with {possessive} hand revealed")
            }
            ironsmith_core::HandRevealDuration::WhileSourceOnBattlefield => format!(
                "{subject} {verb} with {possessive} hand revealed for as long as this creature remains on the battlefield"
            ),
        };
    }
    if let Some(exchange) = effect.downcast_ref::<crate::effects::ExchangeBlocksEffect>() {
        if exchange.between_attackers {
            return "If each of those creatures could be blocked by all creatures that the other is blocked by, each creature that's blocking exactly one of those attacking creatures stops blocking it and is blocking the other attacking creature".to_string();
        }
        return "If each of those creatures could block all creatures that the other is blocking, remove both of them from combat. Each one then blocks all creatures the other was blocking".to_string();
    }
    if let Some(reselect) = effect.downcast_ref::<crate::effects::ReselectAttackTargetEffect>()
        && let Some(player) = &reselect.among_attacked_by
    {
        let player = describe_player_filter(player);
        let subject = match reselect.target.base() {
            ChooseSpec::Tagged(_) | ChooseSpec::Source => "it".to_string(),
            _ => describe_choose_spec(&reselect.target),
        };
        return format!(
            "choose a player or planeswalker {player} is attacking. {} is attacking that player or planeswalker",
            capitalize_first(&subject)
        );
    }
    if let Some(reselect) = effect.downcast_ref::<crate::effects::ReselectAttackTargetEffect>()
        && reselect.enters_combat
        && let Some(player) = &reselect.attacked_player
    {
        let subject = match reselect.target.base() {
            ChooseSpec::Tagged(_) => "it's".to_string(),
            _ => format!("{} is", describe_choose_spec(&reselect.target)),
        };
        return format!("{subject} attacking {}", describe_player_filter(player));
    }
    if let Some(reselect) = effect.downcast_ref::<crate::effects::ReselectAttackTargetEffect>()
        && let Some(player) = &reselect.attacked_player
    {
        return format!(
            "{} are now attacking {}",
            describe_choose_spec(&reselect.target),
            describe_player_filter(player)
        );
    }
    if let Some(reselect) = effect.downcast_ref::<crate::effects::ReselectAttackTargetEffect>()
        && reselect.enters_combat && reselect.attacked_player.is_none() && reselect.among_attacked_by.is_none()
    {
        return format!("{} is attacking",describe_choose_spec(&reselect.target));
    }
    if let Some(reselect) = effect.downcast_ref::<crate::effects::ReselectAttackTargetEffect>() {
        let choices = if reselect.players_only { "player" } else { "player or permanent" };
        return format!(
            "Reselect which {choices} {} is attacking",
            describe_choose_spec(&reselect.target)
        );
    }
    if let Some(turn_face_down) = effect.downcast_ref::<crate::effects::TurnFaceDownEffect>() {
        return format!("Turn {} face down", describe_choose_spec(&turn_face_down.target));
    }
    if let Some(turn_face_up) = effect.downcast_ref::<crate::effects::TurnFaceUpEffect>() {
        if matches!(&turn_face_up.target, ChooseSpec::SurfaceHinted { .. }) {
            return format!("Turn {} face up", describe_choose_spec(&turn_face_up.target));
        }
        let target = match turn_face_up.target.base() {
            ChooseSpec::Tagged(tag) if tag.as_str() == crate::tag::SOURCE_EXILED_TAG => {
                "the exiled card".to_string()
            }
            ChooseSpec::Tagged(_) => "it".to_string(),
            _ => describe_choose_spec(&turn_face_up.target),
        };
        return format!("Turn {target} face up");
    }
    if let Some(retain) = effect.downcast_ref::<crate::effects::RetainManaUntilEndOfTurnEffect>() {
        if let Some(color) = retain.color {
            let player = describe_player_filter(&retain.player);
            let verb = if player == "you" || player == "they" { "don't" } else { "doesn't" };
            return format!(
                "Until end of turn, {player} {verb} lose unspent {} mana as steps and phases end",
                color.name().to_ascii_lowercase()
            );
        }
        return match retain.player {
            PlayerFilter::You => {
                "Until end of turn, you don't lose this mana as steps and phases end".to_string()
            }
            PlayerFilter::IteratedPlayer => {
                "Until end of turn, they don't lose this mana as steps and phases end".to_string()
            }
            _ => "Until end of turn, mana doesn't empty as steps and phases end".to_string(),
        };
    }
    if let Some(conditional) = effect.downcast_ref::<crate::effects::ConditionalEffect>() {
        if let Some(rendered) = describe_surviving_chosen_count_search(conditional) { return rendered; }
        if let Some(rendered) = describe_linked_exile_may_put_else_hand(conditional) { return rendered; }
        // "If it doesn't have suspend, it gains suspend" (The Eleventh
        // Doctor): the object tested for suspend is the object granted it.
        if let crate::effect::Condition::Not(inner) = &conditional.condition
            && let crate::effect::Condition::TaggedObjectMatches(tag, _) = inner.as_ref()
            && condition_is_tagged_object_without_suspend(&conditional.condition, tag)
            && conditional.if_false.is_empty()
            && let [grant] = conditional.if_true.as_slice()
            && let Some(apply) = unwrap_basic_tag_wrappers(grant)
                .downcast_ref::<crate::effects::ApplyContinuousEffect>()
            && apply_grants_suspend_to_tag(apply, tag)
        {
            return "If it doesn't have suspend, it gains suspend".to_string();
        }
        // "If they lost life this turn, they reveal their hand, you choose a
        // nonland card from it, and they discard that card. Otherwise, they
        // discard a card." (Thought-Stalker Warlock): one coordinated
        // reveal/choose/discard sentence about the declared player.
        if conditional.surface == ironsmith_core::ConditionalSurface::LeadingIf
            && let [revealed_branch] = conditional.if_true.as_slice()
            && let Some(sequence) = revealed_branch.downcast_ref::<crate::effects::SequenceEffect>()
            && sequence.surface == ironsmith_core::SequenceSurface::Coordinated
            && sequence.result_label.is_none()
            && let [reveal, choose, discard] = sequence.effects.as_slice()
            && let Some(reveal) = reveal.downcast_ref::<crate::effects::LookAtHandEffect>()
            && reveal.reveal
            && let ChooseSpec::Player(revealer @ PlayerFilter::AliasedTarget(_)) = &reveal.target
            && let Some(choose) = choose.downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && choose.chooser == PlayerFilter::You
            && choose.zone == Some(Zone::Hand)
            && choose.count.is_single()
            && !choose.is_search
            && choose.filter.owner.as_ref() == Some(revealer)
            && let Some(discard) = discard.downcast_ref::<crate::effects::DiscardEffect>()
            && discard.player == *revealer
            && discard.count == Value::Fixed(1)
            && !discard.random
            && !discard.any_number
            && discard.card_filter.as_ref().is_some_and(|filter| {
                filter.tagged_constraints.iter().any(|constraint| {
                    constraint.tag == choose.tag
                        && constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
                })
            })
        {
            let mut noun_filter = choose.filter.clone();
            noun_filter.zone = None;
            noun_filter.owner = None;
            noun_filter.tagged_constraints.clear();
            let noun = noun_filter.description();
            let noun = with_indefinite_article(strip_leading_article(&noun).trim());
            let mut rendered = format!(
                "If {}, they reveal their hand, you choose {noun} from it, and they discard that card",
                describe_condition(&conditional.condition)
            );
            match conditional.if_false.as_slice() {
                [] => {}
                [otherwise] if otherwise
                    .downcast_ref::<crate::effects::DiscardEffect>()
                    .is_some_and(|otherwise| {
                        otherwise.player == *revealer
                            && otherwise.count == Value::Fixed(1)
                            && !otherwise.random
                            && !otherwise.any_number
                            && otherwise.card_filter.is_none()
                    }) =>
                {
                    rendered.push_str(". Otherwise, they discard a card");
                }
                _ => {
                    rendered.push_str(&format!(
                        ". Otherwise, {}",
                        lowercase_first(&describe_effect_list(&conditional.if_false))
                    ));
                }
            }
            return rendered;
        }
        // "its owner may play it. A spell cast by an opponent this way costs
        // {2} more to cast" (Soul Partition): the owner-is-opponent branch
        // differs from the other only by the cost increase.
        if let crate::effect::Condition::TaggedObjectMatches(tag, filter) = &conditional.condition
            && filter.owner == Some(PlayerFilter::Opponent)
            && let ([taxed], [plain]) =
                (conditional.if_true.as_slice(), conditional.if_false.as_slice())
            && let Some(taxed) = taxed.downcast_ref::<crate::effects::GrantPlayTaggedEffect>()
            && let Some(plain) = plain.downcast_ref::<crate::effects::GrantPlayTaggedEffect>()
            && taxed.tag == *tag
            && plain.tag == *tag
            && plain.spell_cost_increase.is_none()
            && let Some(cost) = taxed.spell_cost_increase.as_ref()
            && {
                let mut untaxed = taxed.clone();
                untaxed.spell_cost_increase = None;
                untaxed == *plain
            }
        {
            let plain_text = describe_effect(&conditional.if_false[0]);
            if !plain_text.contains(". ") {
                return format!(
                    "{}. A spell cast by an opponent this way costs {} more to cast",
                    plain_text.trim_end_matches('.'),
                    cost.to_oracle()
                );
            }
        }
        // "If it's an Equipment, unattach it" (Tamiyo's Compleation): the
        // enchanted permanent named by the preceding instruction.
        if let crate::effect::Condition::TaggedObjectMatches(tag, filter) = &conditional.condition
            && tag.as_str() == "enchanted"
            && conditional.if_false.is_empty()
            && conditional.surface == ironsmith_core::ConditionalSurface::LeadingIf
            && let [subtype] = filter.subtypes.as_slice()
            && {
                let mut rest = filter.clone();
                rest.subtypes.clear();
                rest.union_surface = Default::default();
                rest == ObjectFilter::default()
            }
            && let [unattach] = conditional.if_true.as_slice()
            && let Some(unattach) = unwrap_basic_tag_wrappers(unattach)
                .downcast_ref::<crate::effects::UnattachObjectsEffect>()
            && matches!(unattach.objects.base(), ChooseSpec::Tagged(unattached) if unattached == tag)
        {
            return format!(
                "If it's {}, unattach it",
                with_indefinite_article(&subtype.to_string())
            );
        }
        // "If any of them are suspected, they're no longer suspected"
        // (Eliminate the Impossible): the affected group's suspected members
        // stop being suspected.
        if let crate::effect::Condition::TaggedObjectMatches(tag, filter) = &conditional.condition
            && conditional.if_false.is_empty()
            && filter.suspected
            && {
                let mut rest = filter.clone();
                rest.suspected = false;
                rest == ObjectFilter::default()
            }
            && let [clear] = conditional.if_true.as_slice()
            && let Some(clear) = unwrap_basic_tag_wrappers(clear)
                .downcast_ref::<crate::effects::ClearSuspectedEffect>()
            && matches!(&clear.target, Some(ChooseSpec::Tagged(cleared)) if cleared == tag)
            && tag.as_str().starts_with("pumped_")
        {
            return "If any of them are suspected, they're no longer suspected".to_string();
        }
        // "After the first combat phase this turn, there's an additional
        // combat phase" (Swinging Ship, World at War): the phase-anchored
        // extra phase lowers to "now, if it's that phase; otherwise when it
        // arrives". Both branches run the same program, so it reads as one
        // anchored instruction.
        let phase_anchor = match &conditional.condition {
            crate::effect::Condition::FirstCombatPhaseOfTurn => {
                Some(("After the first combat phase this turn, ", "After this phase, "))
            }
            crate::effect::Condition::SecondMainPhaseOfTurn => Some((
                "After the second main phase this turn, ",
                "After this main phase, ",
            )),
            _ => None,
        };
        if let Some((anchor, current)) = phase_anchor
            && conditional
            .if_true
            .first()
            .is_some_and(|first| first.downcast_ref::<crate::effects::AdditionalPhasesEffect>().is_some())
            && let [deferred] = conditional.if_false.as_slice()
            && deferred
                .downcast_ref::<crate::effects::ScheduleDelayedTriggerEffect>()
                .is_some()
        {
            let body = describe_effect_list(&conditional.if_true);
            if let Some(rest) = body.strip_prefix(current) {
                return format!("{anchor}{rest}");
            }
        }
        // "counter that spell if it has the same mana value as the revealed
        // card" (Counterbalance): a counter gated only on a mana-value match
        // between the countered spell and a revealed card.
        if conditional.if_false.is_empty()
            && let crate::effect::Condition::TaggedObjectMatches(tag, filter) =
                &conditional.condition
            && let [constraint] = filter.tagged_constraints.as_slice()
            && constraint.relation == crate::filter::TaggedOpbjectRelation::SameManaValueAsTagged
            && crate::cards::is_sentence_helper_tag(constraint.tag.as_str(), "revealed")
            && {
                let mut rest = filter.clone();
                rest.tagged_constraints.clear();
                rest == ObjectFilter::default()
            }
            && let [counter_effect] = conditional.if_true.as_slice()
            && let Some(counter) = counter_effect.downcast_ref::<crate::effects::CounterEffect>()
            && counter.exile_permission.is_none()
            && matches!(counter.target.base(), ChooseSpec::Tagged(countered) if countered == tag)
        {
            return "Counter that spell if it has the same mana value as the revealed card"
                .to_string();
        }
        // "the player with the highest life total wins the game. If two or
        // more players are tied for highest life total, the game is a draw."
        // (Celestial Convergence)
        if let crate::effect::Condition::ValueComparison {
            left,
            operator: crate::effect::ValueComparisonOperator::GreaterThanOrEqual,
            right,
        } = &conditional.condition
            && matches!(left.unhinted(), Value::CountPlayers(PlayerFilter::MostLifeTied))
            && matches!(right.unhinted(), Value::Fixed(2))
            && let [draw] = conditional.if_true.as_slice()
            && draw.downcast_ref::<crate::effects::DrawTheGameEffect>().is_some()
            && let [win] = conditional.if_false.as_slice()
            && win
                .downcast_ref::<crate::effects::WinTheGameEffect>()
                .is_some_and(|win| win.player == PlayerFilter::MostLifeTied)
        {
            return "The player with the highest life total wins the game. If two or more players are tied for highest life total, the game is a draw".to_string();
        }
        // "Counter target spell if it has the same mana value as the
        // discarded card" (Hisoka, Minamo Sensei): the target is gated on a
        // mana-value match with the card discarded to pay the cost.
        if conditional.if_false.is_empty()
            && let crate::effect::Condition::TargetMatches(filter) = &conditional.condition
            && let [constraint] = filter.tagged_constraints.as_slice()
            && constraint.relation == crate::filter::TaggedOpbjectRelation::SameManaValueAsTagged
            && constraint.tag.as_str().starts_with("discard")
            && {
                let mut rest = filter.clone();
                rest.tagged_constraints.clear();
                rest == ObjectFilter::default()
            }
            && let [counter_effect] = conditional.if_true.as_slice()
            && let Some(counter) = counter_effect.downcast_ref::<crate::effects::CounterEffect>()
            && counter.exile_permission.is_none()
            && counter.target.is_target()
        {
            return format!(
                "Counter {} if it has the same mana value as the discarded card",
                describe_choose_spec(&counter.target)
            );
        }
        // "Prevent all combat damage that would be dealt this turn. If this
        // spell's additional cost was paid, this effect doesn't affect combat
        // damage that would be dealt by red creatures." (Undergrowth): the
        // paid branch narrows the same shield to nonred creatures.
        if conditional.surface == ironsmith_core::ConditionalSurface::LeadingIf
            && matches!(
                &conditional.condition,
                crate::effect::Condition::ThisSpellPaidLabel(_)
            )
            && let [narrowed] = conditional.if_true.as_slice()
            && let [unrestricted] = conditional.if_false.as_slice()
            && let Some(base) =
                unrestricted.downcast_ref::<crate::effects::PreventAllCombatDamageEffect>()
            && matches!(base.target, crate::effects::CombatDamagePreventionTarget::All)
            && matches!(base.until, Until::EndOfTurn)
            && let Some(narrow) = narrowed.downcast_ref::<crate::effects::PreventAllDamageEffect>()
            && narrow.damage_filter.combat_only
            && !narrow.protect_source
            && matches!(narrow.until, Until::EndOfTurn)
            && matches!(narrow.target, crate::prevention::PreventionTarget::All)
            && let Some(source) = &narrow.damage_filter.from_source
            && source.card_types.as_slice() == [crate::types::CardType::Creature]
            && !source.excluded_colors.is_empty()
            && {
                let mut rest = source.clone();
                rest.zone = None;
                rest.card_types.clear();
                rest.excluded_colors = crate::color::ColorSet::new();
                rest.union_surface = Default::default();
                rest == ObjectFilter::default()
            }
        {
            let colors = crate::color::Color::ALL
                .iter()
                .filter(|color| source.excluded_colors.contains(**color))
                .map(|color| color.name().to_ascii_lowercase())
                .collect::<Vec<_>>();
            return format!(
                "Prevent all combat damage that would be dealt this turn. If {}, this effect doesn't affect combat damage that would be dealt by {} creatures",
                describe_condition(&conditional.condition),
                join_with_or(&colors)
            );
        }
        // "If you do or if you control another Dinosaur, you gain 3 life."
        // (Armored Kincaller): the same action under a state condition, or
        // else under the earlier optional action having happened.
        if conditional.surface == ironsmith_core::ConditionalSurface::LeadingIf
            && let [when_true] = conditional.if_true.as_slice()
            && let [fallback] = conditional.if_false.as_slice()
            && let Some(if_did) = fallback.downcast_ref::<crate::effects::IfEffect>()
            && if_did.predicate == EffectPredicate::Happened
            && if_did.else_.is_empty()
            && let [when_did] = if_did.then.as_slice()
        {
            let body = describe_effect(when_true);
            if body == describe_effect(when_did) {
                let condition = describe_condition(&conditional.condition);
                let body = lowercase_first(body.trim().trim_end_matches('.'));
                return format!("If you do or if {condition}, {body}");
            }
        }
        if conditional.surface == ironsmith_core::ConditionalSurface::LeadingIf
            && conditional.if_false.is_empty()
            && let crate::effect::Condition::TaggedObjectMatches(tag, filter) =
                &conditional.condition
            && (tag.as_str().starts_with("exiled_")
                || crate::cards::is_sentence_helper_tag(tag.as_str(), "exiled"))
            && filter.card_types == [crate::types::CardType::Creature]
            && filter.excluded_card_types.is_empty()
            && filter.subtypes.is_empty()
            && filter.excluded_subtypes.is_empty()
            && let [returned] = conditional.if_true.as_slice()
            && let Some(returned) = structural_unwrap_render_wrappers(returned)
                .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
            && returned.zone == Zone::Battlefield
            && matches!(
                returned.exiled_with_source_surface.as_ref(),
                Some(ironsmith_core::ExiledWithSourceMoveSurface {
                    subject: ironsmith_core::ExiledWithSourceSubjectSurface::Custom(subject),
                    destination: ironsmith_core::ExiledWithSourceDestinationSurface::ItsOwner,
                    ..
                }) if subject.eq_ignore_ascii_case("each other card")
            )
        {
            let returned = lowercase_first(&describe_effect_list(&conditional.if_true));
            return format!(
                "If a creature is put into exile this way, {returned}",
            );
        }
        if conditional.surface == ironsmith_core::ConditionalSurface::TrailingIf {
            let finish_condition = |mut rendered: String| {
                if !conditional.if_false.is_empty() {
                    rendered.push_str(&format!(". Otherwise, {}", lowercase_first(&describe_effect_list(&conditional.if_false))));
                }
                rendered
            };
            // A trailing condition owns the outer `if ...` surface, but its
            // action branch can still begin with a lowering-only shared target
            // declaration. Fold that declaration before broader clause-list
            // compactors expose it as a separate `Choose target player`
            // sentence.
            let branch_effects = if let [only] = conditional.if_true.as_slice()
                && let Some(sequence) = structural_unwrap_render_wrappers(only)
                    .downcast_ref::<crate::effects::SequenceEffect>()
                && sequence.surface == ironsmith_core::SequenceSurface::Coordinated
            {
                sequence.effects.as_slice()
            } else {
                conditional.if_true.as_slice()
            };
            let effect_text = describe_multi_consumer_synthetic_target_declaration(branch_effects)
            .map(|text| lowercase_first(&text))
            .or_else(|| describe_effect_clause_list(branch_effects))
            .unwrap_or_else(|| describe_effect_list(branch_effects));
            if let crate::effect::Condition::TaggedObjectMatches(tag, filter) = &conditional.condition
                && let [action] = branch_effects
                && let Some(copy) = copy_spell_from_effect(action)
                && matches!(copy.target.base(), ChooseSpec::Tagged(copied) if copied == tag)
                && let Some(relative) = filter.description().strip_prefix("spell that ")
            {
                return finish_condition(format!("{effect_text} if it {relative}"));
            }
            // "You may cast that card ... if it's a spell with mana value less
            // than ..." — the condition inspects the very card the branch
            // casts, so it reads as a present-tense quality of "it" rather
            // than a "was exiled this way" back-reference.
            if let crate::effect::Condition::TaggedObjectMatches(tag, filter) = &conditional.condition
                && let [action] = branch_effects
                && let Some(cast) = structural_unwrap_render_wrappers(action)
                    .downcast_ref::<crate::effects::MayEffect>()
                    .and_then(|may| match may.effects.as_slice() {
                        [inner] => Some(inner),
                        _ => None,
                    })
                    .unwrap_or(action)
                    .downcast_ref::<crate::effects::CastTaggedEffect>()
                && cast.tag == *tag
                && filter.mana_value.is_some()
            {
                let mut quality = filter.clone();
                quality.zone = None;
                // A zone-less filter would default to the "permanent" noun;
                // the cast card is any card ("nonland card", not "nonland
                // permanent card").
                let desc = quality.description_with_default_noun("card");
                let desc = if quality.card_types.is_empty() && !desc.contains(" card") {
                    match desc.split_once(" with ") {
                        Some((head, tail)) => format!("{head} card with {tail}"),
                        None => format!("{desc} card"),
                    }
                } else {
                    desc
                };
                return finish_condition(format!(
                    "{effect_text} if it's {}",
                    with_indefinite_article(strip_leading_article(&desc))
                ));
            }
            // "You may reveal that card if it has three or more colored mana
            // symbols in its mana cost" — the condition inspects the very
            // card the branch reveals, so it reads as a present-tense quality
            // of "it" rather than a "was revealed this way" back-reference.
            if let crate::effect::Condition::TaggedObjectMatches(tag, filter) = &conditional.condition
                && let [action] = branch_effects
                && structural_unwrap_render_wrappers(action)
                    .downcast_ref::<crate::effects::MayEffect>()
                    .and_then(|may| match may.effects.as_slice() {
                        [inner] => Some(inner),
                        _ => None,
                    })
                    .unwrap_or(action)
                    .downcast_ref::<crate::effects::RevealTaggedEffect>()
                    .is_some_and(|reveal| reveal.tag == *tag)
            {
                let mut quality = filter.clone();
                quality.zone = None;
                // A card in a library or hand is never a token.
                quality.nontoken = false;
                let desc = quality.description_with_default_noun("card");
                let desc = strip_leading_article(&desc).to_string();
                if let Some(rest) = desc.strip_prefix("card with ") {
                    return finish_condition(format!("{effect_text} if it has {rest}"));
                }
                let desc = if desc.contains("card") {
                    desc
                } else {
                    match desc.split_once(" with ") {
                        Some((head, tail)) => format!("{head} card with {tail}"),
                        None => format!("{desc} card"),
                    }
                };
                return finish_condition(format!(
                    "{effect_text} if it's {}",
                    with_indefinite_article(&desc)
                ));
            }
            // "Destroy target creature if it has mana value 2 or less" — the
            // condition inspects the pending target of THIS clause's own
            // action, so its tag must read present-tense, not as a
            // "was destroyed this way" back-reference.
            let local_target_filter = match &conditional.condition {
                crate::effect::Condition::TaggedObjectMatches(tag, filter)
                    if tag.as_str().starts_with("destroyed_") =>
                {
                    Some(filter)
                }
                // "Exile target creature if it has mana value 3 or less"
                // (Anoint with Affliction): same pending-target gate.
                crate::effect::Condition::TaggedObjectMatches(tag, filter)
                    if tag.as_str().starts_with("exiled_")
                        && effect_text.starts_with("Exile target ") =>
                {
                    Some(filter)
                }
                crate::effect::Condition::TargetMatches(filter) => Some(filter),
                _ => None,
            };
            if let Some(filter) = local_target_filter {
                let desc = filter.description();
                if let Some(rest) = desc.strip_prefix("permanent with ") {
                    return finish_condition(format!("{effect_text} if it has {rest}"));
                }
                if let Some(rest) = desc.strip_prefix("creature with ") {
                    return finish_condition(format!("{effect_text} if it has {rest}"));
                }
            }
            // The trailing condition checks this clause's own pending target
            // before the action happens: present tense.
            let condition_text = describe_condition(&conditional.condition);
            return finish_condition(format!("{effect_text} if {condition_text}"));
        }
        if conditional.surface == ironsmith_core::ConditionalSurface::Instead {
            let segment = crate::resolution::ResolutionSegment {
                ability_designations: Default::default(),
                default_effects: conditional.if_false.clone(),
                self_replacements: vec![crate::resolution::SelfReplacementBranch::new(
                    conditional.condition.clone(),
                    conditional.if_true.clone(),
                )],
                starts_new_source_line: false,
            };
            if let Some(text) =
                crate::compiled_text::ast_render::describe_single_self_replacement_segment(&segment)
            {
                return text.trim_end_matches('.').to_string();
            }
            return format!(
                "{}. If {}, {} instead",
                describe_effect_list(&conditional.if_false).trim_end_matches('.'),
                describe_condition(&conditional.condition),
                lowercase_first(describe_effect_list(&conditional.if_true).trim_end_matches('.'))
            );
        }
        if conditional.surface == ironsmith_core::ConditionalSurface::TrailingUnless {
            let effect_text = describe_effect_clause_list(&conditional.if_true)
                .unwrap_or_else(|| describe_effect_list(&conditional.if_true));
            let positive_condition = match &conditional.condition {
                crate::effect::Condition::Not(inner) => inner.as_ref(),
                condition => condition,
            };
            let mut condition_text = if matches!(
                positive_condition,
                crate::effect::Condition::EnchantedPermanentAttackedThisTurn
            ) {
                "that creature attacked this turn".to_string()
            } else {
                describe_condition(positive_condition)
            };
            if let Some(rest) = condition_text.strip_prefix("that player ") {
                let rest = rest
                    .strip_prefix("controls ")
                    .map(|tail| format!("control {tail}"))
                    .or_else(|| rest.strip_prefix("has ").map(|tail| format!("have {tail}")))
                    .or_else(|| rest.strip_prefix("is ").map(|tail| format!("are {tail}")))
                    .unwrap_or_else(|| rest.to_string());
                condition_text = format!("they {rest}");
            }
            // "it deals 2 damage to you unless it came under your control
            // this turn" (Erg Raiders): the exception names the same source.
            if (effect_text.starts_with("it ") || effect_text.starts_with("It "))
                && let Some(rest) = condition_text.strip_prefix("this creature ")
            {
                condition_text = format!("it {rest}");
            }
            return format!("{effect_text} unless {condition_text}");
        }
        if let Some(compact) = describe_target_color_set_conditional_destroy(conditional) {
            return compact;
        }
        if let Some(compact) = describe_cards_in_hand_difference_conditional(conditional) {
            return compact;
        }
        if let Some(compact) = describe_conditional_damage_instead(conditional) {
            return compact;
        }
        if let Some(compact) = describe_conditional_choice_count_instead(conditional) {
            return compact;
        }
        if let Some(compact) = describe_conditional_token_entry_modification(conditional) {
            return compact;
        }
        if let Some(compact) = describe_conditional_choose_both_instead(conditional) {
            return compact;
        }
        if let Some(compact) = describe_conditional_replacement_instead(conditional) {
            return compact;
        }
        if let Some(compact) = describe_no_more_counters_move_then_each_player_return(conditional) {
            return compact;
        }
        if let Some(compact) = describe_delirium_countered_spell_same_name_search(conditional) {
            return compact;
        }
        if let Some(compact) = describe_second_spell_counter_conditional(conditional) {
            return compact;
        }
        // "If it's attacking, it can't be blocked this turn." (Sewers of
        // Estark): the restricted object is exactly the object the condition
        // tests, so the consequent names it with the condition's pronoun.
        if conditional.if_false.is_empty()
            && conditional.surface == ironsmith_core::ConditionalSurface::LeadingIf
            && let crate::effect::Condition::TaggedObjectMatches(condition_tag, _) =
                &conditional.condition
            && let [single] = conditional.if_true.as_slice()
            && let Some(cant) = single.downcast_ref::<crate::effects::CantEffect>()
            && let crate::effect::Restriction::BeBlocked(restricted) = &cant.restriction
            && filter_is_exactly_one_tagged_object(restricted)
            && restricted.tagged_constraints[0].tag == *condition_tag
            && restricted.tagged_constraints[0].relation
                == crate::filter::TaggedOpbjectRelation::IsTaggedObject
            && condition_tag.as_str() != "__it__"
        {
            let mut pronoun = cant.clone();
            if let crate::effect::Restriction::BeBlocked(filter) = &mut pronoun.restriction {
                filter.tagged_constraints[0].tag = crate::TagKey::from("__it__");
            }
            return format!(
                "If {}, {}",
                describe_condition(&conditional.condition),
                lowercase_first(describe_effect(&Effect::new(pronoun)).trim())
            );
        }
        if conditional.if_false.is_empty()
            && conditional.surface == ironsmith_core::ConditionalSurface::LeadingIf
        {
            if let [single] = conditional.if_true.as_slice()
                && let Some(sequence) = structural_unwrap_render_wrappers(single)
                    .downcast_ref::<crate::effects::SequenceEffect>()
                && let Some(inline) = describe_coordinated_sequence(sequence)
            {
                return format!(
                    "If {}, {}",
                    describe_condition(&conditional.condition),
                    lowercase_first(&inline)
                );
            }
            let visible = conditional
                .if_true
                .iter()
                .map(structural_unwrap_render_wrappers)
                .filter(|effect| {
                    effect
                        .downcast_ref::<crate::effects::TargetOnlyEffect>().is_none_or(|target| target.explicit_declaration)
                        && effect
                            .downcast_ref::<crate::effects::TagTriggeringObjectEffect>()
                            .is_none()
                })
                .collect::<Vec<_>>();
            if let Some(mut inline) = describe_reveal_hand_choose_discard_inline(&visible) {
                if let Some(target) = conditional.if_true.iter().find_map(|effect| {
                    structural_unwrap_render_wrappers(effect)
                        .downcast_ref::<crate::effects::TargetOnlyEffect>()
                        .filter(|target| !target.explicit_declaration)
                }) && let Some(look) = visible.first().and_then(|effect| {
                    effect.downcast_ref::<crate::effects::LookAtHandEffect>()
                }) {
                    let ordinary_subject = capitalize_first(&describe_choose_spec(&look.target));
                    let target_subject = capitalize_first(&describe_choose_spec(
                        &ChooseSpec::target(target.target.clone()),
                    ));
                    if let Some(rest) = inline.strip_prefix(&ordinary_subject) {
                        inline = format!("{target_subject}{rest}");
                    }
                }
                return format!(
                    "If {}, {}",
                    describe_condition(&conditional.condition),
                    lowercase_first(&inline)
                );
            }
        }
        if conditional.if_false.is_empty()
            && matches!(
                conditional.condition,
                crate::effect::Condition::AttackedThisTurn
            )
            && let [single] = conditional.if_true.as_slice()
            && let Some(schedule) =
                single.downcast_ref::<crate::effects::ScheduleDelayedTriggerEffect>()
            && let Some(compact) = describe_next_spell_delayed_trigger(schedule, true)
        {
            return format!(
                "Raid — If you attacked this turn, {}",
                lowercase_first(&compact)
            );
        }
        if let Some(compact) =
            describe_was_declined_optional_battlefield_fallback_conditional(conditional)
        {
            return compact;
        }
        // The consequence continues the controller's instructions: "If
        // there are seven or more cards in your graveyard, choose a color".
        let true_leaf = (!another_player_acts())
            .then(|| leading_controller_consequence_leaf(&conditional.if_true))
            .flatten();
        let chosen_collection_branch = with_implied_controller_clause(true_leaf, || match conditional.if_true.as_slice() {
            [producer, consumer] => describe_for_players_choose_then_destroy_chosen_collection_pair(
                producer, consumer,
            )
            .or_else(|| {
                describe_each_player_choose_creature_then_destroy_others_pair(producer, consumer)
            }),
            _ => None,
        });
        let mut true_branch = chosen_collection_branch.unwrap_or_else(|| {
            with_implied_controller_clause(true_leaf, || {
                describe_effect_clause_list(&conditional.if_true)
                    .unwrap_or_else(|| describe_effect_list(&conditional.if_true))
            })
        });
        if matches!(
            &conditional.condition,
            crate::effect::Condition::SourceHasCounterAtLeast {
                surface: crate::effect::SourceCounterThresholdSurface::ThereAreOn(_),
                ..
            }
        ) {
            for action in ["Flip", "Sacrifice", "Transform", "Untap"] {
                for source in [
                    "this artifact",
                    "this creature",
                    "this enchantment",
                    "this permanent",
                    "this source",
                ] {
                    true_branch = true_branch.replace(
                        &format!("{action} {source}"),
                        &format!("{action} it"),
                    );
                    true_branch = true_branch.replace(
                        &format!("{} {source}", action.to_ascii_lowercase()),
                        &format!("{} it", action.to_ascii_lowercase()),
                    );
                }
            }
        }
        let false_branch = describe_same_token_fallback_branch(conditional)
            .or_else(|| describe_effect_clause_list(&conditional.if_false))
            .unwrap_or_else(|| describe_effect_list(&conditional.if_false));
        // "You may put the exiled card onto the battlefield if it's a
        // creature card. If you don't put it onto the battlefield, put it
        // into its owner's hand." (The Creation of Avacyn): the true branch
        // runs the false branch's fallback after its optional move, which
        // finds the card only when that move was declined.
        if let [optional, fallback] = conditional.if_true.as_slice()
            && let [else_fallback] = conditional.if_false.as_slice()
            && fallback == else_fallback
            && let Some(with_id) = optional.downcast_ref::<crate::effects::WithIdEffect>()
            && let Some(may) = with_id.effect.downcast_ref::<crate::effects::MayEffect>()
            && matches!(may.decider.as_ref(), None | Some(PlayerFilter::You))
            && let [moved] = may.effects.as_slice()
            && let Some(onto) = unwrap_basic_tag_wrappers(moved)
                .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
            && onto.zone == Zone::Battlefield
            && let Some(back) = fallback.downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
            && back.target == onto.target
            && back.zone != Zone::Battlefield
            && !false_branch.trim().is_empty()
        {
            let may_text = describe_effect(optional);
            let may_text = capitalize_first(may_text.trim().trim_end_matches('.'));
            return format!(
                "{may_text} if {}. If you don't put it onto the battlefield, {}",
                describe_condition(&conditional.condition),
                lowercase_first(false_branch.trim().trim_end_matches('.'))
            );
        }
        // Internal event bookkeeping has no printed instruction. Its guard
        // must not leave a dangling condition when both branches are hidden.
        if true_branch.is_empty() && false_branch.is_empty() {
            return String::new();
        }
        if !false_branch.is_empty()
            && let Some((may_branch, did_not_branch)) = true_branch.split_once(". If you don't, ")
            && did_not_branch.eq_ignore_ascii_case(&false_branch)
        {
            let explicit_may_decline = if let [setup, declined] = conditional.if_true.as_slice()
                && let Some(with_id) = setup.downcast_ref::<crate::effects::WithIdEffect>()
                && let Some(may) = with_id.effect.downcast_ref::<crate::effects::MayEffect>()
                && let Some(if_effect) = declined.downcast_ref::<crate::effects::IfEffect>()
            {
                may.fallback == crate::decision::FallbackStrategy::Decline
                    && matches!(may.decider.as_ref(), None | Some(PlayerFilter::You))
                    && if_effect.condition == with_id.id
                    && matches!(
                        if_effect.predicate,
                        EffectPredicate::DidNotHappen | EffectPredicate::WasDeclined
                    )
                    && if_effect.else_.is_empty()
            } else {
                false
            };
            let condition_text = describe_condition(&conditional.condition);
            let fallback_condition = if explicit_may_decline {
                "If you don't"
            } else {
                "Otherwise"
            };
            return format!(
                "{may_branch} if {condition_text}. {fallback_condition}, {false_branch}"
            );
        }
        if true_branch.is_empty() && !false_branch.is_empty() {
            return describe_false_only_conditional(&conditional.condition, &false_branch);
        }
        if false_branch.is_empty() {
            if true_branch.eq_ignore_ascii_case("you win the game") {
                return format!(
                    "You win the game if {}",
                    describe_condition(&conditional.condition)
                );
            }
            if let Some(condition_text) =
                describe_sacrificed_tagged_condition(&conditional.condition)
            {
                let mut branch = lowercase_first(true_branch.trim());
                if let Some(rest) = branch.strip_prefix("target player creates") {
                    branch = format!("that player creates{rest}");
                }
                return format!("If {condition_text}, {branch}");
            }
            let condition_text = describe_retained_land_noncreature_condition(conditional)
                .or_else(|| {
                    // A leading self-presence gate names the source as the
                    // permanent it must be ("If this permanent is on the
                    // battlefield, flip a coin", Frenetic Sliver).
                    matches!(
                        conditional.condition,
                        crate::effect::Condition::SourceIsInZone(Zone::Battlefield)
                    )
                    .then_some("this permanent is on the battlefield")
                })
                .map(str::to_string)
                .unwrap_or_else(|| describe_condition(&conditional.condition));
            if matches!(
                conditional.condition,
                crate::effect::Condition::CountParity { .. }
            ) && !true_branch.contains(". ")
                && !true_branch.contains(": ")
                && !true_branch.starts_with("If ")
                && !true_branch.starts_with("When ")
                && !true_branch.starts_with("Whenever ")
                && !true_branch.starts_with("At ")
            {
                return format!("{true_branch} if {condition_text}");
            }
            if condition_text.starts_with("the sacrificed ")
                && !true_branch.contains(". ")
                && !true_branch.contains(": ")
                && !true_branch.starts_with("If ")
                && !true_branch.starts_with("When ")
                && !true_branch.starts_with("Whenever ")
                && !true_branch.starts_with("At ")
            {
                return format!("{true_branch} if {condition_text}");
            }
            if matches!(conditional.condition, crate::effect::Condition::YourTurn) {
                true_branch = lowercase_first(true_branch.trim());
            }
            if matches!(
                &conditional.condition,
                crate::effect::Condition::ThisSpellPaidLabel(label)
                    if matches!(label.kind, crate::cost::OptionalCostKind::Gift)
            ) {
                true_branch = lowercase_first(true_branch.trim());
            }
            if let [single] = conditional.if_true.as_slice()
                && let Some(animation) = structural_unwrap_render_wrappers(single)
                    .downcast_ref::<crate::effects::ApplyContinuousEffect>()
                && matches!(animation.target_spec.as_ref(), Some(ChooseSpec::Tagged(_)))
            {
                // A leading conditional and its tagged-object animation are
                // one sentence ("If it ..., it becomes ..."), so the
                // consequent must not retain a sentence-initial capital.
                true_branch = lowercase_first(true_branch.trim());
            }
            // A leading `If ...,` clause continues into its consequence;
            // the consequent is not a new sentence even when its effect's
            // standalone renderer begins with a capitalized action verb.
            true_branch = lowercase_first(true_branch.trim());
            return format!("If {}, {}", condition_text, true_branch);
        }
        if matches!(
            conditional.condition,
            crate::effect::Condition::EnchantedPermanentAttackedOrBlockedSinceLastUpkeep
        ) {
            return format!(
                "{true_branch} if it attacked or blocked since your last upkeep. Otherwise, {}",
                lowercase_first(false_branch.trim())
            );
        }
        if matches!(
            conditional.condition,
            crate::effect::Condition::SourceBlockedOrBecameBlockedSinceLastUpkeep
        ) {
            return format!(
                "{true_branch} if it has blocked or been blocked since your last upkeep. Otherwise, {}",
                lowercase_first(false_branch.trim())
            );
        }
        let condition_text = describe_condition(&conditional.condition);
        if condition_text == "it was attacking" {
            return format!("{true_branch} if {condition_text}. Otherwise, {false_branch}");
        }
        // Both consequents continue their clause ("If ..., put ... Otherwise,
        // reveal it ..."); only known imperative verbs drop their capital.
        // An optional branch of yours opens with its "you may" subject, which
        // continues the "Otherwise," sentence too.
        let opens_with_your_may = |effects: &[Effect]| {
            effects.first().is_some_and(|first| {
                structural_unwrap_render_wrappers(first)
                    .downcast_ref::<crate::effects::MayEffect>()
                    .is_some_and(|may| matches!(may.decider, None | Some(PlayerFilter::You)))
            })
        };
        let false_branch = if opens_with_your_may(&conditional.if_false) {
            lowercase_first(false_branch.trim())
        } else {
            lowercase_may_clause(false_branch.trim())
        };
        return format!(
            "If {}, {}. Otherwise, {}",
            condition_text,
            lowercase_may_clause(true_branch.trim()),
            false_branch
        );
    }
    if let Some(if_effect) = effect.downcast_ref::<crate::effects::IfEffect>() {
        let then_text = describe_conditional_branch_effect_list(&if_effect.then)
            .unwrap_or_else(|| describe_result_branch_effect_list(&if_effect.then));
        let else_text = describe_effect_list(&if_effect.else_);
        if then_text.trim().is_empty() && else_text.trim().is_empty() {
            return String::new();
        }
        if else_text.is_empty() {
            if if_effect.predicate == EffectPredicate::SearchedLibrary
                && if_effect.then.len() == 1
                && let Some(shuffle) =
                    if_effect.then[0].downcast_ref::<crate::effects::ShuffleLibraryEffect>()
            {
                if if_effect.per_player_result
                    && shuffle.player == PlayerFilter::IteratedPlayer
                    && shuffle.target_spec.is_none()
                {
                    return "Then each player who searched their library this way shuffles".to_string();
                }
                let player = describe_player_filter(&shuffle.player);
                if player == "you" {
                    return "If you search your library this way, shuffle your library".to_string();
                }
                return format!(
                    "If {player} searches their library this way, {player} {}",
                    player_verb(&player, "shuffle", "shuffles")
                );
            }
            if is_reflexive_choose_one_followup(if_effect, &then_text) {
                return format!("When you do, {}", lowercase_first(then_text.trim_start()));
            }
            // "You may cast ... If that spell would be put into your
            // graveyard, exile it instead." (Diviner of Mist): the future
            // replacement only watches the spell the optional cast created,
            // so the cast happening is implied by the replacement itself.
            if if_effect.predicate == EffectPredicate::Happened
                && let [replacement] = if_effect.then.as_slice()
                && let Some(replacement) = replacement
                    .downcast_ref::<crate::effects::RegisterFutureZoneReplacementEffect>()
                && replacement.filter.zone == Some(Zone::Stack)
                && !replacement.filter.tagged_constraints.is_empty()
            {
                return then_text;
            }
            if matches!(
                if_effect.predicate,
                EffectPredicate::PriorEffectResult(_)
            ) {
                // The consequent continues the leading "If ...," clause.
                return format!(
                    "If {}, {}",
                    describe_effect_predicate(&if_effect.predicate),
                    lowercase_first(then_text.trim_start())
                );
            }
            return format!(
                "If effect #{} {}, {}",
                if_effect.condition.0,
                describe_effect_predicate(&if_effect.predicate),
                then_text
            );
        }
        if matches!(
            if_effect.predicate,
            EffectPredicate::PriorEffectResult(_)
        ) {
            return format!(
                "If {}, {}. Otherwise, {}",
                describe_effect_predicate(&if_effect.predicate),
                then_text,
                else_text
            );
        }
        return format!(
            "If effect #{} {}, {}. Otherwise, {}",
            if_effect.condition.0,
            describe_effect_predicate(&if_effect.predicate),
            then_text,
            else_text
        );
    }
    if let Some(reflexive) = effect.downcast_ref::<crate::effects::ReflexiveTriggerEffect>() {
        let mut triggered =
            lowercase_first(&describe_result_branch_effect_list(&reflexive.effects));
        // "When one or more nonland cards are exiled this way, put that many
        // +1/+1 counters ..." (Augusta, Order Returned): a count of exactly
        // the trigger condition's matching objects is its "that many".
        triggered = rebind_reflexive_matching_count_surface(reflexive, &triggered);
        // "When its power becomes 20 this way" (Inferno of the Star Mounts):
        // a trigger-time gate on the source's resulting power, with no
        // mirrored resolution check in the body.
        if let Some(opening) = reflexive_source_power_gate_opening(reflexive) {
            return format!("{opening}, {triggered}");
        }
        let condition = match &reflexive.predicate {
            EffectPredicate::Happened => "When you do".to_string(),
            EffectPredicate::DidNotHappen => "When you don't".to_string(),
            EffectPredicate::HappenedNotReplaced => {
                "When you do and it isn't replaced".to_string()
            }
            predicate => format!("When {}", describe_effect_predicate(predicate)),
        };
        return format!("{condition}, {triggered}");
    }
    if let Some(cast_tagged) = effect.downcast_ref::<crate::effects::CastTaggedEffect>() {
        if let Some(price) = &cast_tagged.alternative_cost {
            let mut cast = cast_tagged.clone(); cast.alternative_cost = None;
            return format!("{} by {} rather than paying its mana cost",
                describe_effect(&Effect::new(cast)), describe_casting_price_payment(price));
        }
        if cast_tagged.caster_land_mana_abilities_only
            || cast_tagged.control_caster_while_spell_resolves
        {
            let verb = if cast_tagged.allow_land { "plays" } else { "casts" };
            let mut text = format!("The player {verb} that card if able");
            if cast_tagged.caster_land_mana_abilities_only {
                text.push_str(&format!(
                    ". While doing so, the player can activate mana abilities only if they're from lands that player controls and only if mana they produce is spent to activate other mana abilities of lands the player controls and/or to {} that card",
                    if cast_tagged.allow_land { "play" } else { "cast" }
                ));
            }
            if cast_tagged.control_caster_while_spell_resolves {
                text.push_str(
                    ". If the chosen card is cast as a spell, you control the player while that spell is resolving",
                );
            }
            return text;
        }
        let verb = if cast_tagged.allow_land {
            "play"
        } else {
            "cast"
        };
        let tag = cast_tagged.tag.as_str();
        let helper_tag = tag.starts_with("targeted_")
            || tag.starts_with("__source_")
            || tag == "__it__"
            || matches!(
                tag,
                "exiled" | "revealed" | "looked" | "chosen" | "searched"
            )
            || crate::cards::is_sentence_helper_tag(tag, "exiled")
            || crate::cards::is_sentence_helper_tag(tag, "revealed")
            || crate::cards::is_sentence_helper_tag(tag, "looked")
            || crate::cards::is_sentence_helper_tag(tag, "chosen")
            || crate::cards::is_sentence_helper_tag(tag, "searched")
            || crate::cards::is_sentence_helper_tag(tag, "consult_match");
        let spec = crate::target::ChooseSpec::Tagged(cast_tagged.tag.clone());
        let target = if let Some(declaration) = folded_cast_target(&cast_tagged.tag) {
            declaration
        } else if cast_tagged.copy_named_definition {
            if tag == "__chosen_name__" {
                "a copy of the card with the chosen name".to_string()
            } else {
                "a copy of the card with the noted name".to_string()
            }
        } else if cast_tagged.as_copy {
            let tag_is_numbered = tag.rsplit_once('_').is_some_and(|(_, suffix)| {
                !suffix.is_empty() && suffix.chars().all(|ch| ch.is_ascii_digit())
            });
            if tag == "it" || tag == ironsmith_core::tag::SOURCE_OBJECT_TAG || tag_is_numbered {
                "the copy".to_string()
            } else {
                format!("a copy of {}", describe_choose_spec(&spec))
            }
        } else if tag == crate::tag::SOURCE_EXILED_TAG
            && ironsmith_core::semantic_audit::semantic_audit_active()
        {
            // The card linked to this source by its exile ability (Hideaway,
            // Collector's Cage): "the exiled card".
            "the exiled card".to_string()
        } else if helper_tag && !observed_card_reads_as_pronoun() {
            "that card".to_string()
        } else if helper_tag {
            "it".to_string()
        } else {
            describe_choose_spec(&spec)
        };
        // "Otherwise, the player casts it without paying its mana cost"
        // (Omen Machine): an iterated player, not you, performs the cast.
        let mut text = if cast_tagged.player == PlayerFilter::IteratedPlayer {
            format!(
                "that player {}s {target}",
                verb
            )
        } else {
            format!("{verb} {target}")
        };
        // "play it if it's a land card or cast it if it's a spell with mana
        // value less than or equal to that damage" (Ziatora's Envoy): a land
        // is played; anything else is cast only as a spell matching the
        // instruction's requirement (CR 601.3e).
        if cast_tagged.allow_land
            && !cast_tagged.as_copy
            && let Some(required) = cast_tagged.required_spell.as_ref()
        {
            let spell = required.description_with_default_noun("spell");
            let spell = strip_leading_article(&spell);
            let spell = if spell.starts_with("spell") {
                spell.to_string()
            } else {
                format!("{spell} spell")
            };
            text = format!(
                "{text} if it's a land card or cast it if it's {}",
                with_indefinite_article(&spell)
            );
        }
        if let Some(zone) = cast_tagged.required_zone {
            let owner_zone = match zone {
                Zone::Graveyard => Some("your graveyard"),
                Zone::Hand => Some("your hand"),
                Zone::Library => Some("your library"),
                Zone::Exile => Some("exile"),
                _ => None,
            };
            // "the exiled card" already names the exile it is cast from.
            if let Some(owner_zone) = owner_zone
                && !(zone == Zone::Exile && target == "the exiled card")
            {
                text.push_str(&format!(" from {owner_zone}"));
            }
        }
        if cast_tagged.without_paying_mana_cost {
            text.push_str(" without paying its mana cost");
        }
        if !cast_tagged.allow_land
            && let Some(required) = cast_tagged.required_spell.as_ref()
        {
            let mut rest = required.clone();
            let mana_value = rest.mana_value.take();
            if rest == ObjectFilter::nonland() && let Some(comparison) = mana_value {
                text.push_str(&format!(" if that spell's mana value {}", describe_filter_comparison_clause(&comparison)));
            } else {
                let spell = required.description_with_default_noun("spell");
                text.push_str(&format!(" if it's {}", with_indefinite_article(strip_leading_article(&spell))));
            }
        }
        match cast_tagged.alternative_payment {
            Some(ironsmith_core::CastTaggedAlternativePayment::EnergyEqualToManaValue) => text
                .push_str(
                    " by paying an amount of {E} equal to its mana value rather than paying its mana cost",
                ),
            None => {}
        }
        if let Some(additional) = cast_tagged.additional_mana_cost.as_ref() {
            text.push_str(&format!(
                " by paying {} in addition to its other costs",
                additional.to_oracle()
            ));
        }
        if let Some(reduction) = cast_tagged.cost_reduction.as_ref() {
            // The reduction applies only to this permitted cast: "That copy
            // costs {2} less to cast" (God-Eternal Kefnet), "It costs {4}
            // less to cast this way" (Uvilda, Dean of Perfection).
            if cast_tagged.as_copy {
                text.push_str(&format!(
                    ". That copy costs {} less to cast",
                    reduction.to_oracle()
                ));
            } else {
                text.push_str(&format!(
                    ". It costs {} less to cast this way",
                    reduction.to_oracle()
                ));
            }
        }
        return text;
    }
    if let Some(may) = effect.downcast_ref::<crate::effects::MayEffect>() {
        if let Some(label)=&may.payment_receipt {
            let payer=may.decider.as_ref().map(|player|player.description()).unwrap_or_else(||"you".into());
            let body=describe_effect_list(&may.effects);
            return format!("{payer} may make this payment: {body}. If that player doesn't, they fail the {label}");
        }

        if let Some(compact) = describe_may_temporary_flash_and_cast_trigger(may) {
            return compact;
        }
        // "you may have Channel Harm deal that much damage to target
        // creature": the player lets the resolving spell deal the damage.
        if matches!(may.decider, None | Some(PlayerFilter::You))
            && (ironsmith_core::filter_model::spell_self_name().is_some()
                || ironsmith_core::filter_model::source_damage_subject().is_some())
            && let [damage] = may.effects.as_slice()
            && let damage = damage
                .downcast_ref::<crate::effects::TaggedEffect>()
                .map_or(damage, |tagged| &tagged.effect)
            && (damage.downcast_ref::<crate::effects::DealDamageEffect>().is_some()
                || damage
                    .downcast_ref::<crate::effects::DealDistributedDamageEffect>()
                    .is_some())
        {
            let inner = crate::compiled_text::render_effects::with_causative_deal_lead(|| {
                describe_effect_list(&may.effects)
            });
                return format!("You may {}", inner.trim_end_matches('.'));
        }
        // "Target opponent may choose one of the exiled cards and put it onto
        // the battlefield under their control." (Dubious Challenge): the
        // declared decider makes the choice and the move.
        if let Some(PlayerFilter::Target(decider)) = may.decider.as_ref()
            && let [sequence] = may.effects.as_slice()
            && let Some(sequence) = sequence.downcast_ref::<crate::effects::SequenceEffect>()
            && let [declare, choose, put] = sequence.effects.as_slice()
            && let Some(declare) = declare.downcast_ref::<crate::effects::TargetOnlyEffect>()
            && matches!(declare.target.base(), ChooseSpec::Player(_))
            && let Some(choose) = choose.downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && choose.chooser == PlayerFilter::Target(decider.clone())
            && choose.count.is_single()
            && choose.filter.zone == Some(Zone::Exile)
            && choose.filter.tagged_constraints.iter().any(|constraint| {
                constraint.tag.as_str() == crate::tag::SOURCE_EXILED_TAG
            })
            && let Some(put) = unwrap_basic_tag_wrappers(put)
                .downcast_ref::<crate::effects::PutOntoBattlefieldEffect>()
            && matches!(&put.target, ChooseSpec::Tagged(tag) if *tag == choose.tag)
        {
            return format!(
                "{} may choose one of the exiled cards and put it onto the battlefield under their control",
                capitalize_first(&describe_choose_spec(&declare.target))
            );
        }
        // "You may reveal a creature card you own from outside the game and
        // put it into your hand" (Burning Wish, Vivien, Arkbow Ranger): an
        // optional single pick from outside the game, revealed, then moved
        // to your hand.
        if matches!(may.decider, None | Some(PlayerFilter::You))
            && let [choose_effect, reveal_effect, move_effect] = may.effects.as_slice()
            && let Some(choose) =
                unwrap_basic_tag_wrappers(choose_effect).downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && choose.filter.zone == Some(Zone::OutsideGame)
            && choose.chooser == PlayerFilter::You
            && choose.count.max == Some(1)
            && let Some(reveal) =
                unwrap_basic_tag_wrappers(reveal_effect).downcast_ref::<crate::effects::RevealTaggedEffect>()
            && reveal.tag == choose.tag
            && let Some(moved) =
                unwrap_basic_tag_wrappers(move_effect).downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
            && moved.zone == Zone::Hand
            && matches!(moved.target.unhinted(), ChooseSpec::Tagged(tag) if *tag == choose.tag)
            && matches!(choose.filter.owner, None | Some(PlayerFilter::You))
        {
            let mut card = choose.filter.clone();
            card.zone = None;
            let owner_text = if card.owner.take().is_some() { " you own" } else { "" };
            let noun = card.description_with_default_noun("card");
            let noun = strip_leading_article(&noun);
            let noun = if noun.contains("card") { noun.to_string() } else { format!("{noun} card") };
            return format!(
                "You may reveal {}{owner_text} from outside the game and put it into your hand",
                with_indefinite_article(&noun)
            );
        }
        // "You may play target snow permanent card from your graveyard this
        // turn. If you do, it enters tapped." (Kaldring, the Rimestaff): the
        // targeted graveyard card and the one-turn permission over it.
        if matches!(may.decider, None | Some(PlayerFilter::You))
            && let [target_effect, grant_effect] = may.effects.as_slice()
            && let Some(tagged) = target_effect.downcast_ref::<crate::effects::TaggedEffect>()
            && let Some(target_only) =
                tagged.effect.downcast_ref::<crate::effects::TargetOnlyEffect>()
            && target_only.target.is_target()
            && let ChooseSpec::Object(filter) = target_only.target.base()
            && filter.zone == Some(Zone::Graveyard)
            && filter.owner == Some(PlayerFilter::You)
            && let Some(grant) = grant_effect.downcast_ref::<crate::effects::GrantPlayTaggedEffect>()
            && grant.tag == tagged.tag
            && grant.player == PlayerFilter::You
            && grant.duration == crate::effects::GrantPlayTaggedDuration::UntilEndOfTurn
            && grant.mana_spend_mode == ironsmith_core::value_model::ManaSpendMode::Normal
            && grant.alternative_cost.is_none()
            && grant.filter.is_none()
            && grant.spell_filter.is_none()
            && !grant.while_on_top_of_library
            && (grant.while_player_controls.is_none() && grant.control_duration.is_none())
            && grant.spell_cost_increase.is_none()
            && grant.spell_cost_reduction.is_none()
            && grant.max_plays.is_none()
        {
            let mut card = filter.clone();
            card.zone = None;
            card.owner = None;
            let verb = if grant.allow_land { "play" } else { "cast" };
            let rider = if grant.permanents_enter_tapped {
                ". If you do, it enters tapped"
            } else {
                ""
            };
            return format!(
                "you may {verb} target {} from your graveyard this turn{rider}",
                card.description()
            );
        }
        // "You may put a land card from among those cards onto the
        // battlefield." (Journey to the Lost City): an optional single choice
        // from the cards an earlier instruction exiled, then moving it.
        if matches!(may.decider, None | Some(PlayerFilter::You))
            && let [choose_effect, for_each_effect] = may.effects.as_slice()
            && let Some(choose) =
                choose_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(for_each) =
                for_each_effect.downcast_ref::<crate::effects::ForEachTaggedEffect>()
            && for_each.tag == choose.tag
            && for_each.controller_at_last_blocked_by.is_none()
            && choose_exact_count(choose) == Some(1)
            && !choose.is_search
            && choose.chooser == PlayerFilter::You
            && choose.filter.zone == Some(Zone::Exile)
            && let [constraint] = choose.filter.tagged_constraints.as_slice()
            && constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
            && (constraint.tag.as_str().starts_with("exiled_")
                || crate::cards::is_sentence_helper_tag(constraint.tag.as_str(), "exiled"))
            && let [move_effect] = for_each.effects.as_slice()
            && let Some(move_to_zone) =
                move_effect.downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
            && *move_to_zone
                == crate::effects::MoveToZoneEffect::new(
                    ChooseSpec::Iterated,
                    Zone::Battlefield,
                    false,
                )
        {
            let mut display = choose.filter.clone();
            display.zone = None;
            display.tagged_constraints.clear();
            let mut noun = display.description();
            if !noun.contains("card") {
                noun.push_str(" card");
            }
            return format!(
                "You may put {} from among those cards onto the battlefield",
                with_indefinite_article(&noun)
            );
        }
        // "you may put one of those cards with that name into its owner's
        // hand" (Search the City): an optional pick from the source-linked
        // exiled cards sharing the triggering card's name.
        if matches!(may.decider, None | Some(PlayerFilter::You))
            && let [choose_effect, for_each_effect] = may.effects.as_slice()
            && let Some(choose) =
                choose_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(for_each) =
                for_each_effect.downcast_ref::<crate::effects::ForEachTaggedEffect>()
            && for_each.tag == choose.tag
            && for_each.controller_at_last_blocked_by.is_none()
            && choose_exact_count(choose) == Some(1)
            && !choose.is_search
            && choose.chooser == PlayerFilter::You
            && choose.filter.zone == Some(Zone::Exile)
            && choose.filter.tagged_constraints.len() == 2
            && choose.filter.tagged_constraints.iter().any(|constraint| {
                constraint.tag.as_str() == crate::tag::SOURCE_EXILED_TAG
                    && constraint.relation
                        == crate::filter::TaggedOpbjectRelation::IsTaggedObject
            })
            && choose.filter.tagged_constraints.iter().any(|constraint| {
                constraint.tag.as_str() == "triggering"
                    && constraint.relation
                        == crate::filter::TaggedOpbjectRelation::SameNameAsTagged
            })
            && {
                let mut bare = choose.filter.clone();
                bare.zone = None;
                bare.tagged_constraints.clear();
                bare.union_surface = Default::default();
                bare == ObjectFilter::default()
            }
            && let [move_effect] = for_each.effects.as_slice()
            && let Some(move_to_zone) = structural_unwrap_render_wrappers(move_effect)
                .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
            && matches!(move_to_zone.target, ChooseSpec::Iterated)
            && move_to_zone.zone == Zone::Hand
            && move_to_zone.destination_player_surface.is_none()
        {
            return "You may put one of those cards with that name into its owner's hand"
                .to_string();
        }
        // "you may pay an amount of {E} equal to target nonland permanent's
        // mana value" (Behemoth of Vault 0): the undeclared target is chosen
        // only as part of the optional payment, whose amount names it.
        if matches!(may.decider, None | Some(PlayerFilter::You))
            && let [declaration, payment] = may.effects.as_slice()
            && let Some(declaration) = unwrap_basic_tag_wrappers(declaration)
                .downcast_ref::<crate::effects::TargetOnlyEffect>()
            && declaration.chooser.is_none()
            && !declaration.explicit_declaration
            && declaration.target.is_single()
            && let Some(payment) = unwrap_basic_tag_wrappers(payment)
                .downcast_ref::<crate::effects::PayEnergyEffect>()
            && matches!(payment.player.base(), ChooseSpec::Player(PlayerFilter::You))
            && matches!(payment.amount.unhinted(), Value::ManaValueOf(measured)
                if measured.unhinted() == declaration.target.unhinted())
        {
            return format!(
                "You may {}",
                lowercase_first(&describe_effect(unwrap_basic_tag_wrappers(&may.effects[1])))
            );
        }
        // "For each non-Saga permanent, choose a counter on it. You may put
        // an additional counter of that kind on that permanent." (The Caves
        // of Androzani): the kind comes from the iterated permanent itself;
        // choosing a kind without putting one is unobservable, so the
        // optional step is the put.
        if may.decider.is_none()
            && let [chosen_from_effect] = may.effects.as_slice()
            && let Some(chosen_from) = chosen_from_effect
                .downcast_ref::<crate::effects::PutCounterOfKindChosenFromEffect>()
            && matches!(chosen_from.recipients, ChooseSpec::Iterated)
            && !chosen_from.exclude_kind_object
            && !chosen_from.only_if_absent
            && let [constraint] = chosen_from.kind_source.tagged_constraints.as_slice()
            && constraint.tag.as_str() == "__it__"
            && constraint.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
            && {
                let mut bare = chosen_from.kind_source.clone();
                bare.tagged_constraints.clear();
                bare == ObjectFilter::default()
            }
        {
            return "Choose a counter on it. You may put an additional counter of that kind on that permanent".to_string();
        }
        // "they may cast a spell from among other cards exiled with this
        // artifact without paying its mana cost" (Knowledge Pool): one free
        // cast chosen from the source-linked pool minus the just-exiled card.
        if let [choose_effect, for_each_effect] = may.effects.as_slice()
            && let Some(choose) =
                choose_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && let Some(for_each) =
                for_each_effect.downcast_ref::<crate::effects::ForEachTaggedEffect>()
            && for_each.tag == choose.tag
            && choose.count.is_single()
            && !choose.is_search
            && choose.filter.zone == Some(Zone::Exile)
            && choose.filter.excluded_card_types.as_slice() == [CardType::Land]
            && may.decider.as_ref().is_none_or(|decider| *decider == choose.chooser)
            && let [source_pool, excluded] = choose.filter.tagged_constraints.as_slice()
            && source_pool.tag.as_str() == crate::tag::SOURCE_EXILED_TAG
            && source_pool.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
            && excluded.relation == crate::filter::TaggedOpbjectRelation::IsNotTaggedObject
            && let [cast_effect] = for_each.effects.as_slice()
            && let Some(cast) = cast_effect.downcast_ref::<crate::effects::CastTaggedEffect>()
            && cast.tag.as_str() == "__it__"
            && cast.player == choose.chooser
            && cast.without_paying_mana_cost
            && !cast.as_copy
            && !cast.allow_land
            && cast.cost_reduction.is_none()
            && cast.alternative_cost.is_none()
        {
            let mut pool = choose.filter.clone();
            pool.tagged_constraints.retain(|constraint| {
                constraint.relation != crate::filter::TaggedOpbjectRelation::IsNotTaggedObject
            });
            let pool_text = pool.description();
            if let Some(at) = pool_text.find("exiled with ") {
                let source = &pool_text[at..];
                let player = describe_player_filter(&choose.chooser);
                return format!(
                    "{} may cast a spell from among other cards {source} without paying its mana cost",
                    capitalize_first(&player)
                );
            }
        }
        if matches!(may.decider, None | Some(PlayerFilter::You))
            && let [manifest] = may.effects.as_slice()
            && manifest
                .downcast_ref::<crate::effects::ManifestTopCardOfLibraryEffect>().filter(|effect| !effect.descriptive)
                .is_some()
        {
            return format!("You may {}", lowercase_first(&describe_effect(manifest)));
        }
        // "You may have it become no longer suspected" (Deadly Complication):
        // an optional un-suspect of one object keeps the causative "have".
        if matches!(may.decider, None | Some(PlayerFilter::You))
            && let [clear] = may.effects.as_slice()
            && let Some(clear) = unwrap_basic_tag_wrappers(clear)
                .downcast_ref::<crate::effects::ClearSuspectedEffect>()
            && let Some(target) = &clear.target
        {
            return format!(
                "You may have {} become no longer suspected",
                describe_choose_spec(target)
            );
        }
        // "you may have this creature's base power and toughness become equal
        // to that creature's power and toughness" (Eldrazi Mimic): the
        // optional base P/T change keeps the causative "have".
        if matches!(may.decider, None | Some(PlayerFilter::You))
            && let [apply] = may.effects.as_slice()
            && let Some(apply) = unwrap_basic_tag_wrappers(apply)
                .downcast_ref::<crate::effects::ApplyContinuousEffect>()
            && let Some(reading) =
                crate::compiled_text::normalize_common::describe_base_pt_becomes_other_pair(apply)
        {
            return format!("You may have {reading}");
        }
        // "you may have it connive": the optional connive keeps the causative
        // "have" and the bare infinitive, not "you may it connives".
        if matches!(may.decider, None | Some(PlayerFilter::You))
            && let [connive] = may.effects.as_slice()
            && let Some(connive) = connive.downcast_ref::<crate::effects::ConniveEffect>()
            && !connive.descriptive
            && connive.target.count().is_single()
            && matches!(connive.count, Value::Fixed(1))
        {
            return format!(
                "You may have {} connive",
                describe_choose_spec(&connive.target)
            );
        }
        // "you may have it deal damage equal to its power to you and any
        // target" (Ian the Reckless): one source's power damage to its
        // controller and to a declared target.
        if matches!(may.decider, None | Some(PlayerFilter::You))
            && let [sequence_effect] = may.effects.as_slice()
            && let Some(sequence) = sequence_effect.downcast_ref::<crate::effects::SequenceEffect>()
            && sequence.surface == ironsmith_core::SequenceSurface::Coordinated
            && let [declaration, self_damage, target_damage] = sequence.effects.as_slice()
            && let Some(declaration) = declaration.downcast_ref::<crate::effects::TargetOnlyEffect>()
            && declaration.chooser.is_none()
            && !declaration.explicit_declaration
            && let Some(self_execute) =
                self_damage.downcast_ref::<crate::effects::ExecuteWithSourceEffect>()
            && let Some(target_execute) = unwrap_basic_tag_wrappers(target_damage)
                .downcast_ref::<crate::effects::ExecuteWithSourceEffect>()
            && let ChooseSpec::Tagged(source_tag) = self_execute.source.unhinted()
            && source_tag.as_str() == "triggering"
            && self_execute.source.unhinted() == target_execute.source.unhinted()
            && let Some(first) = self_execute
                .effect
                .downcast_ref::<crate::effects::DealDamageEffect>()
            && let Some(second) = target_execute
                .effect
                .downcast_ref::<crate::effects::DealDamageEffect>()
            && first.amount == second.amount
            && matches!(first.amount.unhinted(), Value::PowerOf(measured)
                if matches!(measured.base(), ChooseSpec::Tagged(tag) if tag == source_tag))
            && matches!(first.target.unhinted(), ChooseSpec::SourceController)
            && second.target == declaration.target
            && !first.source_is_combat
            && !second.source_is_combat
            && !first.unpreventable
            && !second.unpreventable
        {
            return format!(
                "You may have it deal damage equal to its power to you and {}",
                describe_choose_spec(&declaration.target)
            );
        }
        if let Some(compact) = describe_triggering_object_controller_may_attach_source(may) {
            return compact;
        }
        if let Some(compact) = describe_may_put_from_hand_or_graveyard_with_entry_counters(may) {
            return compact;
        }
        if let Some(compact) = describe_may_single_hand_move_with_entry_grant(may) {
            return compact;
        }
        if let Some(compact) = describe_may_copy_then_assign_fixed_source_target(may) {
            return compact;
        }
        if let Some(compact) = describe_may_copy_then_choose_new_targets(may) {
            return compact;
        }
        if let Some(compact) = describe_may_choose_tagged_subset_then_phase_out(may) {
            return compact;
        }
        // A sequential wrapper can survive lowering around two authored
        // exile actions even though both remain inside the same optional
        // instruction. Recover their shared action surface so the second
        // exile cannot read as mandatory after a period.
        if matches!(may.decider, None | Some(PlayerFilter::You))
            && let [only] = may.effects.as_slice()
            && let Some(sequence) = only.downcast_ref::<crate::effects::SequenceEffect>()
            && let [first, second] = sequence.effects.as_slice()
            && [first, second].iter().all(|effect| {
                structural_unwrap_render_wrappers(effect)
                    .downcast_ref::<crate::effects::MoveToZoneEffect>().filter(crate::effect_text_shared::is_plain_move)
                    .is_some_and(|move_to_zone| move_to_zone.zone == Zone::Exile)
            })
        {
            let mut coordinated = sequence.clone();
            coordinated.surface = ironsmith_core::SequenceSurface::Coordinated;
            if let Some(inner) = describe_coordinated_sequence(&coordinated)
                && !inner.contains(". ")
            {
                return format!("You may {}", lowercase_may_clause(&inner));
            }
        }
        // "untap this creature and remove it from combat" is one optional
        // instruction (Gustcloak); a period join would read the removal as
        // mandatory. Checked before the compact helpers so none of them
        // claims the untap half alone.
        if may.effects.len() == 1
            && let Some(seq) = may.effects[0].downcast_ref::<crate::effects::SequenceEffect>()
            && let [untap_effect, remove_effect] = seq.effects.as_slice()
            && untap_effect
                .downcast_ref::<crate::effects::UntapEffect>()
                .is_some()
            && remove_effect
                .downcast_ref::<crate::effects::RemoveFromCombatEffect>()
                .is_some()
        {
            // The may clause already names the deciding player; an untap
            // the decider performs reads as the bare imperative verb.
            let untap_effect = match untap_effect.downcast_ref::<crate::effects::UntapEffect>() {
                Some(untap)
                    if untap.actor.as_ref().is_some_and(|actor| {
                        Some(actor) == may.decider.as_ref()
                            || (may.decider.is_none() && *actor == PlayerFilter::You)
                    }) =>
                {
                    let mut imperative = untap.clone();
                    imperative.actor = None;
                    Effect::new(imperative)
                }
                _ => untap_effect.clone(),
            };
            let untap = lowercase_may_clause(&describe_effect_list(std::slice::from_ref(
                &untap_effect,
            )));
            let remove = lowercase_may_clause(&describe_effect_list(std::slice::from_ref(
                remove_effect,
            )));
            return format!("You may {untap} and {remove}");
        }
        // "draw a card, then you may put a creature card and/or a land card
        // from your hand onto the battlefield" (Yuna's Decision).
        if let Some(compact) =
            describe_may_put_and_or_from_hand_onto_battlefield(std::slice::from_ref(effect))
        {
            return compact;
        }
        if let Some(compact) = describe_may_one_shot_delayed_trailing_timing(may) {
            return compact;
        }
        if let Some(compact) = describe_may_compound_payment(may) {
            return capitalize_first(&compact);
        }
        if let Some(compact) = describe_may_have_source_deal_damage_to_decider(may) {
            return compact;
        }
        if let Some(compact) = describe_typed_may_causative(may) {
            return compact;
        }
        if let Some(compact) = describe_may_enlist(may) {
            return compact;
        }
        if let Some(compact) = describe_may_discover_from_triggering_toughness(may) {
            return compact;
        }
        if let Some(compact) = describe_may_have_you_create_tokens(may) {
            return compact;
        }
        if let Some(compact) = describe_may_have_target_block_source(may) {
            return compact;
        }
        if let Some(compact) = describe_may_choose_then_sacrifice(may) {
            return compact;
        }
        if let Some(compact) = describe_may_search_then_put_onto_battlefield(may) {
            return compact;
        }
        if let Some(compact) = describe_may_choose_reveal_and_move_to_hand(may) {
            return compact;
        }
        if let Some(compact) = describe_may_search_library_and_or_nonlibrary(may) {
            return compact;
        }
        if let Some(compact) = describe_may_search_sequence_then_shuffle(may) {
            return compact;
        }
        if may.effects.len() == 1
            && let Some(retarget) =
                may.effects[0].downcast_ref::<crate::effects::RetargetStackObjectEffect>()
            && matches!(retarget.mode, crate::effects::RetargetMode::All)
            && !retarget.require_change
            && matches!(&retarget.target, ChooseSpec::Tagged(tag) if tag.as_str().contains("copied"))
        {
            let who = may
                .decider
                .as_ref()
                .map(describe_player_filter)
                .unwrap_or_else(|| "you".to_string());
            let copy_noun = if retarget.copy_reference_plural {
                "the copies"
            } else {
                "the copy"
            };
            let new_targets = if retarget.singular_new_target_surface {
                "a new target"
            } else {
                "new targets"
            };
            if who == "you" {
                return format!("You may choose {new_targets} for {copy_noun}");
            }
            return format!("{who} may choose {new_targets} for {copy_noun}");
        }
        // Checked ahead of the decider branch below: a `Some(You)` decider on this
        // shape would otherwise render as "You may " plus a clause that already
        // carries its own permission.
        if let Some(collective) =
            crate::compiled_text::render_effects::effect_lists::helpers_02::render_may_cast_any_number_from_among_exiled(
                may,
            )
        {
            return collective;
        }

        if let Some(decider) = may.decider.as_ref() {
            // A bare Opponent decider iterates every opponent: oracle says
            // "each opponent may ..." with their-possessives.
            let each_opponent = matches!(decider, PlayerFilter::Opponent);
            // An Active decider offered the end-the-turn action stands alone
            // (Obeka): there is no trigger-introduced player to back-reference,
            // so oracle names the player outright.
            let active_end_turn = matches!(decider, PlayerFilter::Active)
                && may.effects.len() == 1
                && unwrap_basic_tag_wrappers(&may.effects[0])
                    .downcast_ref::<crate::effects::EndTurnEffect>()
                    .is_some();
            let who = if let Some(subject) = take_may_decider_subject() {
                subject.to_string()
            } else if each_opponent {
                "each opponent".to_string()
            } else if active_end_turn {
                // The body is fixed text; the generic inner render would
                // re-introduce its own subject ("that player ends the turn").
                return "The player whose turn it is may end the turn".to_string();
            } else if matches!(
                decider,
                PlayerFilter::OwnerOf(crate::target::ObjectRef::Tagged(tag))
                    if tag.as_str() == crate::tag::SOURCE_EXILED_TAG
            ) {
                // "the exiled card's owner may cast that card" (Spell
                // Queller): "its owner" would name the source, not the card
                // the source exiled (cf. the token-creator subject).
                "the exiled card's owner".to_string()
            } else {
                describe_player_filter(decider)
            };
            // When the chooser and searched-library owner are the same
            // relative player promoted to the subject of the outer may
            // clause, Oracle uses the reflexive pronoun "their".
            let mut inner = with_actor_owned_search_origin(decider, || {
                describe_effect_list(&may.effects)
            });
            if each_opponent {
                if let Some(rest) = inner.strip_prefix("an opponent may ") {
                    inner = rest.to_string();
                } else if let Some(rest) = inner.strip_prefix("An opponent may ") {
                    inner = rest.to_string();
                }
            }
            let may_prefix = format!("{who} may ");
            if inner.starts_with(&may_prefix) {
                inner = inner[may_prefix.len()..].to_string();
            } else if who == "you" && inner.starts_with("you may ") {
                inner = inner["you may ".len()..].to_string();
            }
            let prefix = format!("{who} ");
            // The inner sentence renders its own subject capitalized
            // ("That player gains control ..."); compare case-insensitively.
            if inner.starts_with(&prefix)
                || (inner.len() >= prefix.len()
                    && inner.is_char_boundary(prefix.len())
                    && inner[..prefix.len()].eq_ignore_ascii_case(&prefix))
            {
                inner = inner[prefix.len()..].to_string();
            } else if who == "you" && inner.starts_with("you ") {
                inner = inner["you ".len()..].to_string();
            }
            if who == "you" {
                // "You may have that player shuffle their library": the
                // library's owner performs the shuffle the decider allows.
                if let [shuffle] = may.effects.as_slice()
                    && let Some(shuffle) =
                        shuffle.downcast_ref::<crate::effects::ShuffleLibraryEffect>()
                    && shuffle.player != PlayerFilter::You
                {
                    return format!(
                        "You may have {} shuffle their library",
                        describe_player_filter(&shuffle.player)
                    );
                }
                // "you may have defending player activate a mana ability of
                // each land they control and lose all unspent mana" (Pygmy
                // Hippo): one other player performs both coordinated actions.
                if let [sequence] = may.effects.as_slice()
                    && let Some(sequence) =
                        sequence.downcast_ref::<crate::effects::SequenceEffect>()
                    && let [activate, empty] = sequence.effects.as_slice()
                    && let Some(activate) = activate
                        .downcast_ref::<crate::effects::ActivateManaAbilityOfEachLandEffect>()
                    && let Some(empty) =
                        empty.downcast_ref::<crate::effects::EmptyManaPoolEffect>()
                    && activate.player == empty.player
                    && activate.player != PlayerFilter::You
                {
                    let subject = match &activate.player {
                        PlayerFilter::Defending => "defending player".to_string(),
                        other => describe_player_filter(other),
                    };
                    return format!(
                        "You may have {subject} activate a mana ability of each land they control and lose all unspent mana"
                    );
                }
                // The inner sentence opens capitalized ("Target player mills
                // three cards"); the causative object is matched in lowercase.
                let inner = lowercase_first(&inner);
                if let Some(rest) = inner.strip_prefix("that player ") {
                    let normalized = normalize_you_verb_phrase(rest);
                    return format!("You may have that player {normalized}");
                }
                if let Some(rest) = inner.strip_prefix("target opponent ") {
                    let normalized = normalize_you_verb_phrase(rest);
                    return format!("You may have target opponent {normalized}");
                }
                if let Some(rest) = inner.strip_prefix("target player ") {
                    let normalized = normalize_you_verb_phrase(rest);
                    return format!("You may have target player {normalized}");
                }
                if let Some(causative) = may_causative_clause(&inner) {
                    return format!("you may {causative}");
                }
            } else if let Some(rest) = inner.strip_prefix("you ") {
                let normalized = normalize_you_verb_phrase(rest);
                return format!("{who} may have you {normalized}");
            } else if inner.len() > "that player ".len()
                && inner.is_char_boundary("that player ".len())
                && inner[.."that player ".len()].eq_ignore_ascii_case("that player ")
            {
                // The inner body re-introduces the decider as its own subject
                // ("target opponent may that player puts ..."): the decider
                // is already the subject of the may clause (Wumpus
                // Aberration, Carrion Rats).
                inner = inner["that player ".len()..]
                    .to_string();
            } else {
                // "its controller may have that creature deal damage ...": an
                // object performs the damage the deciding player allows.
                let lowered = lowercase_first(&inner);
                for subject in ["that creature ", "that permanent ", "it "] {
                    if let Some(rest) = lowered
                        .strip_prefix(subject)
                        .and_then(|rest| rest.strip_prefix("deals "))
                    {
                        return format!("{who} may have {subject}deal {rest}");
                    }
                }
                // "that creature's controller may have target creature of
                // their choice get -3/-3 until end of turn" (Death Match): the
                // deciding player also declares the target the action uses.
                let delegates_target = may.effects.iter().any(|effect| {
                    unwrap_basic_tag_wrappers(effect)
                        .downcast_ref::<crate::effects::TargetOnlyEffect>()
                        .is_some_and(|target_only| target_only.chooser.as_ref() == Some(decider))
                });
                if delegates_target && lowered.starts_with("target ") {
                    for (from, to) in [
                        (" gets ", "get"),
                        (" gains ", "gain"),
                        (" loses ", "lose"),
                        (" becomes ", "become"),
                        (" deals ", "deal"),
                        (" fights ", "fight"),
                    ] {
                        if let Some(idx) = lowered.find(from) {
                            let subject = &lowered[..idx];
                            let rest = &lowered[idx + from.len()..];
                            return format!("{who} may have {subject} of their choice {to} {rest}");
                        }
                    }
                }
            }
            inner = normalize_you_verb_phrase(&inner);
            inner = lowercase_may_clause(&inner);
            return format!("{who} may {inner}");
        }

        // "You may cast a spell from among cards in exile with page counters
        // on them without paying its mana cost" (Tasha): an optional choice of
        // one exiled card carrying the named counter, then casting it.
        if let [choose_effect, cast_effect] = may.effects.as_slice()
            && matches!(may.decider, None | Some(PlayerFilter::You))
            && let Some(choose) = choose_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && choose.chooser == PlayerFilter::You
            && !choose.is_search
            && choose.count == crate::effect::ChoiceCount::exactly(1)
            && choose.zone == Some(Zone::Exile)
            && choose.additional_zones.is_empty()
            && let Some(crate::filter::CounterConstraint::Typed(counter_type)) =
                choose.filter.with_counter
            && (ObjectFilter::from(ironsmith_core::filter_model::ObjectFilterFields {
                zone: None,
                with_counter: None,
                ..ironsmith_core::filter_model::ObjectFilterFields::from(choose.filter.clone())
            })) == ObjectFilter::default()
            && let Some(cast) = cast_effect.downcast_ref::<crate::effects::CastTaggedEffect>()
            && (*cast == crate::effects::CastTaggedEffect::new(choose.tag.clone(), PlayerFilter::You)
                || *cast
                    == crate::effects::CastTaggedEffect::new(choose.tag.clone(), PlayerFilter::You)
                        .without_paying_mana_cost())
        {
            let payment = if cast.without_paying_mana_cost {
                " without paying its mana cost"
            } else {
                ""
            };
            return format!(
                "You may cast a spell from among cards in exile with {} counters on them{payment}",
                counter_type.description()
            );
        }
        // "You may copy an instant or sorcery card in it. If you do, you may
        // cast the copy without paying its mana cost": an optional choice
        // whose only use is an optional cast of a copy of that exact card.
        if let [choose_effect, inner_may_effect] = may.effects.as_slice()
            && matches!(may.decider, None | Some(PlayerFilter::You))
            && let Some(choose) = choose_effect.downcast_ref::<crate::effects::ChooseObjectsEffect>()
            && choose.chooser == PlayerFilter::You
            && !choose.is_search
            && choose.count == crate::effect::ChoiceCount::exactly(1)
            && let Some(inner_may) = inner_may_effect.downcast_ref::<crate::effects::MayEffect>()
            && matches!(inner_may.decider, None | Some(PlayerFilter::You))
            && let [cast_effect] = inner_may.effects.as_slice()
            && let Some(cast) = cast_effect.downcast_ref::<crate::effects::CastTaggedEffect>()
            && cast.tag == choose.tag
            && cast.player == PlayerFilter::You
            && cast.as_copy
            && !cast.allow_land
            && cast.alternative_cost.is_none()
            && cast.alternative_payment.is_none()
            && cast.additional_mana_cost.is_none()
            && cast.cost_reduction.is_none()
            && cast.mana_spend_mode == ironsmith_core::value_model::ManaSpendMode::Normal
        {
            let chosen = describe_effect(choose_effect);
            let chosen = chosen.trim().trim_end_matches('.');
            if let Some(selection) = chosen
                .strip_prefix("You choose ")
                .or_else(|| chosen.strip_prefix("you choose "))
                .or_else(|| chosen.strip_prefix("Choose "))
                .or_else(|| chosen.strip_prefix("choose "))
                && !selection.contains(". ")
            {
                let payment = if cast.without_paying_mana_cost {
                    " without paying its mana cost"
                } else {
                    ""
                };
                return format!(
                    "You may copy {selection}. If you do, you may cast the copy{payment}"
                );
            }
        }
        // "Copy that card. You may cast the copy by paying {1} rather than
        // paying its mana cost." (Wizard's Spellbook): an authored separate
        // copy instruction keeps its own sentence ahead of the alternative
        // payment for casting the copy.
        if may.effects.len() == 1
            && let Some(cast_tagged) =
                may.effects[0].downcast_ref::<crate::effects::CastTaggedEffect>()
            && cast_tagged.as_copy
            && cast_tagged.alternative_cost.is_some()
            && cast_tagged.copy_instruction_surface
                == Some(ironsmith_core::effect::CopyInstructionSurface::SeparateThatCard)
        {
            let mut inner = describe_effect_list(&may.effects);
            if inner.starts_with("you ") {
                inner = inner["you ".len()..].to_string();
            }
            inner = normalize_you_verb_phrase(&inner);
            inner = lowercase_may_clause(&inner);
            if let Some(rest) = inner.strip_prefix("cast a copy of it") {
                inner = format!("cast the copy{rest}");
                return format!("Copy that card. You may {inner}");
            }
        }
        if may.effects.len() == 1
            && let Some(cast_tagged) =
                may.effects[0].downcast_ref::<crate::effects::CastTaggedEffect>().filter(|permission| permission.alternative_cost.is_none())
            && cast_tagged.as_copy
        {
            // Sentence-helper provenance identifies the copied card, but the
            // `as_copy` flag is still the only structured representation of
            // the copy action. Keep that action explicit before rendering the
            // permission to cast the resulting copy.
            let tag = cast_tagged.tag.as_str();
            // "Create a copy of the card with the chosen name. You may cast
            // the copy." (Garth One-Eye): the copy comes from the card
            // definition the name names, not from an object.
            if cast_tagged.copy_named_definition && cast_tagged.cost_reduction.is_none() {
                let name = if tag == "__chosen_name__" { "chosen" } else { "noted" };
                let create = if cast_tagged.copy_instruction_surface
                    == Some(ironsmith_core::effect::CopyInstructionSurface::OptionalCreate)
                {
                    "You may create"
                } else {
                    "Create"
                };
                let mut text = format!(
                    "{create} a copy of the card with the {name} name. You may cast the copy"
                );
                if cast_tagged.without_paying_mana_cost {
                    text.push_str(" without paying its mana cost");
                }
                return text;
            }
            // "Create a copy of this card. You may cast the copy." (Q,
            // Stacking the Deck's granted ability): the copied object is the
            // ability's own source card.
            if tag == crate::tag::SOURCE_OBJECT_TAG && cast_tagged.cost_reduction.is_none() {
                let mut text = "Create a copy of this card. You may cast the copy".to_string();
                if cast_tagged.without_paying_mana_cost {
                    text.push_str(" without paying its mana cost");
                }
                return text;
            }
            let sentence_helper_copy = crate::cards::is_sentence_helper_tag(tag, "exiled")
                || crate::cards::is_sentence_helper_tag(tag, "revealed")
                || crate::cards::is_sentence_helper_tag(tag, "chosen")
                || crate::cards::is_sentence_helper_tag(tag, "copied_from_hand")
                || tag == crate::tag::PRIOR_EXILED_CARD_TAG
                // "copy the enchanted instant card" (Spellweaver Volute): an
                // Aura enchanting a card in a graveyard copies that card.
                || tag == "enchanted";
            if sentence_helper_copy && cast_tagged.cost_reduction.is_none() {
                let copied = if tag == crate::tag::PRIOR_EXILED_CARD_TAG {
                    "the exiled card"
                } else if tag == "enchanted" {
                    "the enchanted card"
                } else if cast_tagged.copy_instruction_surface
                    == Some(ironsmith_core::effect::CopyInstructionSurface::SeparateThatCard)
                {
                    "that card"
                } else {
                    "it"
                };
                let mut text = if crate::compiled_text::render_effects::copy_already_made_of_tag(tag) {
                    "You may cast the copy".to_string()
                } else {
                    format!("Copy {copied}. You may cast the copy")
                };
                if cast_tagged.without_paying_mana_cost {
                    text.push_str(" without paying its mana cost");
                }
                return text;
            }
            if let Some(reduction) = cast_tagged.cost_reduction.as_ref() {
                // "copy that card and you may cast the copy. That copy costs
                // {2} less to cast." (God-Eternal Kefnet).
                if tag == "triggering" {
                    return format!(
                        "Copy that card and you may cast the copy. That copy costs {} less to cast",
                        reduction.to_oracle()
                    );
                }
                return format!(
                    "Copy it. You may cast the copy. That copy costs {} less to cast",
                    reduction.to_oracle()
                );
            }
            let mut inner = describe_effect_list(&may.effects);
            if inner.starts_with("you ") {
                inner = inner["you ".len()..].to_string();
            }
            inner = normalize_you_verb_phrase(&inner);
            inner = lowercase_may_clause(&inner);
            // The copy was just named: "Copy it. You may cast the copy"
            // rather than a second "a copy of it".
            if let Some(rest) = inner.strip_prefix("cast a copy of it") {
                inner = format!("cast the copy{rest}");
            }
            return format!("Copy it. You may {inner}");
        }

        let opens_with_your_choice = matches!(may.decider, None | Some(PlayerFilter::You))
            && may.effects.first().is_some_and(|first| {
                first
                    .downcast_ref::<crate::effects::ChooseObjectsEffect>()
                    .is_some_and(|choose| choose.chooser == PlayerFilter::You)
            });
        let mut inner = if opens_with_your_choice {
            with_may_decider_you(|| describe_effect_list(&may.effects))
        } else {
            describe_effect_list(&may.effects)
        };
        if inner.starts_with("you ") {
            inner = inner["you ".len()..].to_string();
        }
        if let Some(causative) = may_causative_clause(&inner) {
            return format!("You may {causative}");
        }
        inner = normalize_you_verb_phrase(&inner);
        inner = lowercase_may_clause(&inner);
        return format!("You may {inner}");
    }
}



