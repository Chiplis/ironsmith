//! Regressions for mechanisms interrupted in the Claude handoff.
#[path = "cf8_p08/support.rs"]
mod support;
#[path = "cf8_p08/play.rs"]
mod play;

#[test]
fn copied_abilities_retain_source_qualities() {
    use ironsmith::ability::AbilityKind;
    for (name, body, required) in [
        ("Abstruse Archaic", "Mana cost: {4}\nType: Creature — Avatar\nPower/Toughness: 3/4\nVigilance\n{1}, {T}: Copy target activated or triggered ability you control from a colorless source. You may choose new targets for the copy. (Mana abilities can't be targeted.)", vec!["colorless: true"]),
        ("The Peregrine Dynamo", "Mana cost: {3}\nType: Legendary Artifact Creature — Construct\nPower/Toughness: 1/5\nHaste\n{1}, {T}: Copy target activated or triggered ability you control from another legendary source that's not a commander. You may choose new targets for the copy. (Mana abilities can't be targeted.)", vec!["Legendary", "noncommander: true", "other: true"]),
    ] {
        for definition in support::definitions(name, body) {
            let activated = definition.abilities.iter().find_map(|ability| match &ability.kind {
                AbilityKind::Activated(activated) => Some(activated), _ => None,
            }).unwrap();
            let debug = format!("{activated:?}");
            for qualifier in &required { assert!(debug.contains(qualifier), "{name}: missing {qualifier}: {debug}"); }
        }
    }
}

#[test]
fn delayed_death_checks_the_referenced_creatures_last_controller() {
    use ironsmith::target::PlayerFilter;
    let oracle = "Target creature gets +1/-1 until end of turn. When it dies under your control this turn, draw two cards.";
    let body = format!("Mana cost: {{B}}\nType: Instant\n{oracle}");
    for definition in support::definitions("Delayed Death Probe", &body) {
        let program = definition.spell_effect.as_ref().expect("spell program");
        let delayed = program.flattened_default_effects().iter().find_map(|effect|
            effect.downcast_ref::<ironsmith::effects::ScheduleDelayedTriggerEffect>())
            .expect("delayed death watch");
        assert!(delayed.target_tag.is_some(), "the modified target must be captured");
        assert!(delayed.target_filter.is_none(), "control must not be checked on resolution");
        let death = delayed.trigger.downcast_ref::<ironsmith::triggers::ZoneChangeTrigger>()
            .expect("typed death trigger");
        assert!(death.this_object, "only the captured creature may satisfy the watch");
        assert_eq!(death.object_filter.controller, Some(PlayerFilter::You));
        assert_eq!(support::rendered(&definition), oracle);
    }

    // Omitting the controller condition keeps the same captured-object death
    // watch, but must not silently gain a controller restriction.
    let plain = "Target creature gets +1/-1 until end of turn. When it dies this turn, draw two cards.";
    let body = format!("Mana cost: {{B}}\nType: Instant\n{plain}");
    for definition in support::definitions("Unqualified Death Probe", &body) {
        let program = definition.spell_effect.as_ref().expect("spell program");
        let delayed = program.flattened_default_effects().iter().find_map(|effect|
            effect.downcast_ref::<ironsmith::effects::ScheduleDelayedTriggerEffect>())
            .expect("delayed death watch");
        assert!(delayed.target_filter.is_none());
        let death = delayed.trigger.downcast_ref::<ironsmith::triggers::ZoneChangeTrigger>()
            .expect("typed death trigger");
        assert!(death.this_object);
        assert_eq!(death.object_filter.controller, None);
    }
}

