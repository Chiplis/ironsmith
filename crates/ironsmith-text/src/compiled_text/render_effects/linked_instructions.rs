use super::*;
use crate::effects::*;

fn color_gate(branch: &ConditionalEffect) -> Option<String> {
    match &branch.condition {
        Condition::ManaSpentToCastThisSpellAtLeast {
            amount: 1,
            symbol: Some(symbol),
        } => Some(describe_mana_symbol(*symbol)),
        _ => None,
    }
}

fn life(effects: &[Effect]) -> Option<&Value> {
    let [effect] = effects else { return None };
    let gain = effect.downcast_ref::<GainLifeEffect>()?;
    (gain.player == ChooseSpec::Player(PlayerFilter::You)).then_some(&gain.amount)
}

// A decision tree with the sum on the double-match path represents two
// independent contributions, including when both payments were made.
fn additive_gain(root: &ConditionalEffect) -> Option<String> {
    let first = color_gate(root)?;
    let [both] = root.if_true.as_slice() else {
        return None;
    };
    let [other] = root.if_false.as_slice() else {
        return None;
    };
    let both = both.downcast_ref::<ConditionalEffect>()?;
    let other = other.downcast_ref::<ConditionalEffect>()?;
    let second = color_gate(both)?;
    if first == second || other.condition != both.condition || !other.if_false.is_empty() {
        return None;
    }
    let Value::Add(x, y) = life(&both.if_true)? else {
        return None;
    };
    if x.as_ref() != life(&both.if_false)? || y.as_ref() != life(&other.if_true)? {
        return None;
    }
    Some(format!(
        "You gain {} life if {first} was spent to cast this spell and {} life if {second} was spent to cast this spell",
        describe_value(x),
        describe_value(y)
    ))
}

fn iterated_action(loop_: &ForEachObject) -> Option<String> {
    let [action] = loop_.effects.as_slice() else {
        return None;
    };
    let action = structural_unwrap_render_wrappers(action);
    let noun = describe_for_each_filter(&loop_.filter);
    let noun = noun.strip_suffix(" on the battlefield").unwrap_or(&noun);
    if let Some(unless) = action.downcast_ref::<UnlessActionEffect>()
        && let [base] = unless.effects.as_slice()
        && let Some(sac) = base.downcast_ref::<SacrificeTargetEffect>()
        && sac.target == ChooseSpec::Iterated
        && let Some(PlayerFilter::ControllerOf(reference)) = &sac.player
        && matches!(reference, crate::filter::ObjectRef::Tagged(t) if t.as_str()=="__it__")
        && unless.player == PlayerFilter::AliasedControllerOf(reference.clone())
        && let [alt] = unless.alternative.as_slice()
        && let Some(pay) = alt.downcast_ref::<PayLifeEffect>()
        && pay.player == ChooseSpec::Player(unless.player.clone())
    {
        return Some(format!(
            "For each {noun}, its controller sacrifices it unless they pay {} life",
            describe_value(&pay.amount)
        ));
    }
    if let Some(exec) = action.downcast_ref::<ExecuteWithSourceEffect>()
        && exec.source == ChooseSpec::Iterated
        && let Some(damage) = exec.effect.downcast_ref::<DealDamageEffect>()
        && let ChooseSpec::All(objects) = &damage.target
        && let Some(attached) = &objects.with_attached_object
        && let [link] = attached.tagged_constraints.as_slice()
        && link.tag.as_str() == "__it__"
        && link.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
        && objects.card_types == [CardType::Creature]
        && loop_.filter.subtypes == [Subtype::Aura]
    {
        return Some(format!(
            "Each {noun} attached to a creature deals {} damage to the creature it's attached to",
            describe_value(&damage.amount)
        ));
    }
    None
}

fn sacrifices(players: &ForPlayersEffect) -> Option<String> {
    let (end, choices) = players.effects.split_last()?;
    if choices.len() < 2 || players.filter != PlayerFilter::Any {
        return None;
    }
    let sacrifice = structural_unwrap_render_wrappers(end)
        .downcast_ref::<crate::effects::zones::SacrificePlayerEffect>()?;
    let [link] = sacrifice.filter.tagged_constraints.as_slice() else {
        return None;
    };
    if link.relation != crate::filter::TaggedOpbjectRelation::IsTaggedObject
        || sacrifice.player != PlayerFilter::IteratedPlayer
        || !matches!(&sacrifice.count,Value::Count(filter) if filter.tagged_constraints == sacrifice.filter.tagged_constraints)
    {
        return None;
    }
    let mut objects = Vec::new();
    for e in choices {
        let c = e.downcast_ref::<ChooseObjectsEffect>()?;
        let [kind] = c.filter.card_types.as_slice() else {
            return None;
        };
        let [excluded] = c.filter.tagged_constraints.as_slice() else {
            return None;
        };
        if !c.count.is_single()
            || c.tag != link.tag
            || c.chooser != sacrifice.player
            || c.filter.controller.as_ref() != Some(&c.chooser)
            || excluded.tag != link.tag
            || excluded.relation != crate::filter::TaggedOpbjectRelation::IsNotTaggedObject
        {
            return None;
        }
        objects.push(with_indefinite_article(&kind.to_string().to_lowercase()));
    }
    let last = objects.pop()?;
    let comma = if objects.len() > 1 { "," } else { "" };
    Some(format!(
        "Each player sacrifices {}{comma} and {last} of their choice",
        objects.join(", ")
    ))
}

pub(super) fn linked_instruction(effects: &[Effect]) -> Option<String> {
    if let [a, b] = effects
        && let Some(first) = a.downcast_ref::<ApplyContinuousEffect>()
        && let Some(second) = b.downcast_ref::<ApplyContinuousEffect>()
        && first.target == crate::continuous::EffectTarget::Source
        && second.target == first.target
        && first.until == Until::EndOfTurn
        && second.until == first.until
        && let Some(crate::continuous::Modification::AddCardTypes(types)) = &first.modification
        && types.as_slice() == [CardType::Creature, CardType::Artifact]
        && let [
            crate::continuous::Modification::SetPowerToughness {
                power, toughness, ..
            },
            crate::continuous::Modification::AddSubtypes(kinds),
        ] = first.additional_modifications.as_slice()
        && let [kind] = kinds.as_slice()
        && let Some(crate::continuous::Modification::RemoveSubtypes(lost)) = &second.modification
        && let [removed] = lost.as_slice()
        && second.additional_modifications.is_empty()
        && first.condition.is_none()
        && second.condition.is_none()
        && first.animation_duration_surface.is_some()
        && first.animation_pt_surface.is_some()
    {
        let pt = format!(
            "{}/{} {kind} artifact creature",
            describe_value(power),
            describe_value(toughness)
        );
        return Some(format!(
            "Until end of turn, this permanent becomes {} that's no longer {}",
            if pt.starts_with("8/") || pt.starts_with("11/") || pt.starts_with("18/") {
                format!("an {pt}")
            } else {
                format!("a {pt}")
            },
            with_indefinite_article(&removed.to_string())
        ));
    }
    if let [one] = effects
        && let Some(draw) = one.downcast_ref::<DrawCardsEffect>()
        && draw.player == PlayerFilter::You
        && let Value::TurnHistoryCount(ironsmith_core::TurnHistoryCount::PlayersLostLife(players)) =
            draw.count.unhinted()
    {
        let players = describe_for_each_player_filter(players);
        return Some(format!(
            "Draw a card for each {} who lost life this turn",
            strip_leading_article(&players)
        ));
    }
    if let [one] = effects {
        let e = structural_unwrap_render_wrappers(one);
        if let Some(branch) = e.downcast_ref::<ConditionalEffect>() {
            return additive_gain(branch);
        }
        if let Some(loop_) = e.downcast_ref::<ForEachObject>() {
            return iterated_action(loop_);
        }
        if let Some(players) = e.downcast_ref::<ForPlayersEffect>() {
            return sacrifices(players);
        }
    }
    None
}

fn trigger_bodies(def: &CardDefinition) -> impl Iterator<Item = &[Effect]> {
    def.abilities
        .iter()
        .filter_map(|ability| match &ability.kind {
            AbilityKind::Triggered(t) => Some(t.effects.flattened_default_effects()),
            _ => None,
        })
}