#[test]
fn delayed_death_uses_control_at_death_in_live_games() {
    use ironsmith::game_loop::put_triggers_on_stack_with_dm;
    use ironsmith::mana::ManaSymbol;
    use ironsmith::triggers::TriggerQueue;
    use ironsmith::{Target, Zone};

    let oracle = "Target creature gets +1/-1 until end of turn. When it dies under your control this turn, draw two cards.";
    let body = format!("Mana cost: {{B}}\nType: Instant\n{oracle}");
    for definition in support::definitions("Delayed Death Scenario", &body) {
        for (initial_controller, death_controller, expected_cards) in [
            (play::B, play::A, 2),
            (play::A, play::B, 0),
            (play::A, play::A, 2),
        ] {
            let mut game = play::game();
            play::give_mana(&mut game, play::A, ManaSymbol::Black, 1);
            let witness = play::vanilla("Death witness", "{1}", "Human", 4, 4);
            let target = game.create_object_from_definition(
                &witness, initial_controller, Zone::Battlefield,
            );
            for index in 0..3 {
                let card = play::vanilla(&format!("Draw {index}"), "{1}", "Human", 1, 1);
                game.create_object_from_definition(&card, play::A, Zone::Library);
            }
            let mut decisions = play::Script {
                targets: vec![Target::Object(target)],
                ..Default::default()
            };
            play::cast(&mut game, play::A, &definition, &mut decisions);
            play::resolve_all(&mut game, &mut decisions);
            assert!(game.player(play::A).unwrap().hand.is_empty());

            // Changing control after the spell resolves must change whether
            // the captured target satisfies the delayed death condition.
            game.set_current_controller(target, death_controller).unwrap();
            game.move_object_by_game_rule(target, Zone::Graveyard).unwrap();
            let mut queue = TriggerQueue::new();
            put_triggers_on_stack_with_dm(&mut game, &mut queue, &mut decisions).unwrap();
            assert_eq!(game.stack.len(), usize::from(expected_cards > 0));
            play::resolve_all(&mut game, &mut decisions);
            assert_eq!(game.player(play::A).unwrap().hand.len(), expected_cards);
        }
    }
}

#[test]
fn target_controller_pays_that_targets_toughness_as_life() {
    use ironsmith::effect::Value;
    use ironsmith::mana::ManaSymbol;
    use ironsmith::{Target, Zone};

    let oracle = "Destroy target creature unless its controller pays life equal to its toughness. A creature destroyed this way can't be regenerated.";
    let body = format!("Mana cost: {{1}}{{U}}{{B}}\nType: Instant\n{oracle}");
    for definition in support::definitions("Target Toughness Payment Probe", &body) {
        let program = definition.spell_effect.as_ref().expect("spell program");
        let unless = program.flattened_default_effects().iter().find_map(|effect|
            effect.downcast_ref::<ironsmith::effects::UnlessPaysEffect>())
            .expect("controller may pay life");
        let [effect] = unless.cost.costs() else { panic!("one payment effect"); };
        let payment = effect.effect_ref()
            .and_then(|effect| effect.downcast_ref::<ironsmith::effects::PayLifeEffect>())
            .expect("dynamic life payment");
        let Value::ToughnessOf(basis) = payment.amount.unhinted() else {
            panic!("payment must read target toughness: {:?}", payment.amount);
        };
        let destroy = unless.effects[0].downcast_ref::<ironsmith::effects::TaggedEffect>().expect("destroy outcome tag")
            .effect.downcast_ref::<ironsmith::effects::DestroyNoRegenerationEffect>()
            .expect("unregenerable destruction");
        assert_eq!(basis.unhinted(), destroy.spec.unhinted());
        assert_eq!(support::rendered(&definition), oracle);

        for toughness in [2, 5] {
            let mut game = play::game();
            play::give_mana(&mut game, play::A, ManaSymbol::Colorless, 1);
            play::give_mana(&mut game, play::A, ManaSymbol::Blue, 1);
            play::give_mana(&mut game, play::A, ManaSymbol::Black, 1);
            let witness = play::vanilla("Payment witness", "{1}", "Human", 4, toughness);
            let target = game.create_object_from_definition(&witness, play::B, Zone::Battlefield);
            let mut decisions = play::Script {
                targets: vec![Target::Object(target)],
                ..Default::default()
            };
            play::cast(&mut game, play::A, &definition, &mut decisions);
            play::resolve_all(&mut game, &mut decisions);
            assert!(game.object(target).is_some(), "the controller paid to keep the target");
            assert_eq!(game.player(play::B).unwrap().life, 20 - toughness);
        }
    }
}

#[test]
fn craft_linked_copy_survives_direct_and_artifact_compilation() {
    use ironsmith::ability::AbilityKind;
    use ironsmith_core::static_ability_model::StaticAbilityPayload;
    let oracle = "Locus of Enlightenment has each activated ability of the exiled cards used to craft it. You may activate each of those abilities only once each turn.";
    for definition in support::definitions("Locus of Enlightenment", &format!("Type: Artifact\n{oracle}")) {
        let copy = definition.abilities.iter().find_map(|ability| {
            let AbilityKind::Static(ability) = &ability.kind else { return None; };
            let model = ability.canonical_model()?;
            match model.payload {
                StaticAbilityPayload::CopyActivatedAbilities(copy) => Some(copy),
                _ => None,
            }
        }).expect("craft-linked static copy");
        assert!(copy.force_once_each_turn);
        assert_eq!(copy.filter.zone, Some(ironsmith::Zone::Exile));
        assert!(copy.filter.tagged_constraints.iter().any(|constraint|
            constraint.tag.as_str() == "__source_exiled__"
                && constraint.relation == ironsmith::filter::TaggedOpbjectRelation::IsTaggedObject));
        let rendered = support::rendered(&definition);
        assert!(rendered.contains("the exiled cards used to craft it"), "{rendered}");
        assert!(rendered.contains("only once each turn"), "{rendered}");
    }
}

#[test]
fn aura_grant_keeps_the_named_granting_source_through_artifact_compilation() {
    use ironsmith::ability::AbilityKind;
    use ironsmith_core::static_ability_model::StaticAbilityPayload;
    let oracle = "Enchant creature\nEnchanted creature can't attack or block and has \"{7}: Hold for Ransom's controller sacrifices it and draws a card. Activate only as a sorcery.\"";
    for definition in support::definitions("Hold for Ransom", &format!("Type: Enchantment — Aura\n{oracle}")) {
        let grants:Vec<_> = definition.abilities.iter().filter_map(|ability| {
            let AbilityKind::Static(ability) = &ability.kind else { return None; };
            let model = ability.canonical_model()?;
            match model.payload {
                StaticAbilityPayload::AttachedAbilityGrant(grant) => Some(grant),
                _ => None,
            }
        }).collect();
        assert!(!grants.is_empty(),"attached ability grants");
        // Combat restrictions can themselves be granted static abilities.
        // Their position does not identify the separate activated grant.
        let activated=grants.iter().flat_map(|grant|std::iter::once(&grant.ability).chain(grant.additional_abilities.iter()))
            .find_map(|ability|match &ability.kind {ironsmith_core::AbilityKind::Activated(activated)=>Some(activated),_=>None})
            .expect("the Aura grants an actual activated ability in its complete grant set");
        let body = format!("{activated:?}");
        assert!(body.contains("SacrificeTarget"), "{body}");
        assert!(body.contains("SourceReference"), "{body}");
        // The drawing player is the named granting Aura's controller. Lowering
        // now binds it to the granting source itself rather than to the
        // sacrificed-object tag; both name the same player (the sacrificer is
        // that controller), and the runtime test below exercises it.
        assert!(body.contains("ControllerOf(Tagged(TagKey(\"__granting_source__\")))")
            || (body.contains("sacrificed_0") && body.contains("ControllerOf")), "{body}");
        assert!(body.contains("SorcerySpeed"), "{body}");
        let rendered = support::rendered(&definition).to_ascii_lowercase();
        assert!(rendered.contains("enchanted creature can't attack or block"), "{rendered}");
        assert!(rendered.contains("controller sacrifices it and draws a card"), "{rendered}");
        assert!(rendered.contains("activate only as a sorcery"), "{rendered}");
    }
}