fn mill_target(effects: &[Effect]) -> Option<String> {
    let [source, setup, followup] = effects else {
        return None;
    };
    let source = source.downcast_ref::<TagTriggeringObjectEffect>()?;
    let setup = setup.downcast_ref::<WithIdEffect>()?;
    let players = setup.effect.downcast_ref::<ForPlayersEffect>()?;
    let [action] = players.effects.as_slice() else {
        return None;
    };
    action.downcast_ref::<MillEffect>()?;
    let event = followup.downcast_ref::<ReflexiveTriggerEffect>()?;
    if event.condition != setup.id || event.predicate != EffectPredicate::Happened {
        return None;
    }
    let [choice] = event.choices.as_slice() else {
        return None;
    };
    let ChooseSpec::Object(filter) = choice.base() else {
        return None;
    };
    let [cap] = filter.tagged_constraints.as_slice() else {
        return None;
    };
    if cap.tag != source.tag
        || cap.relation != crate::filter::TaggedOpbjectRelation::ManaValueLteTagged
        || filter.zone != Some(Zone::Graveyard)
        || filter.owner != Some(PlayerFilter::Opponent)
    {
        return None;
    }
    let mut types = Vec::new();
    for branch in &filter.any_of {
        let [kind] = branch.card_types.as_slice() else {
            return None;
        };
        types.push(kind.to_string().to_lowercase());
    }
    if types.len() < 3 {
        return None;
    }
    let last = types.pop()?;
    Some(format!(
        "{}, or {last} card with equal or lesser mana value than that spell",
        types.join(", ")
    ))
}

fn declares_player_subject(effects: &[Effect]) -> bool {
    let Some(seq) = effects
        .last()
        .and_then(|e| e.downcast_ref::<SequenceEffect>())
    else {
        return false;
    };
    let [declaration, actions] = seq.effects.as_slice() else {
        return false;
    };
    let Some(target) = declaration.downcast_ref::<TargetOnlyEffect>() else {
        return false;
    };
    let Some(actions) = actions.downcast_ref::<SequenceEffect>() else {
        return false;
    };
    let Some(first) = actions.effects.first() else {
        return false;
    };
    target.explicit_declaration
        && target.chooser.is_none()
        && matches!(&target.target, ChooseSpec::Target(t) if **t == ChooseSpec::Player(PlayerFilter::Any))
        && (first.downcast_ref::<LoseLifeEffect>().is_some_and(|loss| {
            matches!(&loss.player, ChooseSpec::Player(PlayerFilter::Target(_)))
        }) || first
            .downcast_ref::<DrawCardsEffect>()
            .is_some_and(|draw| matches!(&draw.player, PlayerFilter::Target(_))))
}

fn shared_player_subject(def: &CardDefinition, s: &str) -> Option<String> {
    if !s.contains("target player and target player ") {
        return None;
    }
    let mut bodies = def
        .spell_effect
        .iter()
        .map(|spell| spell.flattened_default_effects())
        .chain(def.abilities.iter().filter_map(|a| match &a.kind {
            AbilityKind::Activated(act) => Some(act.effects.flattened_default_effects()),
            AbilityKind::Triggered(t) => Some(t.effects.flattened_default_effects()),
            _ => None,
        }));
    if !bodies.any(declares_player_subject) {
        return None;
    }
    for (intro, subject) in [("Choose ", "Target player"), ("choose ", "target player")] {
        let prefix = format!("{intro}target player and target player ");
        if let Some((head, tail)) = s.split_once(&prefix)
            && (tail.starts_with("loses ") || tail.starts_with("draws "))
        {
            return Some(format!(
                "{head}{subject}{}",
                format!(" {tail}")
                    .replace(" and that player mills ", " and mills ")
                    .replace(" and that player loses ", " and loses ")
            ));
        }
    }
    None
}

// The default return wording assumes a graveyard. Only elide it when the
// granted trigger's source can in fact move from exile.
fn granted_return_from_exile(body: &[Effect]) -> Option<()> {
    let gate = body.last()?.downcast_ref::<IfEffect>()?;
    let grant = gate.then.first()?.downcast_ref::<ApplyContinuousEffect>()?;
    let crate::continuous::Modification::AddAbilityGeneric(ability) =
        grant.modification.as_ref()?
    else {
        return None;
    };
    let AbilityKind::Triggered(trigger) = &ability.kind else {
        return None;
    };
    let branch = trigger
        .effects
        .flattened_default_effects()
        .last()?
        .downcast_ref::<IfEffect>()?;
    let seq = branch.then.first()?.downcast_ref::<SequenceEffect>()?;
    let movement = structural_unwrap_render_wrappers(seq.effects.first()?)
        .downcast_ref::<MoveToZoneEffect>()?;
    (movement.zone == Zone::Battlefield
        && movement.target == ChooseSpec::Source
        && movement.required_from_zones.contains(&Zone::Exile))
    .then_some(())
}

// References whose antecedent is outside the individual resolution segment.
pub(in crate::compiled_text) fn references(def: &CardDefinition, mut line: String) -> String {
    if let Some(shared) = shared_player_subject(def, &line) {
        line = shared;
    }
    if line.starts_with("Commander spells cost ")
        && line.contains("for each time it's been cast from the command zone")
        && def.abilities.iter().any(|a| {
            let AbilityKind::Static(st) = &a.kind else {
                return false;
            };
            st.compiled_model().is_some_and(|m| {
                matches!(&m.payload,
                ironsmith_core::StaticAbilityPayload::CostReduction(r)
                if r.filter.is_commander && r.filter.owner == Some(PlayerFilter::You))
            })
        })
    {
        line = line.replacen("Commander spells cost ", "Your commander costs ", 1);
    }
    if line.contains(" created with ")
        && trigger_bodies(def)
            .flatten()
            .filter_map(|e| e.downcast_ref::<CreateTokenCopyEffect>())
            .map(|c| &c.count)
            .eq([&Value::Fixed(1)])
    {
        line = line
            .replace("all tokens created with it", "the token")
            .replace(
                "a token created with this enchantment leaves",
                "the token leaves",
            );
    }
    if line.contains("where X is the number of ")
        && let Some(spell) = &def.spell_effect
    {
        let effects = spell.flattened_default_effects();
        if let Some(top) = effects
            .first()
            .and_then(|e| e.downcast_ref::<ExileTopOfLibraryEffect>())
            && let Some(players) = effects.last().and_then(|e| {
                structural_unwrap_render_wrappers(e).downcast_ref::<ForPlayersEffect>()
            })
            && players.filter == PlayerFilter::Opponent
            && let [root] = players.effects.as_slice()
            && let Some(exec) = root.downcast_ref::<ExecuteWithSourceEffect>()
            && matches!(exec.source.base(), ChooseSpec::Source)
            && let Some(damage) = exec.effect.downcast_ref::<DealDamageEffect>()
            && let Value::TaggedSnapshotCount { tag, filter } = damage.amount.unhinted()
            && top.moved_tags.contains(tag)
            && let Some((lead, rest)) = line.rsplit_once(", then ")
            && let Some((who, _)) = rest.split_once(" deals X damage to each opponent,")
        {
            let group = filter.description();
            let group = group.trim_start_matches("a ").trim_start_matches("an ");
            line = format!(
                "{}. For each {group} exiled this way, {who} deals 1 damage to each opponent.",
                lead.replace(", for each ", ". For each ")
            );
        }
    }
    if line.contains(" exiles it.") || line.contains(" exile it.") {
        if trigger_bodies(def).flatten().any(|e| {
            structural_unwrap_render_wrappers(e)
                .downcast_ref::<ExileEffect>()
                .is_some_and(|ex| ex.actor == Some(PlayerFilter::IteratedPlayer))
        }) {
            line = line.replace(
                ", exile it. If you do, that player may ",
                ", that player exiles it. If the player does, they may ",
            );
        }
    }
    if line.contains("from a graveyard") {
        for ability in &def.abilities {
            let AbilityKind::Activated(active) = &ability.kind else {
                continue;
            };
            let body = active.effects.flattened_default_effects();
            if let [seq] = body
                && let Some(seq) = seq.downcast_ref::<SequenceEffect>()
                && let [_, last] = seq.effects.as_slice()
                && let Some(inner) = last.downcast_ref::<SequenceEffect>()
                && let [_, movement] = inner.effects.as_slice()
                && let Some(mv) =
                    structural_unwrap_render_wrappers(movement).downcast_ref::<MoveToZoneEffect>()
                && mv.zone == Zone::Exile
                && let ChooseSpec::All(filter) = mv.target.base()
                && filter.zone == Some(Zone::Graveyard)
                && filter.card_types == [CardType::Creature]
                && let [link] = filter.tagged_constraints.as_slice()
                && link.tag.kind().has_role(crate::tag::TagRole::SacrificeCost)
                && link.relation == crate::filter::TaggedOpbjectRelation::IsTaggedObject
            {
                line = line
                    .replace(
                        "and exile all creature cards from a graveyard",
                        "and those creature cards",
                    )
                    .replace(
                        "of the sacrificed creatures",
                        "of the creatures sacrificed this way",
                    )
                    .replace(
                        "any number of creatures:",
                        "any number of creatures you control:",
                    );
            }
        }
    }

    // An open offer followed by one conditional counter. Each player's
    // choice remains independent, even though the text says "any player".
    if line.contains("each player may pay ") && trigger_bodies(def).any(|body| {
        let [start, end]=body else {return false};
        let Some(id)=start.downcast_ref::<WithIdEffect>() else {return false};
        let Some(players)=id.effect.downcast_ref::<ForPlayersEffect>() else {return false};
        let Some(gate)=end.downcast_ref::<IfEffect>() else {return false};
        let [offer]=players.effects.as_slice() else {return false};
        let Some(may)=offer.downcast_ref::<MayEffect>() else {return false};
        players.filter==PlayerFilter::Any && players.sequential && gate.condition==id.id
            && gate.predicate==EffectPredicate::Happened && gate.else_.is_empty()
            && may.decider==Some(PlayerFilter::IteratedPlayer)
            && matches!(may.effects.as_slice(),[action] if action.downcast_ref::<PayLifeEffect>().is_some_and(|p|p.player==ChooseSpec::Player(PlayerFilter::IteratedPlayer)))
            && matches!(gate.then.as_slice(),[action] if action.downcast_ref::<CounterEffect>().is_some())
    }) {
        line=line.replace("each player may pay ", "any player may pay ")
            .replace("half their life total life", "half their life");
    }
    // The sacrifice choice is bound to the same attachment host tagged
    // at trigger time. A choice of any enchanted permanent would be wider.
    if line.contains("sacrifices an enchanted ") && trigger_bodies(def).any(|body| {
        let [bind, branch]=body else {return false};
        let Some(host)=bind.downcast_ref::<TagAttachedToSourceEffect>() else {return false};
        let Some(unless)=branch.downcast_ref::<UnlessActionEffect>() else {return false};
        let [select, sac]=unless.alternative.as_slice() else {return false};
        let Some(select)=select.downcast_ref::<ChooseObjectsEffect>() else {return false};
        let Some(sac)=sac.downcast_ref::<crate::effects::zones::SacrificePlayerEffect>() else {return false};
        select.count.is_single() && select.chooser==unless.player && sac.player==unless.player
            && matches!(select.filter.tagged_constraints.as_slice(), [link] if link.tag==host.tag && link.relation==crate::filter::TaggedOpbjectRelation::IsTaggedObject)
            && matches!(sac.filter.tagged_constraints.as_slice(), [link] if link.tag==select.tag && link.relation==crate::filter::TaggedOpbjectRelation::IsTaggedObject)
    }) && let Some((lead,tail))=line.split_once("unless that player sacrifices an enchanted ")
        && let Some((kind,end))=tail.split_once(" of their choice")
        && !kind.contains(' ')
    {
        line=format!("{}unless they sacrifice that {kind}{end}",lead.replace("enchanted permanent's controller", &format!("enchanted {kind}'s controller")));
    }

    // A cast permission for a single exiled card can use a singular
    // pronoun even when lowering represents the grant as a tagged loop.
    if line.contains("exile up to one target ")
        && line.contains("If a card was exiled this way,")
        && line.contains("for each of those objects, copy it.")
    {
        line = line
            .replace(
                "If a card was exiled this way,",
                "If a card is exiled this way,",
            )
            .replace(
                "for each of those objects, copy it.",
                "copy the exiled card.",
            )
            .replace("cast a copy of it ", "cast the copy ");
    }
    if line.contains("each other Aura and Equipment attached to ")
        && line.contains(" creature has ")
    {
        if let Some((start, rest)) = line.split_once("each other Aura and Equipment attached to ")
            && let Some((host, tail)) = rest.split_once('.')
            && host == "this creature"
        {
            line = format!(
                "{start}each Aura and Equipment attached to {host} other than {}.{tail}",
                def.card.name
            );
        }
    }
    if line.contains("if this card is exiled,")
        && line.contains("return this creature from your graveyard")
        && let Some((_, intro)) = line.split_once("you may exile ")
        && let Some((subject, _)) = intro.split_once(". If you do, the exiled card gains ")
        && def.card.name.split(',').next() == Some(subject)
        && trigger_bodies(def).any(|body| granted_return_from_exile(body).is_some())
    {
        // The source must still be in exile. Use the guard to refer to it
        // throughout this granted ability and keep the local X binding.
        line = line
            .replace("the exiled card gains ", "it gains ")
            .replace(
                "if this card is exiled,",
                &format!("if {subject} is exiled,"),
            )
            .replace(
                "return this creature from your graveyard",
                &format!("return {subject}"),
            )
            .replace(" on this creature", " on it");
        if let Some((_, basis)) = line.rsplit_once(", where X is ")
            && let Some((basis, _)) = basis.split_once('.')
        {
            line = line.replacen(
                &format!("with {basis} +1/+1 counters"),
                "with X +1/+1 counters",
                1,
            );
        }
    }
    let short = def.card.name.split(',').next().unwrap_or(&def.card.name);
    if line.contains("may have it deal ") && trigger_bodies(def).any(|body| {
        let [start, end]=body else {return false};
        let Some(id)=start.downcast_ref::<WithIdEffect>() else {return false};
        let Some(offer)=id.effect.downcast_ref::<ForPlayersEffect>() else {return false};
        let Some(gate)=end.downcast_ref::<IfEffect>() else {return false};
        offer.filter==PlayerFilter::Opponent && offer.sequential && gate.condition==id.id && gate.predicate==EffectPredicate::Happened
            && matches!(gate.then.as_slice(), [e] if e.downcast_ref::<SacrificeTargetEffect>().is_some_and(|s| matches!(s.target.base(),ChooseSpec::Source)))
    }) {
        line=line.replace("each opponent may ", "any opponent may ").replace("If an opponent does,", "If a player does,");
    }
    if line.contains(" mills ")
        && let Some(target) = trigger_bodies(def).find_map(mill_target)
        && let Some((a, b)) = line.split_once(". When you do, exile target ")
        && let Some((_, tail)) = b.split_once(" from an opponent's graveyard.")
    {
        line = format!(
            "{a}. When one or more cards are milled this way, exile target {target} from an opponent's graveyard.{}",
            tail.replace("Copy that card.", "Copy the exiled card.")
        );
    }
    if line.contains(" for as long as you control ")
        && trigger_bodies(def).flatten().any(|e| {
            e.downcast_ref::<GrantPlayTaggedEffect>()
                .is_some_and(|grant| {
                    grant.tag.as_str() == ironsmith_core::SOURCE_EXILED_THIS_RESOLUTION_TAG
                        && grant.max_plays == Some(1)
                })
        })
    {
        line = line
            .replace(
                " in an opponent's graveyard. You search their ",
                " from an opponent's graveyard. Search that player's ",
            )
            .replace("Then shuffle their library.", "Then that player shuffles.")
            .replace(
                "You may play that card for as long as you control this creature,",
                &format!(
                    "For as long as you control {short}, you may play one of the exiled cards,"
                ),
            )
            .replace("to cast that spell.", "to cast it.");
    }
    if line.contains(" used to craft it.")
        && let Some((lead, tail)) = line.split_once("you may choose ")
        && let Some((material, movement)) = tail.split_once(" used to craft it. Put it onto ")
    {
        line = format!(
            "{lead}you may put {material} used to craft {short} onto {}",
            movement.replace(
                "tapped and attacking under your control",
                "under your control tapped and attacking"
            )
        );
    }
    if line.contains("Copy each exiled card")
        && trigger_bodies(def).flatten().any(|e| {
            e.downcast_ref::<crate::effects::cards::ImprintFromHandEffect>()
                .is_some()
        })
        && let Some((start, tail)) = line.split_once("Copy each exiled card exiled with ")
        && let Some((_, action)) = tail.split_once(". You may cast any number of the copies ")
    {
        line = format!(
            "{start}Copy the exiled card. You may cast the copy {}",
            action
                .replace("their mana costs", "its mana cost")
                .replace("mana value of that card", "mana value of the exiled card")
        );
    }
    if line.contains(" was spent to cast ")
        && line.contains(" equal to the amount of mana spent to cast that spell")
    {
        for word in [
            "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
        ] {
            line = line.replace(
                &format!("at least {word} mana was spent to cast it,"),
                &format!("{word} or more mana was spent to cast that spell,"),
            );
        }
        if let Some((head, last)) = line.rsplit_once("it deals damage to ")
            && let Some(target) =
                last.strip_suffix(" equal to the amount of mana spent to cast that spell.")
        {
            line = format!(
                "{}it deals that much damage to {target}.",
                head.replace(
                    "sacrifice this creature and ",
                    &format!("sacrifice {short} and ")
                )
            );
        }
    }
    if line.contains("if this creature attacked this combat and you attacked with ")
        && line.contains(&format!(", exile {short},"))
    {
        for n in 2..=10 {
            if let (Some(total), Some(others)) = (small_number_word(n), small_number_word(n - 1)) {
                line=line.replace(&format!("this creature attacked this combat and you attacked with {total} or more creatures this combat"),
                    &format!("{short} and at least {others} other creatures attacked this combat"));
            }
        }
    }
    line
}