#[test]
fn ransom_activation_sacrifices_only_its_own_granting_aura_and_draws_for_that_auras_controller(){
 use ironsmith::{GameState,ObjectId,PlayerId,Zone};
 use ironsmith::ability::AbilityKind;
 use ironsmith::decision::{DecisionMaker,LegalAction};
 fn activate_as(game:&mut GameState,player:PlayerId,source:ObjectId,index:usize,dm:&mut impl DecisionMaker){
  use ironsmith::game_loop::{PriorityLoopState,PriorityResponse,apply_priority_response_with_dm,apply_decision_context_with_dm};
  let action=LegalAction::ActivateAbility{source,ability_index:index};assert!(ironsmith::decision::compute_legal_actions(game,player).unwrap().contains(&action));
  let mut queue=ironsmith::triggers::TriggerQueue::new();let mut state=PriorityLoopState::new(game.players_in_game());let mut progress=apply_priority_response_with_dm(game,&mut queue,&mut state,&PriorityResponse::PriorityAction(action),dm).unwrap();
  for _ in 0..60{if state.pending_activation.is_none(){break}let ironsmith::GameProgress::NeedsDecisionCtx(ctx)=progress else{panic!("{progress:?}")};progress=apply_decision_context_with_dm(game,&mut queue,&mut state,&ctx,dm).unwrap();}assert!(state.pending_activation.is_none());
 }
 let oracle="Enchant creature\nEnchanted creature can't attack or block and has \"{7}: Hold for Ransom's controller sacrifices it and draws a card. Activate only as a sorcery.\"";
 for definition in support::definitions("Hold for Ransom",&format!("Type: Enchantment — Aura\n{oracle}")){for grantor in [play::A,play::C]{
  let mut game=play::game();game.turn.active_player=play::B;game.turn.priority_player=Some(play::B);
  let body=play::vanilla("Ransom host","{0}","Soldier",2,2);let first=game.create_object_from_definition(&body,play::B,Zone::Battlefield);let second=game.create_object_from_definition(&body,play::B,Zone::Battlefield);
  let aura_a=game.create_object_from_definition(&definition,play::A,Zone::Battlefield);let aura_c=game.create_object_from_definition(&definition,play::C,Zone::Battlefield);
  assert!(game.attach_object_to_target(aura_a,ironsmith::object::AttachmentTarget::Object(first)));assert!(game.attach_object_to_target(aura_c,ironsmith::object::AttachmentTarget::Object(second)));
  let (host,aura,other_host,other_aura)=if grantor==play::A{(first,aura_a,second,aura_c)}else{(second,aura_c,first,aura_a)};let aura_stable=game.object(aura).unwrap().stable_id;
  for player in [play::A,play::C]{game.create_object_from_definition(&body,player,Zone::Library);}
  game.refresh_continuous_state().unwrap();for id in [host,other_host]{assert!(!game.can_attack(id));assert!(!game.can_block(id));}
  let index=game.current_abilities(host).unwrap().iter().position(|ability|matches!(&ability.kind,AbilityKind::Activated(_))).expect("host has the actual granted activated ability");
  play::give_mana(&mut game,play::B,ironsmith::mana::ManaSymbol::Colorless,7);let mut dm=play::Script::default();activate_as(&mut game,play::B,host,index,&mut dm);
  assert_eq!(game.object(aura).unwrap().zone,Zone::Battlefield,"the source is sacrificed on resolution, not as the host's activation cost");assert_eq!(game.player(play::B).unwrap().mana_pool.total(),0);
  ironsmith::game_loop::resolve_stack_entry_with(&mut game,&mut dm).unwrap().expect_complete();let departed=game.find_object_by_stable_id(aura_stable).unwrap();assert_eq!(game.object(departed).unwrap().zone,Zone::Graveyard);
  assert_eq!(game.object(host).unwrap().zone,Zone::Battlefield);assert_eq!(game.object(other_aura).unwrap().zone,Zone::Battlefield,"same printed name is not an identity link");
  assert_eq!(game.player(grantor).unwrap().hand.len(),1);assert_eq!(game.player(if grantor==play::A{play::C}else{play::A}).unwrap().hand.len(),0);assert_eq!(game.player(play::B).unwrap().hand.len(),0,"activating host controller is not the named Aura's controller");
  game.refresh_continuous_state().unwrap();assert!(game.can_attack(host));assert!(game.can_block(host));assert!(!game.can_attack(other_host));assert!(!game.can_block(other_host));
 }}
}
