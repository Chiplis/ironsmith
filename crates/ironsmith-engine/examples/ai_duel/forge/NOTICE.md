# Forge AI for IronSmith

Copyright (C) 2011 Forge Team

This directory contains a modified Rust port of parts of
[Forge's AI](https://github.com/Card-Forge/forge/tree/fc19c0fcfd890978d8028436c04c78a3dc8413bb/forge-ai/src/main/java/forge/ai)
and the [AI profiles](https://github.com/Card-Forge/forge/tree/fc19c0fcfd890978d8028436c04c78a3dc8413bb/forge-gui/res/ai).
The reference checkout is `fc19c0fcfd890978d8028436c04c78a3dc8413bb`.
IronSmith modifications dated 2026-12-15 and 2026-12-16 include translation to Rust,
compiled effect analysis, and adaptation to IronSmith decision contexts.

The port is free software under the GNU General Public License version 3
or, at your option, any later version. It comes without any warranty,
including the implied warranties of merchantability or fitness for a
particular purpose. See [COPYING](COPYING) for the full license.

## Scope

| Source in Forge | IronSmith implementation |
| --- | --- |
| AiController, ComputerUtil and CounterAi | [mod.rs](mod.rs) handles redraws, land choices, priority and per-spell counter decisions |
| CreatureEvaluator and GameStateEvaluator | [evaluate.rs](evaluate.rs) scores creatures, other permanents and cards in hand |
| AiAttackController and ComputerUtilCard | [siege.rs](siege.rs) assigns attackers to planeswalkers, battles and defending players. The port infers an ultimate from the highest loyalty payment above starting loyalty. |
| AiAttackController, AiBlockController and ComputerUtilCombat | [combat.rs](combat.rs) estimates exchanges and proposes declarations |
| ComputerUtil and AiAttackController | [forecast.rs](forecast.rs) tests the risk of counterattacks with prospective attackers excluded from the available blockers |
| ComputerUtilCombat and ComputerUtil.canRegenerate | [combat_predict.rs](combat_predict.rs) predicts block-trigger power and toughness bonuses (bushido, flanking, rampage and affordable self pumps), canRegenerate, shieldDamage, dealsDamageAsBlocker, canDestroyAttacker, canDestroyBlocker, attackerWouldBeDestroyed, blockerWouldBeDestroyed and the lifeInDanger family. The named exceptions are recognized from compiled effects: a block trigger that destroys or relocates the blocker (Sylvan Basilisk, Elven Warhounds), an attached Equipment that exiles a combatant (Godsend), a power exchange or size copy on blocking (Serene Master, Shape Stealer), a damage life floor (Worship, Elderscale Wurm) and halved opposing counters (Vorinclex). [combat.rs](combat.rs) applies these predictions to each block in its exchanges |
| AiAttackController (doAssault attack costs, the declareAttackers limit and exalted attacks, the exalted part of notNeededAsBlockers, countExaltedBonus and reinforceWithBanding) and CombatUtil.getAttackCost | [attack_rules.rs](attack_rules.rs) reads compiled attack taxes, including dynamic amounts such as Sphere of Safety's, and limits on attackers in each combat or against a player. It leaves unaffordable attackers out of the assault estimate, paying first for unblockable attackers and tramplers, and drops the attackers it cannot pay for in Forge's declaration order (committed attackers, then sortAttackers over notNeededAsBlockers, or descending power in the assault), as Forge's payment after the declaration does. With a limit it declares by aggression 6 up to the limit. It counts exalted from compiled attacks-alone +1/+1 triggers and recognizes Rafiq of the Many and Battlegrace Angel from attacks-alone grants of double strike and lifelink. With more than two exalted instances or such a grant it attacks with a single creature, and it applies Forge's isEffectiveAttacker comparison of unmodified damage with the exalted count. [forecast.rs](forecast.rs) keeps one blocker home when an opposing exalted attack, doubled by double strike, would leave us within 3 life. Creatures with banding that are not needed as blockers join the best attacker's band, which is recorded in memory because the declaration has no band field. Finest Hour and the filter of bands with other are not recognized |
| AiAttackController (isEffectiveAttacker, the HasAttackEffect hint, doLightmineFieldAttackLogic, doRevengeOfRavensAttackLogic, Season of the Witch, Rabble Rousing against Darien and Kazuul, and Beastmaster Ascension in doAssault) and ComputerUtilCombat.combatTriggerWillTrigger | [attack_hazards.rs](attack_hazards.rs) makes an attacker effective when one of our attack or attacks-and-isn't-blocked triggers would trigger for it, including a trigger of a source already declared or committed (forced and remembered attackers count wherever they sort, as Forge adds them to combat first; attacks-alone triggers only with a single candidate), and skips attackers without toughness. Trigger.requirementsCheck is ported as the "attacks while you control" presence and the intervening-if or "while" condition evaluated in the current state (a condition that can't be decided before the event doesn't reject). HasAttackEffect is set by hand in Forge scripts (about half of the creatures with their own attack trigger carry it, whatever the effect), so it can't be read from compiled effects: an unconditional attack trigger of the creature itself with any effect stands in for it and for annihilator, so a creature that survives a harmless block attacks for it. Scripts without the hint on such a trigger, and conditional triggers that carry it, diverge. An attacker evaluated after a declared or committed battle cry source is reassessed with the predicted power bonus. Revenge of Ravens ignores the drain when we can't lose life, can't lose the game, or don't lose for 0 or less life. The card logics are recognized from compiled triggers: Season of the Witch from an end step destruction of untapped creatures that didn't attack (every creature attacks), Lightmine Field from a one-or-more-attackers trigger that damages each attacker (attackers whose toughness does not exceed the attacker count, plus the strongest blocker's power for profiles that don't play aggro, stay home), Revenge of Ravens from a defending attacks-you trigger that drains the attacker's controller (only forced attackers when the drain reaches our life), Rabble Rousing, Darien, King of Kjeldor and Kazuul, Tyrant of the Cliffs from counted token makers on attack, on damage to their controller and on an opposing attack (no attack beyond the forced attackers when theirs outnumber ours outside an assault), and Beastmaster Ascension from a quest counter attack trigger (assault when enough creatures can attack to reach seven counters). Peacewalker Colossus, Masako the Humorless, Reconnaissance (simulation only), Finest Hour, the Laboratory Maniac threshold of notNeededAsBlockers and the trigger check inside the aggression 6 exalted and limited attacks are not ported |
| DestroyAi and ComputerUtilCard | [land_removal.rs](land_removal.rs) evaluates exchanges of lands and selects an opposing land |
| AiAttackController.SpellAbilityFactors (HasCombatEffect, HasBlockEffect, HasAttackEffect Blocked and afflict), CreatureEvaluator (SacrificeEndCombat) and DamageAiBase.avoidTargetP (LikeLifeLink) | [combat_hints.rs](combat_hints.rs) recognizes the hand-authored combat SVars from compiled triggers of the creature itself. HasCombatEffect is a trigger on damage the creature deals to anything but a player or on damage dealt to it (enrage, "a source deals damage to"); HasAttackEffect Blocked and afflict are a becomes-blocked trigger; HasBlockEffect is a blocks trigger. A trigger that only schedules the creature's sacrifice at end of combat counts for none of them. The attacker's combat effect joins lifelink and wither in the certain-block and harmless-block tests of [combat.rs](combat.rs) and the aggression 6 test of [attack_rules.rs](attack_rules.rs); a blocker with a combat or block effect that survives the attacker clears canKillAllDangerous like a lifelink or wither blocker, while dangerousBlockersPresent still reads only lifelink and wither. Of the 105 front faces scripted with HasCombatEffect or HasBlockEffect, 100 are recognized; Essence Sliver, Greatbow Doyen and Saskia the Unyielding (damage by other creatures), Perimeter Captain (blocks by other creatures) and Paladin of Prahv (not compiled from its Forge oracle text) are not. The shapes over-apply: about 31 creature scripts with a dealt-damage trigger, 24 with a deals-damage trigger, 81 with a blocks trigger and 70 with a becomes-blocked trigger or afflict carry no hint. SacrificeEndCombat is an attack or block trigger that schedules an end of combat sacrifice of the creature (all eight scripts), worth -40 in [evaluate.rs](evaluate.rs) unless the defender term applies. LikeLifeLink is an Aura, whoever controls it, whose trigger gains its controller the damage the enchanted creature deals (Spirit Link, Armadillo Cloak); it counts as lifelink for SelfDamage pings in [damage_logic.rs](damage_logic.rs). ComputerUtilCombat.checkAttackerLifelinkDamage and ReplaceDamageAi read LikeLifeLink from the creature's own SVars, which no creature script sets, so lifelink predictions in [combat_predict.rs](combat_predict.rs) are unchanged |
| ComputerUtil and SpecialCardAi | [tribute.rs](tribute.rs) chooses sacrifice payments, including a persistent preference after an exile |
| ComputerUtil.getCardPreference, choosePermanentsToSacrifice and AiController.getCardsToDiscard | [tribute.rs](tribute.rs) recognizes sacrifice and discard hints from graveyard recursion, madness and flashback, a land-recursion permanent, free mana artifacts, a source improved by its own sacrifice ability, and the ExceptSelf, Lethal and OpponentOnly sacrifice effects |
| SpecialCardAi | [exile.rs](exile.rs) and [chain.rs](chain.rs) choose optional exile targets and evaluate the risks of giving opponents a copy |
| SpellAbilityAi and ability handlers | [spell.rs](spell.rs) derives strategy from compiled effects, costs, modes, filters and target requirements |
| AlterAttributeAi, SkipPhaseAi, UnattachAi | [attribute.rs](attribute.rs) ranks suspect targets, checks saddle and solve status, and chooses a player for skipped phases |
| MutateAi, CloneAi, EncodeAi, HauntAi, MeldAi | [merge.rs](merge.rs) chooses recipients, copy sources and the top face of a merged permanent |
| SetStateAi | [state.rs](state.rs) compares forms on private game copies and checks the outcome of hypothetical combat |
| PermanentCreatureAi | [ambush.rs](ambush.rs) recognizes combat effects on flash creatures and distinguishes defense from general combat use |
| ChangeTargetsAi | [magnet.rs](magnet.rs) checks the current targets, life payment and legality of redirecting the spell or ability to its source |
| DigUntilAi | [consult.rs](consult.rs) infers whether a match remains from the registered deck and visible cards |
| ScryAi, SurveilAi, DigAi and DigUntilAi | [scry.rs](scry.rs) times scry and surveil spells and abilities, recognizes BestOpportunity, pays X and life costs, and decides X, battlefield, exile and any-number digs and targeted reveal-until spells; [library.rs](library.rs) chooses a DigForCreature card |
| DebuffAi | [debuff.rs](debuff.rs) selects a creature with a keyword to remove |
| VoteAi and ComputerUtil | [voting.rs](voting.rs) handles vote timing, named options, votes for cards and votes for players |
| ComputerUtilMana and GameStateEvaluator | [production.rs](production.rs) estimates available mana, including sources that require payment, and scores land production |
| RepeatEachAi, RepeatAi and ChooseGenericAi | [process.rs](process.rs) assesses repeated effects, chooses X and reconsiders costs at each payment |
| ChooseGenericAi.chooseSingleSpellAbility | [generic.rs](generic.rs) recognizes the AILogic$ of a generic choice from compiled instructions: FoodOrTreasure, Phasing, Fatespinner, CombustibleGearhulk and SinProdder, the Fate Reforged sieges (Khans or Dragons) and other as-enters choices that gate the permanent's triggered abilities (Brotherhood, Mirran, Legion: the first choice), SoulEcho from an opponent's option to turn damage to us into counter removal, Random from an opponent's guess about our revealed hand and from an unless choice that only draws us a card, and BestOption from a chosen card type followed by a sweeper. A siege takes Dragons when its Dragons ability triggers at the beginning of a step or phase, which reproduces the authored choice of all five sieges |
| AiController and ChooseNumberAi | [bids.rs](bids.rs) chooses secret bids, life payments, sweep thresholds and draw counts |
| PlayerControllerAi and ComputerUtilCard | [choices.rs](choices.rs) ranks prompt choices and checks constraints |
| ComputerUtil, PlayerControllerAi, DigMultipleAi, PeekAndRevealAi and RearrangeTopOfLibraryAi | [library.rs](library.rs) evaluates scry and surveil choices, orders retained cards and decides whether to shuffle |
| ChooseTypeAi and ComputerUtilCard | [tribe.rs](tribe.rs) and [kinds.rs](kinds.rs) compare creature, card and land types in the relevant zones and break ties in Java map order |
| PlayerControllerAi and FlipCoinEffect | [chance.rs](chance.rs) handles coin calls, retained flips, ignored dice, payment and exchanges |
| FlipACoinAi, RollDiceAi, BidLifeAi, AiController.confirmBidAction and PlayerControllerAi.announceRequirements | [chance.rs](chance.rs) recognizes PhaseOut (a flip whose win phases the source out, played only when lethal damage on the stack threatens it), Bangchuckers (a win dealing damage to any target and a loss damaging the source: at an end step, the first opponent who can lose life, else the first opposing creature) and KillOrcs (a flip modifying a target creature: at an end step, the first opposing creature), and RollDiceAi's Combat logic for a roll that pumps the source by its result (attacking unblocked or blocking). Other activated rolls follow RollDiceAi's cost gate: a cost with mana or {T} waits for the end step before our turn, any other cost (sacrifice, loyalty) is always paid. Other flips are played. RepeatAi.confirmAction declines Delina, Wild Mage's extra roll. [bids.rs](bids.rs) plays an auction for the best creature of the preferred defender or the opposing counterable spell on top of the stack, raises while the bid is below 8 (10 when the prize draws cards, Pain's Reward) and leaves more than 5 life, bids the minimum, and pays up to N of the mana left over when paying any amount prevents N damage (PowerLeakMaxMana.N, Power Leak). RepeatAi's MaxY (Rottenmouth Viper) falls through to Java's default, and IronSmith asks no question there |
| CountersPutAi, CountersRemoveAi, CountersMultiplyAi, CountersMoveAi and CountersPutOrRemoveAi | [counter_choice.rs](counter_choice.rs) ranks recipients, evaluates counter types and chooses whether to add or remove one |
| EarthbendAi | [earth.rs](earth.rs) checks whether a self-sacrifice cost is payable, then ranks the eligible lands |
| TwoPilesAi, AiController and PlayerControllerAi | [piles.rs](piles.rs) separates card groups and evaluates public and face-down pile choices |
| PlayerControllerAi.sideboard | [sideboard.rs](sideboard.rs) applies swap plans and profile rules between games |
| ChangeCombatantsAi | [who.rs](who.rs) selects the weakest opposing defender other than the source controller |
| ChoosePlayerAi | [who.rs](who.rs) selects among eligible seats using the compiled effects and public board state |
| AiController and ChooseDirectionAi | [binary.rs](binary.rs) compares neighboring players, mana value parity and power for direction and odd/even choices |
| ComputerUtilCard and spell timing | [timing.rs](timing.rs) evaluates threats, removal, combat tricks, life, and library thresholds |
| AiProfileUtil and AiProps | [profile.rs](profile.rs) stores the settings used by the port for Default, Cautious, Experimental and Reckless |
| AiController and SpellAbilityAi | [optional.rs](optional.rs) checks buyback, kicker and combined optional mana costs |
| CreatureAi, PermanentAi, AttachAi | [permanent.rs](permanent.rs) and [equipment.rs](equipment.rs) check flash timing, restrictions and whether to move Equipment |
| AttachAi | [attach.rs](attach.rs) infers the attach logic of an Aura spell from its compiled control, graveyard enchant, damage-draw trigger, curse and boon effects. It ports the control, reanimate, Curiosity, keep-tapped and pump preferences and the player choice for curses. [equipment.rs](equipment.rs) recognizes InstantReequipPowerBuff from a power bonus and an attach ability limited to our creatures |
| AttachAi (the NonStackingAttachEffect hint in attachAICursePreference, attachAIPumpPreference and the curse reattachment) | [attach.rs](attach.rs) recognizes a non-stacking Aura or Equipment from compiled effects on the attached object: restrictions on attacking, blocking, untapping or activating, NonStackingKWList keywords, granted abilities with a tap cost, a set base power and toughness, name, color or type, and loss of abilities, plus the attachment's own activated abilities and a tap trigger on entry. A power or toughness bonus, any other trigger or any other static ability makes it stacking. Such a curse Aura spell uses a port of attachAICursePreference (useful curse keywords, the can't attack and can't block filters, then the same-name filter, getBestAI and acceptableChoice). Other curses keep the role ranking. The pump preference, Equipment targeting in [equipment.rs](equipment.rs) and the sacrifice reattachment of a disabling Aura skip creatures that already carry an attachment with the source's name. A scan of the 1,797 Auras and Equipment in cards.json against the 154 hinted Forge scripts finds 150 of them there (Fight or Flight is not an attachment, and Ensoul Ring, Fowl Play and Loose in the Park are missing). The recognizer catches 90 and misses 60. 45 of the misses have triggers (Curse of Chains, Genju, Mortal Wound, Kudzu and similar). The other 15 have prevention, redirection, granted triggers, entry counters, haste, unblockability, umbra armor or untap rules (Defang, Pariah, Pendrell Flux, Fylgja, Instill Energy, Hot Soup, Crab Umbra, Urban Burgeoning). It also flags 218 of the 1,647 unhinted cards of the same shapes, such as Pacifism, Arrest, Claustrophobia, Flight and Lightning Greaves, because the authored hint is inconsistent. The doTriggerNoCost refusal for a triggered Equipment move onto a creature equipped by a same-name copy is not ported, because IronSmith has no port of that trigger path |
| CountersProliferateAi | [proliferate.rs](proliferate.rs) compares gains to activation costs and chooses recipients |
| SpecialCardAi | [intuition.rs](intuition.rs) groups search results by name and utility. [donate.rs](donate.rs) recognizes drawbacks and chooses recipients |
| ChangeZoneAi | [blink.rs](blink.rs) evaluates exile and return choices, loyalty, harmful counters, attachments and entry triggers |
| ChangeZoneAi | [change_zone.rs](change_zone.rs) chooses graveyard targets to return, times library searches and creatures put from hand, picks the card for a hidden-zone change and falls back to our own permanents for a forced bounce |
| ComputerUtil.isETBprevented | [etb_prevented.rs](etb_prevented.rs) reads the battlefield entry restrictions of IronSmith's effect store, where Grafdigger's Cage, Soulless Jailer and Worms of the Earth compile, for a card moving from its current zone. ManifestAi and CloakAi test the face-down copy of the top card (or the hand card chosen) in [tokens.rs](tokens.rs) before its face is considered, so Cage stops every manifest from the library and Worms of the Earth none; the untargeted return of the source itself to the battlefield (Reassembling Skeleton) is not played in [change_zone.rs](change_zone.rs). Containment Priest's exile is a ReplaceWith, not CantHappen, so it prevents nothing in Forge either. Targeted returns such as Reanimate don't consult the check |
| SpecialCardAi | [loyalty.rs](loyalty.rs) scores loyalty abilities and chooses costs and targets |
| SpecialCardAi | [backlash.rs](backlash.rs) handles reflected and conditional damage |
| SpecialCardAi | [survival.rs](survival.rs) weighs creature discards against a registered deck and ranks the revealed search candidates |
| SpecialCardAi, ScryAi and CountersPutAi | [charge.rs](charge.rs) chooses when to spend charge counters and how many to remove. ChargeToBestCMC and ChargeToBestOppControlledCMC are recognized from another ability of the source that reads the charge count as a mana value: putting a creature card from hand onto the battlefield (the registered deck stands in for the library) or destroying each nonland permanent. A charge counter is added while the count is below the most common mana value at or above it |
| SpecialCardAi | [energy.rs](energy.rs) evaluates power-based energy boosts, threats and combat commitments |
| ActivateAbilityAi, DrainManaAi, DamageEachAi and AnimateAllAi | [timing.rs](timing.rs) selects players, checks land control and predicts attacks for mass animations |
| ZoneExchangeAi | [equipment.rs](equipment.rs) evaluates Aura Swap and the legal choices at resolution |
| AiController and SpellAbilityAi | [entrance.rs](entrance.rs) checks the targets and drawbacks of entering permanents |
| AiController.checkCurseEffects and canPlaySpellOrLandBasic, ComputerUtil.getDamageForPlaying and getDamageFromETB, ComputerUtilCard.checkNeedsToPlayReqs, the NonStackingEffect hint and the Chalice of the Void X choice of PermanentAi | [punishers.rs](punishers.rs) recognizes the AICurseEffect logics from compiled triggers: a cast trigger countering the spell unconditionally (ChaliceOfTheVoid and CounterEnchantment), a cast trigger countering it if a card with the same name is counted (BazaarOfWonders, which like Forge checks graveyards and the curse permanents only), an entry trigger of another permanent destroying the entering creature (DestroyCreature) and a mana trigger destroying a land tapped outside its controller's turn (NonActive). It adds the constant damage and life loss of cast triggers and entry triggers aimed at the player who cast the spell or controls the entering permanent, including a loss with an unless cost, and refuses the spell or land when the total reaches our life. A noncreature permanent whose only abilities are rules for players (Leyline of Sanctity) is not cast again while we control one that no opposing Aura enchants; Forge's authored NonStackingEffect list (411 scripts, including triggered and activated abilities) is not otherwise recognized. A noncreature permanent whose mandatory entry trigger has no legal target, the NeedsToPlay shape of Equipment like Utility Knife, waits for one ([entrance.rs](entrance.rs)). A Chalice is recognized from X charge counters on entry and its own counter trigger on matching mana value; its X is the first value not covered by another Chalice that hits more than three opposing cards outside hand and library, at least twice ours. Forge counts the libraries too, which are hidden here. Static NeedsToPlay filters, NeedsToPlayVar and the BuffedBy hint are not ported. PlayMain1 is approximated by the anthem and Equipment checks of castPermanentInMain1 in [permanent.rs](permanent.rs) |
| Triggered choices | [pending.rs](pending.rs) remembers public identities during priority, including automatic passes |
| PlayerControllerAi and AiController | [payment.rs](payment.rs) selects convoke, delve, improvise and waterbend sources and chooses cards for forage and collect evidence |
| AiAttackController and AiCostDecision | [exert.rs](exert.rs) and [enlist.rs](enlist.rs) rank attackers and helpers for optional combat costs |
| ComputerUtilMana and SpecialCardAi | [lotus.rs](lotus.rs) reserves single-use mana sources and checks alternate payments |
| AiController.chooseSaToActivateFromOpeningHand, filterLandsToPlay and the Living End mode, ComputerUtilCard.getBestLandAI and ComputerUtil.scoreHand | [opening.rs](opening.rs) takes every opening-hand action, keeping one copy of a card that is legendary or makes itself legendary (Leyline of Singularity, Gemstone Caverns) and moving an action that exiles a card from hand (Gemstone Caverns) last. getBestLandAI prefers a missing Urza's Mine, Tower or Power-Plant, recognized from the Urza's subtypes of a land with a mana ability. A legendary land is not played while we control one with its name unless its trigger on going to the graveyard from the battlefield fetches a land (Flagstones of Trokair); Forge excepts that card by name. The Living End mode applies while a card without mana cost, with suspend and a mass reanimation program remains in the registered deck; it cycles with ten or more library cards and life above twice the life cost, plays cascade spells by graveyard and battlefield creature counts or when combat is lethal, and scores a hand holding the card ten points lower per copy |
| ChooseSourceAi | [source.rs](source.rs) checks incoming damage and selects a source for prevention |
| ComputerUtil | [threat.rs](threat.rs) checks stack effects, pending counters and redundant removal |
| SpecialCardAi, CountersPutAi and AnimateAi | [barrens.rs](barrens.rs) predicts land animation in combat and reserves the land until the second main phase |
| SpecialAiLogic (Aristocrat, AristocratCounters), PumpAi and CountersPutAi | [aristocrat.rs](aristocrat.rs) recognizes a sacrifice of another creature that pumps the source or puts a +1/+1 counter on it, and activates it to save or win combat for the outlet or to add lethal damage |
| AnimateAi | [animate.rs](animate.rs) applies the phase restrictions and the low-life check, evaluates an activated animation into a creature on a private copy, predicts whether that copy attacks or blocks and chooses the best target to animate. It recognizes PTByCMC from power and toughness equal to the target's mana value and ValuableAttackerOrBlocker from a noncreature artifact we control becoming an artifact creature |
| SpecialCardAi and ChooseColorAi | [nyx.rs](nyx.rs) evaluates devotion, available mana and follow-up plays |
| ComputerUtilCard.chooseColor, PlayerControllerAi.chooseCardName and PlayerControllerAi.chooseKeywordForPump | [color_choice.rs](color_choice.rs) reads the AILogic$ of a color choice from the instruction that consumes the color: an opponent cast restriction or protection from the chosen color (MostProminentInHumanDeck), an attack restriction (MostProminentHumanCreatures), mana of the chosen color (MostProminentInComputerDeck, or ButGreen beside a fixed color the source also makes), an anthem for our creatures (MostProminentComputerControls), "choose two colors" (MostProminentDualInComputerDeck), a color added to every card (MostProminentKeywordInComputerDeck, always white), an upkeep choice by each player (MostProminentInActivePlayerHand), protection for our creatures this turn (MostProminentAttackers) and a menu of mass bounces by color (MostExcessOpponentControls). Any other entry color choice counts all our cards. Opposing cards count only in public zones, and our library is estimated from the registered deck. A named card follows RandomInComputerDeck when each player names and reveals their own top card, BestCreatureInComputerDeck when an opponent's effect makes us name before it takes a creature, and otherwise the first opposing nonland card in game order. Keyword menus follow chooseKeywordForPump. MostProminentInHumanDeck and the other library-reading name logics, MostProminentInGame, MostProminentPermanent and HighestDevotionToColor are not ported |
| ComputerUtilCard and AiController | [trick.rs](trick.rs) reserves mana for a combat trick and evaluates whether it saves or kills a creature or adds enough damage |
| BalanceAi | [balance.rs](balance.rs) evaluates losing permanents and cards in hand against the opponent with the smallest battlefield |
| ClassLevelUpAi | [level.rs](level.rs) checks immediate triggers granted by the next Class level |
| RollPlanarDiceAi | [planar.rs](planar.rs) selects a roll policy from the compiled chaos ability and checks board, timing and profile restrictions |
| FogAi | [fog.rs](fog.rs) reserves mana, compares expected damage with the danger threshold and checks for existing prevention |
| FogAi SeriousDamage and SpecialCardAi.GideonBlackblade | [fog.rs](fog.rs) recognizes SeriousDamage (Spike Weaver) from an activated prevention of all combat damage this turn whose cost removes a +1/+1 counter from its source: after the fog-deck and buyback checks it fogs when the predicted damage exceeds a quarter of our life (integer division), reaches 5, or our life is below a third of our starting life. [loyalty.rs](loyalty.rs) recognizes GideonBlackblade from a loyalty ability granting the choice of vigilance, lifelink or indestructible to up to one other target creature we control, bypassing PumpAi's combat checks, and targets our best creature. Without a legal target it passes: consider is willing, but the script's ConditionDefined$ Targeted then fails SpellAbilityAi.checkConditions |
| EffectAi | [effect.rs](effect.rs) recognizes the AILogic$ of an Effect from its compiled instruction: BeginningOfOppTurn from an opponents-can't-cast-spells (any spell) or can't-activate restriction for the turn, KeepOppCreatsLandsTapped from an untap restriction on both creatures and lands, PeaceTalks from an attack restriction for this turn and next turn, NoGain from an opponents-can't-gain-life restriction, Burn from restrictions ahead of a damage instruction (scored as that damage instruction alone), ChainVeil from an extra loyalty activation, NonCastCreature from an exile replacement for creatures entering without being cast, RedirectSpellDamageFromPlayer from a redirection of a spell's next damage to its controller, RestrictBlocking from a granted block cost (paying half the affordable X) NeedCreatures:3 from an emblem whose only ability is an unconditional +1/+1 anthem (Gideon, Ally of Zendikar's hint has no compiled counterpart, so the threshold is fixed for that shape) and Always from any other anthem emblem (every other such script in the pinned cardsfolder uses AILogic$ Always). Effect heads without AILogic$ (other untap restrictions such as Misstep and Mana Vapors, and opponents' bans on a narrower set of spells such as Ranger-Captain of Eos) are refused, as checkApiLogic does. After a willing logic, chkDrawbackWithSubs is read only for a later draw for us (DrawAi's untargeted drawback check); other subabilities are accepted. Pump, CantRegenerate (including ComputerUtil's noRegen), Evasion, Prevent, Bribe, WillCastCreature, Main1, Main2, Fight, Always outside anthem emblems, the Stackable$ False check and doTriggerNoCost are not ported |
| LegendaryRuleAi | [tribute.rs](tribute.rs) chooses a legend to keep and compares ki or ice counters when appropriate |
| LifeExchangeAi, LifeExchangeVariantAi, PowerExchangeAi, ControlExchangeAi, ControlGainAi and ControlGainVariantAi | [exchange.rs](exchange.rs) chooses opponents and ranks permanents for exchanges and control changes |
| FightAi | [fight.rs](fight.rs) evaluates pairs of creatures, power-based damage and the probability of trading. AILogic$ PowerDmg of PumpAi, CountersPutAi and DamageDealAi is recognized from a pump or +1/+1 counter followed by damage equal to the creature's power, and the TargetMax$ 2 branch from up to two creatures that each deal damage equal to their power to one target, including Java's bonus that accumulates across candidate pairs |
| PumpAi and PumpAiBase | [pump.rs](pump.rs) selects targets for keyword and -X/-X curses, picks our creature with the greatest power for ContinuousBonus (a boost lasting while the source stays tapped), and pays the maximum X for +X/+X. AILogic$ HighestPower is not ported: its only life-gain user, Wall of Reverence, is a trigger and never reaches priority scoring, and spells of the same shape without the logic (Soul's Grace) stay ordinary pumps |
| PumpAllAi | [pump_all.rs](pump_all.rs) reads mass power and toughness changes from compiled instructions. It applies the -X/-0 combat check, compares the creatures a curse would kill with the +200 margin, tests each of our creatures with shouldPumpCard (including the single-attacker declaration for a pumped copy, the haste chances for a summoning sick creature, and the sacrificed and 0-power host checks), pumps against a threat on top of the stack, targets the strongest opponent with a curse and ourselves otherwise, and recognizes UntapCombatTrick from an untap of the pumped creatures (the tagged pumped set or the same filter). The non-combat haste chance ignores the extra mana of the pump itself when checking the tap ability's mana cost. A sacrifice in an activation cost stands in for the AIPreference check. The doTriggerNoCost shortcut for our own creatures is checked by the comparison only, as optional triggers are not routed to it |
| PumpAi card logics, SpecialCardAi.PowerStruggle and CountersPutAi.doMoveCounterLogic | [pump_logic.rs](pump_logic.rs) recognizes SwitchPT from a switch of the source's power and toughness, the MoveCounter logic of the Spikes from a +1/+1 counter removed from the source to put one on a target creature (IsCounterUser when another ability of the source also removes +1/+1 counters), Main1IfAble from a pump whose bonus grows when it is cast during our main phase, PumpForTrample from a trample grant to all creatures without a power change, SameName from an exile of a target creature and the other creatures with its name, and SacOneEach from an attack trigger that targets a permanent of each player for those players to sacrifice |
| TokenAi | [tokens.rs](tokens.rs) checks the phase, token abilities and available blocks |
| TokenAi and ManifestBaseAi | [tokens.rs](tokens.rs) pays the maximum X for X tokens, attaches Role tokens to our best creature or, for a curse Role, the opponent's, sends tokens entering attacking to the planeswalker or battle their source attacks, accepts an optional token for an attacking creature's controller only during an allied attack, and times and chooses a card manifested from hand |
| ComputerUtilAbility | [ordering.rs](ordering.rs) ranks actions and sorts creature spells within their original slots |
| SpecialCardAi | [special.rs](special.rs) recognizes selected strategies by compiled effect sequences, costs and counters |
| PlayerControllerAi and AiAttackController | [controller.rs](controller.rs) and [multiplayer.rs](multiplayer.rs) support multiple seats and select opponents |
| GameStateEvaluator, GameSimulator and SpellAbilityPicker | [simulation.rs](simulation.rs), [projection.rs](projection.rs) and [announcement.rs](announcement.rs) score actions, project combat and compare choices |
| SimulationController.effectCache (CachedEffect, possiblyCacheResult, shouldSkipTarget) and GameSimulator.resolveStack | [simulation.rs](simulation.rs) caches the score change of a single-target announcement that did not improve the board, keyed by original host, ability and original target, and skips that target in later announcements of the same search while the target's card score is unchanged; [announcement.rs](announcement.rs) applies the skips to the target cursor. Each branch resolves the stack to empty with state-based actions and new triggers after every resolution |
| SpellAbilityAi, ComputerUtilCost and PlayerControllerAi | [costs.rs](costs.rs) applies the shared activation gates, the willPayCosts checks for life, discard, sacrifice and counter costs, and the decision to pay an unless cost, both for unless payments ("<cost> to prevent effect?") and for unless actions such as "unless that player discards a card" ("Perform alternative action to prevent effect?", answered when the source offers exactly one unless action) |
| DiscardAi and AiController.getCardsToDiscard | [discard.rs](discard.rs) ports checkApiLogic, discardTargetAI and the X count for direct discard spells, and chkDrawback for a fixed discard after a draw, which leaves DrawAi.canLoot in [draw.rs](draw.rs) to decide (Faithless Looting). DiscardUncastableAndExcess is recognized on a spell in which one player discards any number of cards and then draws exactly that many, or after which a target player reveals their hand (Illuminate History, Fervent Mastery and Last Rites); the same words on an ability (Cavalier of Flame) or with an extra card (Into the Night) carry no AILogic in Forge, nor does an aftermath half with them (Chance of Leave // Chance, recognized by its cast-only-from-graveyard restriction). It discards the creatures and other cards we can't cast and, with five lands in hand, the lands, capped by the largest hand of any player including our own, as Forge does. Its zero-card draw drawback declines near an empty library unless a Laboratory Maniac effect can win (DrawAi.targetAI). Mana sources include the lands in hand, and each source tried rolls the mana reservation chance. UnlessAtLife.N (Professor Onyx) is an optional discard whose refusal loses N life, inside a loop over the source controller's opponents and answered only for an opponent (each player's version, The Death of Gwen Stacy, is Forge's GenericChoice), accepted at or below twice that loss, Onyx's authored threshold of 6. Always (Mox Diamond) raises the minimum of the optional discard that replaces the source entering the battlefield. The DoNotDiscardIfAble and IsReanimatorCard hints, the AtLeast2 and AnyPhase logics, Chandra, Flamecaller, doTriggerNoCost and the Random-mode confirmAction are not ported |
| AiController.getCardsToDiscard (DiscardMeByOpp) and ComputerUtil.getCardsToDiscardFromOpponent | [tribute.rs](tribute.rs) recognizes DiscardMeByOpp from a static that puts the card onto the battlefield when a spell or ability an opponent controls makes us discard it (Obstinate Baloth, Loxodon Smiter, Wilt-Leaf Liege, Dodecapod, Nullhide Ferox) or a trigger on that discard of this card (Guerrilla Tactics, Psychic Purge, Metrognome, Mangara's Blessing, Quagnoth, Sand Golem, Orvar, Pure Intentions). When the source's controller is an opponent, our discard takes the first such card in hand order before the DiscardCost preference. DiscardMe also counts a "you may return this card from your graveyard" that chooses the card before moving it (Bloodghast). [discard.rs](discard.rs) answers the choice of the cards an opponent discards from a hand that a ChooseObjects by us tags for the next discard (Duress, Thoughtseize): DiscardMeByOpp and DiscardMe cards are left out unless nothing else is valid, a single creature choice takes the best creature, otherwise the highest mana values win. Forge breaks equal mana values by rules-text length, which keeps hand order here, and fills a shortfall of good cards at random, which is left to the default choice; neither is in the fixture, nor is the creature branch. The answer to a friendly player's discard (getCardsToDiscardFromFriend) is not ported |
| DrawAi, AiController.chooseNumber and SpecialCardAi | [draw.rs](draw.rs) applies the phase restriction, the player choice, the X limit and the life loss drawback to draw spells. [special.rs](special.rs) holds Necropotence and Yawgmoth's Bargain with a Black Vise in play. [threat.rs](threat.rs) recognizes a replacement that wins the game when drawing from an empty library |
| MillAi | [mill.rs](mill.rs) reads who mills and how many cards from the compiled instructions. Self and each-player mills are refused while our library holds fewer than ten cards, a self-mill outside a planeswalker waits for the opponent's end step at instant speed, a creature with a tap cost mills only at the opponent's end step, and other mills wait for the second main phase unless a Pump drawback follows, or a PumpAll drawback while we control a creature (castSpellInMain1). The decision scores the program and activation being evaluated, so a planeswalker with two mill abilities sizes each separately. targetAI picks the opponent who would be decked exactly, else the one losing the most cards, and X is the largest affected library, keeping five cards of our own when we mill too. LilianaMill is recognized from a self-mill followed by returning a creature card from our graveyard to our hand. ExileAndPlayUntilEOT and ExileAndPlayOrDealDamage are unreachable at the pinned revision: every script using them is a Dig ability, which DigAi ignores. TimmerianFiends is not ported because IronSmith has no ante |
| DamageDealAi and DamageAllAi | [damage.rs](damage.rs) selects planeswalker targets, divides damage among targets, splits damage evenly, decides player-or-planeswalker modes, times repeatable damage to each creature and player, and recognizes creatures that pass damage dealt to them on to a player or another target |
| DamageDealAi and CountersPutAi | [damage_logic.rs](damage_logic.rs) recognizes the AILogic$ of a damage ability from its compiled instructions: Triskelion from a +1/+1 counter removal cost, XLifeDrain from X damage with life gain capped by the recipient's life, loyalty or toughness (paying X with the restricted color; an uncapped "gain X life" such as Consume Spirit keeps the generic X path, as in Forge), ProcRaid from a larger raid replacement, SelfDamage from fixed damage to the controller, OppAtTenLife from a life-total condition, PingAfterAttack from a tapping ping of a player or planeswalker that exiles the source and returns it transformed once it has dealt enough damage this turn (other tapping pings have no AILogic in Forge and keep the generic path), OpponentGainLife from divided damage with life gain for a target opponent, NinThePainArtist from X damage with X draws for the creature's controller (with DrawAi.chkDrawback, which reads our own library and hand), WildHunt from tapping the source's type mates, and Polukranos from a monstrosity whose trigger divides damage and fights back. It replays the reservation draws of determineLeftoverMana by paying colored shards scarcest first, then colorless, then generic mana |
| ManaAi | [ritual.rs](ritual.rs) decides whether to cast a spell that adds mana, from the mana sources, its own cost, the produced amount and colors and the cards it would enable. It chooses the counters a battery removes, targets the opponent with the most cards in hand for mana per card, and activates a mana ability at the end of an opponent's turn to fire a trigger limited to once each turn |
| TapAi, TapAiBase, TapAllAi and ComputerUtil.activateForCost | [tap.rs](tap.rs) applies the tap windows, chooses preferred tap targets (blockers before our attack, attackers before theirs, permanents with tap abilities, creatures sacrificed when targeted and the most expensive permanent), pays the maximum X for X targets, evaluates fixed tap effects, compares untapped permanents for mass taps and recognizes the AITapDown hint from upkeep, draw and end step triggers that punish untapped lands |
| UntapAi, UntapAllAi, RemoveFromCombatAi and PlayerControllerAi.chooseBinary | [untap.rs](untap.rs) chooses untap targets (permanents that don't untap on their own, the best creature, or the most expensive creature, land or artifact when the ability has no mana cost), skips mutual tap-only untappers and own permanents sacrificed when targeted, checks the Defined card, and recognizes PoolExtraMana from a tap-only ability untapping one target land, PreventCombatDamage from an untap of an attacking creature with combat damage prevention, and RemoveBestAttacker from an untap of an opposing attacker that also removes it from combat. UntapAllAi plays only with a following instruction, never before the end of combat when it adds a phase, and only with a tapped permanent of ours. RemoveFromCombatAi declines voluntary removal and optional triggers such as Gustcloak Sentinel's. For the UntapOrLeaveTapped choice it reads the optional-untap static and an effect that lasts while the source remains tapped: a control change keeps Forge's default (stay tapped while the controlled permanent is in play), a power, toughness or ability bonus on one creature applies BetterTgtThanRemembered, and anything else (the untap locks of Amber Prison, Ice Floe and Rust Tick, Animate such as The Blackstaff of Waterdeep, PumpAll such as Thran Weaponry) untaps, as Forge records no gain-control target for those effects. Tawnos's Weaponry is the one single-target UntilUntaps pump scripted without AIUntapPreference, so Forge keeps it tapped while its target is in play; its compiled bonus is indistinguishable from Zelyon Sword's or Spirit Shield's, so the port applies BetterTgtThanRemembered to it as well |
| LifeGainAi, LifeLoseAi, LifeSetAi, PoisonAi, GameLossAi and AddTurnAi | [life.rs](life.rs) reads the first life, poison, game loss or extra turn instruction and its life drawbacks, then applies each handler's phase restriction, life danger checks, CriticalOnly sacrifice of a land, sacrifice exception, maximum X, player choice, willPayCosts and drawback checks. Modal branches keep the former [timing.rs](timing.rs) checks |
| CountersPutAi and CountersMoveAi | [counter_choice.rs](counter_choice.rs) and [energy.rs](energy.rs) recognize PayEnergyConservatively from an energy cost that puts a +1/+1 counter on its source (with the hexproof save), MarkOppCreature from a counter put from the hand that the source's entry trigger destroys, NoCounterOfType from a sibling ability that targets creatures with that counter, the out-of-combat +1/+1 target path, and the DontMoveCounterIfLethal Graft preference from an activated ability rewarding creatures with +1/+1 counters, excluding gain-control rewards (Cytoplast Manipulator has no hint). Helium Squirter has no AIGraftPreference but compiles to the same shape as the hinted Aquastrand Spider (a pump granting flying to a target creature with a +1/+1 counter), so the port accepts its Graft move where Forge's CountersMoveAi refuses. The out-of-combat +1/+1 path covers only instant-speed activations without a sacrifice cost: loyalty and sorcery-speed abilities (chooseBoonTarget directly) and sacrifice costs (shouldSacrificeThreatenedCard) stay with the loyalty and generic paths. A free activation (abCost == Cost.Zero) skips the opponent end-step gate. [profile.rs](profile.rs) holds the CONSERVATIVE_ENERGY_PAYMENT options |
| CopyPermanentAi, CloneAi and RepeatAi | [copy.rs](copy.rs) reads the target, legend and end-step exceptions of a compiled token copy. It picks the best creature or most expensive permanent while skipping legendary permanents we control (unless the copy isn't legendary) and, for a copy of another creature, permanents named like the source. It limits copies removed at the next end step to the first main phase, requires two matching permanents for a copy of each one we control, refuses targeted "becomes a copy" spells and activations, targets the best creature for a triggered self-copy and accepts it only when the copy evaluates higher. A leading target choice that a later token copy uses follows RepeatAi's CopyBestCreature |
| ComputerUtilMana.payManaCost and ComputerUtilCost.canPayCost | [mana_order.rs](mana_order.rs) orders mana sources as getAvailableManaSources, scoreManaProducingCard and sortManaAbilities do, picks each source with chooseManaAbility and getNextShardToPay, and replans the engine's payment with those sources. It reads ManaFrom Snow and Treasure, AIManaPref, ManaNeededToAvoidNegativeEffect and AvoidPayingWithAttachTarget from spent-mana conditions and Aura animations of the compiled card, answers hybrid and Phyrexian pip choices with the payment's sources and life (phyrexianAndHybridChoice), and adds the generic mana of cast triggers that ask the caster to pay (AI_SpellsNeedExtraMana) |
| CountersRemoveAi and CountersPutOrRemoveAi (Dark Depths, Marit Lage), ComputerUtil.getCardPreference (Reality Smasher), ComputerUtilMana.getAvailableManaSources (Pristine Talisman, Zhur-Taa Druid) and chooseManaAbility (Cavern of Souls) | [counter_choice.rs](counter_choice.rs) recognizes Dark Depths from a state trigger that sacrifices the permanent and creates a token, including a copy such as a Thespian's Stage, and Marit Lage as a permanent we control named like that token. [payment.rs](payment.rs) recognizes Reality Smasher from a becomes-the-target trigger that counters the spell unless its controller discards: checkDiscardCost then pays with any card and the discard is the worst card ([costs.rs](costs.rs) and [tribute.rs](tribute.rs) call it). [production.rs](production.rs) treats a mana ability whose only rider gains its controller life as free of drawbacks, as Forge does by name for Pristine Talisman (Zhur-Taa Druid's damage is a trigger, not a rider), and recognizes Cavern of Souls from a chosen-type spend restriction that makes the spell uncounterable: [mana_order.rs](mana_order.rs) pays generic mana of a spell of the chosen type with the first untapped such ability, counts any-color abilities for producesAnyColor before restrictions and drops chosen-type mana the spell can't spend. The {C} branch of the Cavern exception, the Nether Void name check (mana_order.rs skips any counter-unless trigger for an uncounterable spell), and the Skullscorch, Chronozoa, Carth the Lion and Odric, Lunarch Marshal name checks are not ported. Crucible of Worlds is recognized by tribute::land_recursion |
| PlayAi, ComputerUtil.targetPlayableSpellCard, DiscoverAi, RevealAi and PeekAndRevealAi | [play.rs](play.rs) recognizes ReplaySpell from a targeted grant that lets a graveyard card be cast and targets the best card that canPlaySa accepts (including CounterAi's roll and the mana reservation rolls of canPayCost) and that we can pay for, falling back to every option when the trigger is mandatory. PlayAi plays a card exiled with the source (hideaway or imprint, read from the linked exile and the compiled cast of a tagged card) only with an empty stack, a nonland permanent for hideaway and a satisfied condition, and chooseSingleCard picks the best card canPlayFromEffectAI accepts. canPlayFromEffectAI skips PermanentCreatureAi's flash hold but keeps the wait for the second main phase, and asks a nonpermanent spell for its doTrigger targets or, for a move of every matching permanent, ChangeZoneAllAi's comparison of both sides. DiscoverAi never casts a land. RevealAi reveals for the miracle cost when it can pay it and the spell would be cast. PeekAndRevealAi reveals the top card for an instant or sorcery check |
| SacrificeAi, SacrificeAllAi and DestroyAllAi | [sacrifice.rs](sacrifice.rs) reads who sacrifices (a target player, each player, each opponent or the controller), the permanents chosen, the amount, a sacrifice of every matching permanent, damage equal to the sacrificed creature's power (Lethal), a token for each creature sacrificed (HellionEruption), lands that players protect by tapping creatures (RaidingParty) and a target player's choice that is destroyed (Destroy$ True: Imperial Edict, Wei Assassins). It targets the opponent with the most life, needs half the amount (rounded up) among the target's permanents and the full amount for the strongest opponent when both players sacrifice, sacrifices our own permanent only when one is worth at most 135 or recognized as SacMe, refuses Destroy$ True when the target controls an indestructible valid permanent, accepts mandatory triggers, chooses one permanent for each player with doSacOneEachLogic and never pays an opponent's unless cost that several players may pay (Icy Prison) |
| DestroyAi | [destroy.rs](destroy.rs) selects the targets of a single destroy instruction of a spell or activated ability: opposing permanents without indestructible, shield counters, a payable self-sacrifice, a SacMe recursion, undying without a +1/+1 counter, a regeneration shield or an affordable regeneration ability (canRegenerate draws its mana reservation rolls), the best creature, best land or most expensive permanent, then useRemovalNow for a single target. The Defined branch declines to destroy our own or indestructible permanents. doTriggerNoCost prefers opposing permanents that would stay destroyed and falls back to the worst creature or cheapest permanent for a mandatory trigger. MinLoyalty is recognized from any destroying loyalty ability (the walker must survive the payment), Pactivator from a free destroy of the subtype of tokens its source creates with a Grave Pact-style dies trigger in play, OppDestroyYours from a second target chosen by an opponent, and WillSkipTurn from destroying the source and skipping our next turn |
| AiBlockController (makeGangNonLethalBlocks, makeMultiChumpBlocks, reinforceBlockersAgainstTrample, removeUnpayableBlocks, makeRequiredBlocks, orderBlockers and orderAttackers) and AiController.orderPlaySa | [combat.rs](combat.rs) skips attackers that need two or more blockers in the good, trade and chump passes, chump blocks them with the weakest blockers that meet the minimum when life is in danger (without reinforcing those blocks to kill), adds chump blockers to blocked tramplers while each absorbs damage and life stays in danger, drops the weakest blockers whose compiled block taxes (War Cadence) exceed the untapped mana estimate after the first declaration, adds every remaining blocker required to block an attacker, blocks a menace attacker with two blockers that both survive and drops groups below an attacker's minimum. [triggers.rs](triggers.rs) orders blockers and attackers for damage assignment by evaluation, killing the best creatures first, and orders simultaneous triggers by the root instruction of each compiled trigger: mandatory discards early unless the hand is empty or holds a card recognized as DiscardMe, optional discards, draws, counters on each creature, counters on one creature, evolve, pumps of each creature, pumps of one creature, then tokens. A blocker told to block several creatures stays available for later passes while it blocked fewer than it must and its compiled statics let it block more; a lure requirement, read from the attacker's compiled restriction, uses it up after one block |
| PermanentAi and PermanentCreatureAi | [permanent.rs](permanent.rs) raises a converge X only while it adds a color, refuses a {0} card with multikicker that can't be kicked (the kicks follow [optional.rs](optional.rs)), an upkeep "sacrifice unless you pay" cost we can't pay now and a free alternative cost of a card with X. It reads AICastPreference from compiled cards: NeverCastIfLifeBelow from a fixed life loss in an upkeep trigger that also creates a token or amasses (three upkeeps of margin, 4 for Bitterblossom and Dreadhorde Invasion; a plain upkeep loss like Grinning Demon's has no hint) or a skipped draw step with a life-paying ability (7 for Necropotence), NeverCastIfLifeAbove 5 from not losing at 0 life together with a trigger that loses the game at a high life total (Transcendence, not Phyrexian Unlife or Lich) and MaxControlledGlobally 1 for a permanent whose only abilities grant an ability to every creature (Mass Hysteria). The TwoCopiesAllowed legend exception comes from a conditional legend rule exception (Brothers Yamazaki). Dash is cast on our turn before attackers only when the normal cost is unaffordable and the creature would attack, blitz never after the first main phase, and a creature that unconditionally sacrifices itself, returns to its owner's hand or shuffles into its owner's library at the end step (EndOfTurnLeavePlay; conditional, may and unless branches don't count) never on the opponent's turn or after attackers are declared. Like Forge, noncreature permanents ignore that hint. A creature without X, an entry trigger or entry counters must keep positive toughness on entering under our control. SacToReduceCost, MaxControlled, AlwaysCastIfLifeBelow, MustHaveInHand, NumManaSources and doTriggerNoCost are not ported |
| CountersPutAllAi and EndureAi | [counters_all.rs](counters_all.rs) reads mass counter placements from compiled instructions. A -1/-1 placement is a curse that needs more than two opposing creatures it kills at the maximum X; other placements need more of our affected permanents than the weakest opponent's. The AILogic values are inferred from the activation: a loyalty ability that also adds loyalty to our other planeswalkers is OwnCreatsAndOtherPWs, an activation whose cost taps or sacrifices other creatures or whose noncreature, nonland source does not tap is AtOppEOT, and other activations are AtEOTOrBlock; this fits the eleven PutCounterAll scripts using these logics (5 AtOppEOT, 6 AtEOTOrBlock). Activations restricted to sorcery speed never take the inferred end-step logics, since no script pairs them with SorcerySpeed and neither window is reachable at sorcery speed. An optional trigger is accepted by the same comparison. [endure.rs](endure.rs) recognizes endure from its counters-else-Spirit mode choice, sizes an X paid with life in the second main phase above the danger threshold, and chooses counters when the grown permanent attacks without being blocked profitably or outvalues the Spirit token |
| DelayedTriggerAi, ImmediateTriggerAi and the AIPriorityModifier and EndOfTurnLeavePlay terms of ComputerUtilAbility.saEvaluator | [delayed.rs](delayed.rs) reads the delayed or reflexive trigger. A delayed copy of your next instant or sorcery (SpellCopy) needs another instant or sorcery in hand that the AI would cast now with both costs payable, never one of the same name or another copy spell, and a later delayed copy (the raid half of Howl of the Horde) is always refused: CopySpellAbilityAi refuses a non-mandatory Defined copy without AILogic Always as a drawback, whatever is on the stack. Rebound for that spell (NarsetRebound) needs such a spell without rebound, payable alone. A return when a targeted creature dies (SaveCreature) targets our best useful creature predicted to die this turn; other delayed triggers ask the handler of their resolving effects. A program led by a reflexive trigger, or by an optional cost followed by "when you do", is scored by the handler of the reflexive Execute (ImmediateTriggerAi.canPlay); an optional creature sacrifice followed by a reflexive destroy (WeakerCreature) first needs an opposing creature evaluated more than 100 above our worst. [ordering.rs](ordering.rs) adds 9 for the cards that copy your next or each instant or sorcery and 1 to activations of a permanent that sacrifices itself at the beginning of the end step |
| ProtectAi, ProtectAllAi, PlayerControllerAi.chooseProtectionType and AiAttackController.toProtectAttacker | [protect.rs](protect.rs) reads a protection grant whose quality is a resolution-time menu of colors, artifacts or colorless. A targeted grant protects our best creature threatened by the top of the stack from a source it can protect against, a blocker or blocked attacker that would die to its strongest opponent of a matching color, or in our first main phase an attacker that a protection color makes unblockable, with probability damage over the weakest opponent's life. It skips creatures already protected from every color, waits after declare blockers with an empty stack, keeps a tapping source out of our own combat until blockers, excludes permanents sacrificed when targeted and a source that sacrifices itself, and falls back to protectMandatoryTarget for mandatory triggers. The color follows the object below on the stack, then the combat threat and the unblockable color of the chosen target (none for a Defined$ Self grant), and the most prominent opposing color. A mass grant with a choice of color is never cast; one following "choose a color" is cast as ChooseColorAi does |
| DamagePreventAi, RegenerateAi, PhasesAi and the saviour cases of ComputerUtil.predictThreatenedObjects | [prevent.rs](prevent.rs) reads a single compiled prevention, regeneration or phase-out instruction. Prevention saves an untargeted recipient threatened by the stack, or in declare blockers a combatant that would be destroyed or ourselves when we would lose life to an ability or our life is in danger; a targeted shield takes ourselves when lethal damage is on the stack, else our best threatened creature, or in declare blockers ourselves against preventable unblocked damage, else our most valuable combatant that would die. Regeneration takes our best creature threatened by the top of the stack that cannot already regenerate, or in declare blockers the most valuable unshielded combatant that would die; an untargeted regeneration needs min(2, affected) creatures predicted to die. A targeted phase-out is never cast voluntarily, a self phase-out only answers a threat on top of the stack, and mandatory triggers follow regenMandatoryTarget, preventDamageMandatoryTarget and phasesUnpreferredTargeting. An optional phase-out of chosen objects (Change of Plans, AILogic$ DontPhaseOut) is declined; a required one selects every option. Teferi's Protection, an Effect head without AILogic, draws EffectAi's random number and declines |
| ChooseCardAi and ReplaceDamageAi | [choose_card.rs](choose_card.rs) recognizes the AILogic of a card choice from the compiled instruction that consumes it: destroy the rest (Duneblast), sacrifice the rest under a total power limit (NegativePowerFirst), the rest can't block (BestBlocker), destroy the chosen creatures you don't control (OppPreferred), tap the chosen (TangleWire), counters with an attack restriction (OrzhovAdvokist), a hand card put onto the battlefield (LowestCMCCreature), discard the rest (AtLeast2) and a phylactery counter (Phylactery). It ports their checkAiLogic gates and chooseSingleCard choices, repeated per card as chooseCardsForEffect does. ReplaceDamageAi's source preference is ported as a function; IronSmith asks a number per damage source naming the source only in text, so it is not wired |
| ChangeZoneAllAi | [change_zone_all.rs](change_zone_all.rs) handles mass changes from graveyards, exile and hands read from compiled instructions; mass bounce and exile from the battlefield stay with the wipe policy in [spell.rs](spell.rs), and Timetwister and LivingDeath with [special.rs](special.rs). An untargeted exile of every card in every graveyard is ExileGraveyards (an opponent with delirium, threshold or five creature cards). Returning all cards exiled with the source to hand is DiscardAllAndRetExiled with minAdv2, and noDiscard when the activation has no discard cost. Exiling a targeted player's creature cards and manifesting them is ManifestCreatsFromGraveyard, which targets the first player, opponents first, with two creature cards. Returning the cards we cycled or discarded this turn is RetDiscardedThisTurn (any end step). Shuffling our graveyard into our library needs a larger graveyard than library and no reanimation spell in hand, recognized by its compiled program in place of the IsReanimatorCard hint. Graveyard returns to the battlefield compare the creature or mana value of both sides, with the GainControl totals for returns under our control; an untargeted hand shuffle is always played; targeted changes pick the opponent with the largest hand or most valuable graveyard. Other changes take the 80 percent roll with the run-away activation chance. Optional triggers port doTriggerNoCost |
| AiCostDecision (typed cost visits), ComputerUtil (chooseTapType, chooseTapTypeAccumulatePower, chooseUntapType, chooseReturnType, chooseExileFrom, choosePutToLibraryFrom, isUselessCounter) and PlayerControllerAi.chooseCardsForSplice | [cost_choice.rs](cost_choice.rs) answers the object prompts of typed costs read from the compiled costs of the prompting source: crew taps from the worst evaluated creature, dropping the group for a creature that crews alone; tapping and returning take the lowest power, untapping the highest; graveyard exile takes the lowest power; putting cards into the library takes the lowest power from the hand and the highest elsewhere; a reveal from the hand uses the getCardsToDiscard port. Remove-counter costs build Forge's counter table (persist -1/-1 and undying +1/+1 counters, the AIRemoveCounterCostPriority kinds, negative counters, useless counters, quest and Saga lore counters, a named counter, then any counter) and answer the distribution and per-permanent counter prompts with it. The priority kinds are the counters the source gives other entering creatures (Tayam, Luminous Enigma), and the ANY priority applies to Power Conduit's shape: one counter of any kind from a permanent you control (not another), paying for an ability that puts counters on a chosen target, modes included, so self-pumping costs such as Hexavus's get no ANY fallback; the upkeep unless costs of Hungry Hungry Heifer and Chisei, Heart of Oceans, Chronozoa's name check, Iceberg's name check and authored MaxQuestEffect values are not ported. Splice keeps every splice card in descending mana value while the spell and the chosen splice costs stay payable; the spliced spell's doTrigger check is not repeated. CostGainControl is not ported because IronSmith does not compile gain-control costs, and CostPutCardToLib from a graveyard because the activation is not offered |
| SpecialAiLogic.doPongifyLogic, DestroyAi and ChangeZoneAi (Pongify, Polymorph) | [pongify.rs](pongify.rs) recognizes removal of a creature-typed target followed by a creature token for that target's controller (Pongify) or by a reveal until a creature card that enters under that controller (Polymorph). Pongify targets the most expensive opposing permanent when it is worth one and a half tokens, otherwise our indestructible or useless creature or one worth less than half a token after combat or on the opponent's turn; Polymorph takes our indestructible or worst creature below 200. Permanent-wide removal (Beast Within) and noncreature tokens (Fateful Absence) keep DestroyAi, and the exile form of the reveal (Transmogrify, Blessed Reincarnation) keeps ChangeZoneAi. The Pongify shape also covers Afterlife, which Forge leaves to DestroyAi with no AILogic; its compiled shape is identical to Crib Swap's, so the divergence is accepted |
| BecomesBlockedAi, MustBlockAi (AllowNonLethal), ClashAi, BranchAi (BranchCounter, TgtAttacker), SpecialAiLogic.doBranchCounterspellLogic, VentureAi, LearnAi and RestartGameAi | [small.rs](small.rs) recognizes "target creature becomes blocked" (the best opposing attacker without trample in the opponent's declare blockers step), a lure restriction naming the source (activated while it attacks, once per turn, against a blocker that survives and doesn't kill it; AllowNonLethal comes from infect, wither or a combat damage trigger against creatures), Provoke and other lure triggers, the creature target and opponent of a clash, the attacker target of a trigger that branches on attacking a battle, a counter with an unless cost whose self-replacement counters outright, dungeon and room choices, the learn rummage and Lesson, and a restart leaving exiled cards. Hooks are in [spell.rs](spell.rs), [choices.rs](choices.rs) and [who.rs](who.rs) |
| ChangeZoneAi (SacAndUpgrade, SacAndRetFromGrave) | [upgrade.rs](upgrade.rs) reads the creature sacrifice cost and the library search or graveyard target. SacAndUpgrade waits for the second main phase and substitutes each candidate's mana value into the search filter (at least one more without a bound), climbing from the most expensive candidate for an exact mana value and from the cheapest otherwise (SacWorst); SacAndRetFromGrave returns the most expensive graveyard creature for the cheapest sacrifice when it is more expensive and better. The chosen sacrifice is the worst creature of that mana value (AIPreferenceOverride) |
| CopySpellAbilityAi (AlwaysCopyActivatedAbilities, AINoCopy) and PlayerControllerAi.chooseNumberForKeywordCost (AINoCasualtyPayment) | [spell.rs](spell.rs) refuses to copy an activated or triggered ability on top of the stack: Forge returns CantPlayAi for any wrapped or activated top before the CopyActivatedAbilities branch is reached, so copiers of abilities (Tawnos, Abstruse Archaic, Vantress Visions, Weaver of Harmony) never copy one. A spell whose leading effect is gated by a mana-spent condition (ConditionManaSpent: Firespout, Dawnglow Infusion) or reads the total mana spent to cast it (AINoCopy: Memory Deluge) is not copied. A mana-spent read in a later clause (Seed Spark, Dryad's Caress) or a count of one kind of mana (Graven Lore's {S}) does not stop the copy, as in Forge. Wurmquake, whose root token size is the total mana spent but which has no AINoCopy, is refused by this shape though Forge would copy it Casualty is never chosen among optional costs, which matches AINoCasualtyPayment (Grisly Sigil); the general payment of casualty when payable is not ported |
| AiController.chooseSingleReplacementEffect, aiShouldRun and PlayerControllerAi.confirmReplacementEffect | [replacement.rs](replacement.rs) answers IronSmith's replacement menu, hooked from [choices.rs](choices.rs). Life gain replacements are read from their compiled programs and preferred as Forge orders the GainLife AILogic$ values: no program (NoLife, Sulfuric Vortex), a loss of that much life (LoseLife, Tainted Remedy, Rain of Gore), a draw (LichDraw, Lich, Nefarious Lich), then a doubled or larger gain (DoubleLife, Rhox Faithmender, Leyline of Hope). Draw replacements prefer one whose program wins the game, otherwise the first. The 'Do not apply' option of an optional replacement is chosen by aiShouldRun: dredge only with more than eight cards in the library or with a permanent that wins on a draw from an empty library, and Obstinate Familiar's AICheckSVar from an optional draw replacement without a program. ProtectFriendly and other AICheckSVar comparisons are not recognized from compiled replacements and are not ported |
| FightAi.canFight (Savage Punch), PermanentNoncreatureAi (Suspension Field, Detention Sphere), TokenAi.willPayUnlessCost (Marionette Master, Cultivator of Blades) and ChangeZoneAi.canBouncePermanent (Felidar Guardian with Saheeli Rai) | [name_exceptions.rs](name_exceptions.rs) recognizes these name checks from compiled effects. A fight pump gated by "if you control" a matching permanent (ferocious) adds no bonus while the condition fails, hooked from [spell.rs](spell.rs). A noncreature permanent whose optional entry trigger exiles a target until the source leaves, or with a leaves-the-battlefield return, is not cast without an opposing legal target ([entrance.rs](entrance.rs)). A fabricate source with another triggered ability scaled by its own power puts the counters when our permanents of the type that ability watches (the artifacts of a zone-change trigger) or pumps (creatures) number at least its boosted power, after Forge's useless, attacking and can-attack checks, hooked from [choices.rs](choices.rs). A creature blinking a permanent with its entry trigger takes our first planeswalker with a loyalty ability copying a creature we control, hooked from [blink.rs](blink.rs). Not ported: Emissary's Ploy (IronSmith does not compile its before-the-opening-hand choice), the remaining name checks of ChooseColorAi, LifeGainAi, ChangeZoneAllAi, ChangeZoneAi, CountersPutAi, DamageAiBase, DamageDealAi, LifeSetAi, AttachAi, ChooseGenericAi, FightAi (Time to Feed, Chandra's Ignition), PermanentAi, CloneAi, DrawAi, DiscardAi, DigAi, DestroyAi and ChooseTypeAi, and the BounceOnce memory that the Saheeli combo skips |
| ChangeZoneAi (BeforeCombat, SurpriseBlock, PriorityOptionalCost), ShuffleAi (OwnMain2, Always) and CountersMoveAi (FromValid, chooseNumber) | [one_card.rs](one_card.rs) recognizes single-card logics from compiled instructions. A graveyard return to the battlefield granting haste with a delayed end-step trigger is BeforeCombat (Goryo's Vengeance): never after the beginning of combat, then the known-origin target logic of [change_zone.rs](change_zone.rs). A creature put from hand onto the battlefield without haste that returns at the next end step is SurpriseBlock (Surprise Deployment): only from the declare attackers step on, and only with a matching card in hand. A targeted bounce spell with buyback is PriorityOptionalCost (Capsize): [optional.rs](optional.rs) casts it without buyback only with a second copy in hand or when life is in danger in the declare blockers step. A shuffle of our library followed by an exile of exactly its top card with a play grant is OwnMain2 as an activated ability with a mana-only cost (Urza, Lord High Artificer), activated only in our second main phase, and Always as a spell (Mind's Desire), cast in every window; any other shuffle-first program (more cards, X cards, a sacrifice or tap cost: Hazoret's Undying Fury, Magus of the Mind) has no AILogic and is never played (CantPlayAi). Counters moved in any number from other permanents onto the source take the maximum from every donor (Aetherborn Marauder). Extraplanar Lens is handled in [exile.rs](exile.rs). ReturnCastable (Ugin's Labyrinth's text does not compile), PowerStruggle (random targets), TrigTwoTargets, NoSameCreatureType, AnyMainPhase, DelayedBlink, BounceOnce, IfNotBuffed, ConsiderPrimary, BadETB and Falling Star's DamageCreatures are not ported. Main1 changes nothing for hidden-origin changes, where the phase restrictions already pass |
| AiController.chooseCounterSpell, getPlayableCounters and getPossibleETBCounters, ComputerUtil.counterSpellRestriction and the unless-cost check of CounterAi | [counter_pick.rs](counter_pick.rs) scores each counter from its compiled instruction: -20 per card in hand for a discard-your-hand cost, +40 for an activated ability, +35 for a spell-or-ability filter that targets something (TargetValidTargeting), the unless payment against the untapped mana sources of the top spell's controller, +10 for a target filter narrower than any spell, and -5 for each of spell, activated ability and triggered ability it accepts. [ordering.rs](ordering.rs) sorts counters by that score while the stack is nonempty, so the stable sort keeps the first of equal counters as Forge does, and ranks permanent spells whose entry trigger counters a target spell (Mystic Snake) below every direct counter. [mod.rs](mod.rs) refuses a counter spell whose mana unless cost the top spell's controller can pay before the per-spell chance roll, and a discard-your-hand counter ability unless every card in hand has a discard preference (ComputerUtilCost.checkDiscardCost; Null Brooch with a card in hand). The unless check of activated counters, the reusable-resource exception beyond the opponent's end step in a two-player game, X unless costs and the getPossibleETBCounters zones other than the castable actions IronSmith offers (Forge also looks at the top of our library and opposing exile) are not ported separately |
| The FreeSpellAI step of ComputerUtilAbility.saEvaluator, the PlayBeforeLandDrop pass of AiController.chooseSpellAbilityToPlay, and the NeedsToPlayVar and UntapAi entry checks of AiController.canPlaySa for those cards | [free_spell.rs](free_spell.rs) recognizes both hints from compiled effects. A card is free when its spell untaps lands (Frantic Search, Snap) or the permanent untaps lands or adds at least one mana as it enters (Cloud of Faeries, Peregrine Drake, Great Whale, Palinchron, Treachery, Burning-Tree Emissary, Priest of Urabrask, Priest of Gix, Hidden Herbalists); like Forge it does not compare the mana returned with the cost. [ordering.rs](ordering.rs) adds a bonus that sorts any ability of a free host first within its band, so zero-cost spells still come first as in saEvaluator. Scanning the oracle texts of cards.json that mention untapping lands, adding mana or discarding lands (1,680 cards) finds the 11 authored cards and 29 others: Akki Rockspeaker, Animist's Awakening, Boommobile, Coal Stoker, Crumbling Vestige, Early Harvest, Famished Foragers, Fiery Gambit, Finale of Revelation, Flamecache Gecko, Infuse, Iridescent Tiger, Jolt, Kitesail Larcenist, Mardu Warshrieker, Outcaster Trailblazer, Pore Over the Pages, Quirion Sentinel, Reset, Rewind, Rude Awakening, Sokka's Haiku, Stadium Vendors, Time Spiral, Twiddle, Twitch, Unwind, Woodcaller Automaton and Zacama, Primal Calamity. A card is played before the land drop when a land card from hand pays its additional cost (Scorched Earth), its entry replacement (Mox Diamond) or its entry trigger's unless cost (Thundering Wurm); the same scan also finds Fallow Wurm, Loamcrafter Faun, Magmatic Insight, Nantuko Cultivator and Pack Guardian. [mod.rs](mod.rs) runs the priority choice on those hand cards alone before choosing a land, and plays one if chosen. A permanent spell is refused when an entry replacement or trigger needs a land card and no other land card is in hand (the NeedsToPlayVar of Mox Diamond and Thundering Wurm), and when an entry trigger leads with an untap that targets nothing: checkETBEffects runs it as optional, and UntapAi then untaps the card itself by default, which is untapped, so Forge never casts Cloud of Faeries, Peregrine Drake, Great Whale, Palinchron or Treachery from hand. The comparator returns -1 whenever its first argument has FreeSpellAI, so two free spells keep the order the sort meets them in; the port orders them by its usual score |
| BlightAi (canPlayWithTargeting, doTriggerNoCost and chooseSingleCard) | [blight.rs](blight.rs) reads the blight instruction (a -1/-1 counter placement completed by the blight keyword action; its fixed amount stands in for Num$, which defaults to 1). An untargeted blight is played as before. For "target opponent blights N" it targets, among the targetable opponents with a creature that can receive -1/-1 counters, the first whose worst such creature has toughness no greater than N, else the first such opponent; a mandatory trigger falls back to the first targetable opponent and an optional ability fails to target. [spell.rs](spell.rs) records the target for spells and activated abilities and [choices.rs](choices.rs) answers trigger targets. The blighting player, us or a targeted opponent, picks among its creatures that can receive -1/-1 counters the worst creature with undying (recognized from the dies trigger with a +1/+1 counter condition) whose +1/+1 counters don't exceed N and whose toughness exceeds N, else the worst creature. getWorstCreatureAI here includes CreatureEvaluator's revive term (+30 for a nontoken with active undying or persist), which [evaluate.rs](evaluate.rs) leaves out |
| ComputerUtil.castPermanentInMain1 (the AntiBuffedBy loop, and the opposing-card branch of hasACardGivingHaste) | [anti_buffed.rs](anti_buffed.rs) recognizes the hint from the compiled abilities of each permanent the weakest opponent controls, and [permanent.rs](permanent.rs) adds it to the main 1 preference of combat_timing. A cast trigger for any player's or its opponents' spells, or an entry trigger for another object, whose unconditional instructions sacrifice, tap, bounce or shrink the permanent itself, give it to another player, sacrifice one of its controller's permanents or make its controller lose life names the trigger's filter, every card without one (Straw Golem, Timid Drake, Ogre Recluse, Drooling Ogre, Desecration Elemental, Ebon Drake, Blind Creeper, Wretched Anurid). A static lowering the permanent's own power for each object of a kind names that kind (Mogg Squad), as does a static of its own conditioned on no opponent controlling an object of a kind (Skittish Kavu, Kavu Runner) and a grant of haste to every object of a kind whoever controls it (Mass Hysteria, Concordant Crossroads, Heart Sliver, Reflex Sliver). A characteristic-defining power counting the cards in an opponent's hand names every card (Adamaro, First to Desire). All 16 hinted scripts are recognized; the filter is read for our card in hand relative to the permanent's controller, as isValid does. hasACardGivingHaste(ai, true) also casts a creature without defender in main 1 while any opponent controls a grant of haste to all creatures, so Mass Hysteria counts even on a stronger opponent's side. The same hint in castSpellInMain1 (nonpermanent spells) is not wired: that check is spread over the draw, mill, life, token, dig and counter handlers rather than one shared timing function |

The engine supplies legal actions, payment proofs, visibility permissions,
rollback and final declaration checks. The controller reads compiled
instructions. It does not load Forge scripts or use reference data at runtime.
An unrecognized effect uses general timing and target preferences. Prompts
without a specialized strategy use IronSmith's legal choice helpers.

The simulation option uses a private game copy. Unknown
hands and library cards are represented by hidden cards, preserving exact
remembered positions and current look permissions. It explores each
opening action and its continuations in depth-first order, stopping
after the opening play and three more actions, or on a win. The simulator
reuses a position only between complete stack resolutions. Ordinary
modes advance one combination at a time. For repeatable choices it tries
ordered permutations, pruning a branch when even the cheapest completion
exceeds the point budget. The search compares single sacrifice and private
search choices by name, using only visible candidates. Copies of the same
card in hand share one set of actions until the first copy is played. It can compare
targets and modes during announcement, with the maximum payable mana X. Before blockers, it
compares playing now with holding an instant or activation until after
blockers. Subsequent plays are rechecked against the evaluated board,
the available actions and any planned targets. A single multi-target
requirement is tested in consecutive groups, including legal shorter
groups at the end of the list. When a spell has multiple targeting
requirements, it advances the last group first, validating each combination
against IronSmith's targeting constraints. It falls back to the
profile if no branch can be scored. Each branch resolves the stack to
empty, as GameSimulator.resolveStack does, with opponents passing. Forge
has no limit; the port treats a branch that runs 512 priority segments as a
loop and does not score it. Failed payments and opaque actions can also
prevent scoring. Like SimulationController, each search keeps an effect
cache: a single-target announcement that does not raise the score is
recorded with the target's card score after resolution, and the same
ability later skips that original target while its card score matches,
unless every target is cached. Objects created during a trial are never
cached. When a cached target leaves the battlefield, the port uses its
card score at announcement where Forge reads the stale object. Spells
with several target requirements are not cached.

For match play, call `ForgeController::sideboard` on the new game's
controller after configuring the seat. Pass both decks in list order, the
previous result, the limited-format flag and optional (outgoing, incoming)
card name pairs. The method updates both lists and the seat's registered
deck. Omitting this call leaves the game configuration unchanged.

The port is partial. Missing coverage includes individual ability handlers,
card-specific exceptions, profile options, planned combinations across
turns, some announcement combinations, simulation of complex triggered sequences,
and multiplayer threat assessment. Passing the following comparisons
does not establish complete game parity.

## Reproducing the comparison

The tests run with the repository's Rust toolchain. They use no Java
runtime or Forge checkout. The fixtures record decisions from synthetic
games in the pinned Java source.

* [Reference.java](reference/Reference.java) records 18 creature scores,
  160 redraws, 72 land scry choices, 32 London mulligan land counts and
  86 seeded attack and block declarations per profile. The 125 individual
  block predictions are independent of profile and tested once.
* [SpellReference.java](reference/SpellReference.java) invokes the Java
  ability handlers on 53 actions in five timing windows and ten game
  setups per window. Each row records the seed, action, phase, both hand
  sizes, both library sizes, both life totals, the opposing creature's
  size, the play decision, and the spell's target. A zero size means an
  empty opposing battlefield. The seed resets before each probe.
* [ExtendedReference.java](reference/ExtendedReference.java) checks another
  38 compiled spells across those five windows. Forge makes its blight
  selection at resolution, so this comparison records the chosen creature
  at that point and compares it to IronSmith's selection.
* [AdditionalReference.java](reference/AdditionalReference.java) checks
  another 56 actions, including counter adjustments, control changes,
  player choices, sacrifices and game restarts.
* [ScopeReference.java](reference/ScopeReference.java) repeats all three sets
  across all four profiles for 29,400 decisions. It stores only changes
  from the default action or target. Rust checks every decision.
* [spells.rs](reference/spells.rs) compiles matching rules text, builds
  the corresponding board, offers the spell alongside passing priority,
  and checks both willingness to cast and target choice. Forge's internal
  refusal reasons are diagnostic. The tests check the resulting action.
  The menu isolates one spell and assumes a payable cost. It does not
  measure the ordering of multiple playable spells.
* [OrderReference.java](reference/OrderReference.java) tests 192 shuffled
  menus with spells, creature spells and sweepers plus seven first-main
  decisions. [CounterReference.java](reference/CounterReference.java)
  probes counterspell decisions across four profiles, seven spell effects,
  five mana values and four seeds.
* [SpecialReference.java](reference/SpecialReference.java) compares the
  life and hand-size checks for burden counters and pitching a card to
  counter a spell. [StrategyReference.java](reference/StrategyReference.java)
  covers graveyard exchanges, hand resets, discarding a hand for a
  counterspell, and paying life for repeatable draws.
* [MultiplayerReference.java](reference/MultiplayerReference.java)
  checks which opponent Forge prefers, including monarch and initiative.
  [EvaluationReference.java](reference/EvaluationReference.java) isolates
  the board and summoning sickness scores for two or three players.
* [SearchReference.java](reference/SearchReference.java) and
  [TargetReference.java](reference/TargetReference.java) run the Java
  spell picker with a single available land. They compare the chosen
  spell, decisions to wait and damage targets.
* [PlanReference.java](reference/PlanReference.java) checks 32 sequences
  with two or three mana and three different creatures in hand.
  [DeepReference.java](reference/DeepReference.java) adds 16 longer sequences
  with four cards. [DuplicateReference.java](reference/DuplicateReference.java)
  checks both the resulting plan and the size of the candidate list at
  each decision for 16 hands with duplicate creatures.
  [DelayReference.java](reference/DelayReference.java) compares 36 instant
  decisions with different attackers, blockers and life totals.
* [SimCacheReference.java](reference/SimCacheReference.java) records 656
  second-main picker decisions in
  [simulation_fidelity.txt](reference/simulation_fidelity.txt) for the
  Experimental and Default profiles and seeds 0 to 3. B rows offer two or
  three of 1, 2 and 3 damage burn, a pump, an edict and a 2/2 with two or
  three lands against one or two equal enemy creatures; in 19 of the 48
  boards Forge's effect cache changes the chosen spell, because a burn that
  does not kill at the top level is skipped deeper in the search. P rows
  choose between a creature with a life-gain entry trigger and a vanilla
  creature with or without Panharmonicon and up to three life-gain
  watchers, so the doubled triggers must all resolve. C rows choose
  between a cascade creature and a vanilla creature over five libraries.
  Forge's simulation reads the real library; the Rust test remembers the
  library for the caster, since trials only resolve known cards. No board
  consults the random number generator, so the Rust test searches each
  profile and board once and checks all four seed rows against it.
* [LandReference.java](reference/LandReference.java) checks 1,200 land
  choices across hand orders and colors. [CurveReference.java](reference/CurveReference.java)
  compares 336 main phases in 24 seven-turn fixtures. Both sides receive
  the same draws and apply simple land and creature resolutions. These
  cases isolate sequencing and profile randomness across turns.
  [TempoReference.java](reference/TempoReference.java) mixes those plays
  with targeted damage, two-spell damage chains and destruction in 224
  main phases. Opposing creatures arrive on a fixed schedule. These tests
  do not simulate the intervening combats.
* [StripReference.java](reference/StripReference.java) compares 3,200
  Strip Mine and Ghost Quarter decisions, including target choices,
  available replacement lands and whether the opponent made a land drop.
* [ImprintReference.java](reference/ImprintReference.java) compares 1,926
  Extraplanar Lens and Deathgorge Scavenger exile decisions.
  [ChainReference.java](reference/ChainReference.java) tests drawback,
  target and confirmation decisions on 480 three-player boards.
* [FlashReference.java](reference/FlashReference.java) compares 4,400 flash
  creature decisions across eleven timing windows. [EquipReference.java](reference/EquipReference.java)
  tests 1,680 decisions to equip, move or pass. [ReserveReference.java](reference/ReserveReference.java)
  checks 1,980 equipment moves for willingness, mana reserved for a later
  permanent and affordability in each main phase. [AuraReference.java](reference/AuraReference.java)
  compares 560 flash Aura decisions.
* [ColorReference.java](reference/ColorReference.java) checks 3,472 choices
  across every nonempty color set. [ProliferateReference.java](reference/ProliferateReference.java)
  compares 1,760 decisions about costs and recipients.
* [ColorChoiceReference.java](reference/ColorChoiceReference.java) compares
  3,104 decisions: 288 color choices for Iona, Voice of All, Benevolent
  Blessing, Painter's Servant, Quirion Elves, Thriving Heath, Heraldic Banner,
  Teferi's Moat, Tablet of the Guilds, Hall of Gemstone, Akroma's Blessing and
  Wash Out on twelve mono- and two-color boards, in and out of combat; 2,240
  keyword menus; and 576 card names for Meddling Mage, Conundrum Sphinx and
  Sphinx Ambassador, across four profiles and seeds 0 to 3 with the next random
  draw. Opposing cards are only on the battlefield or in the graveyard, since
  Forge also reads the opponent's library and hand. Wash Out's script repeats
  AILogic$ and the later MostExcessOpponentControls applies. Forge's
  PhaseHandler.inCombat holds without attackers, so Akroma's Blessing counts an
  empty attack.
* [IntuitionReference.java](reference/IntuitionReference.java) compares 4,320
  search piles. An empty reference result checks delegation to general search.
  A four-copy combo result is limited to the three cards the prompt permits.
  The controller keeps a redacted prepayment observation. It tests mana
  availability once the search prompt reveals the eligible cards.
* [CageReference.java](reference/CageReference.java) tests 300 exile choices.
  [DonateReference.java](reference/DonateReference.java) and
  [ScarabReference.java](reference/ScarabReference.java) compare 2,400 transfers
  and 3,200 graveyard choices in team and free-for-all games.
* [FightReference.java](reference/FightReference.java) tests 2,304 target pairs
  and passes for fights, counter bonuses and damage equal to power.
  [ArenaReference.java](reference/ArenaReference.java) checks 2,704 cases
  where an opponent chooses the other fighter. The controller retains
  that opponent's player ID across the separate target and chooser prompts.
* [PowerDmgReference.java](reference/PowerDmgReference.java) records
  16,128 AILogic$ PowerDmg decisions in
  [power_damage.txt](reference/power_damage.txt) with the Forge scripts of
  Rabid Bite, Ambuscade, Aggressive Instinct, Allies at Last, Felling Blow
  and Rabid Gnaw, our 1/1, 2/2 and 3/3 against toughness 2 to 5, in our
  main phases, their end step and our beginning of combat, for four
  profiles and seeds 0 to 3. The port matches every row except
  Ambuscade's 2,688, which are excluded: Ambuscade is authored with
  AILogic$ Fight, so Java demands a two-sided trade for one-sided damage,
  while Rabid Gnaw has the same compiled shape and AILogic$ PowerDmg. The
  engine never offers a sorcery outside our main phases, so the test does
  not offer one there; Java refuses those casts too.
* [ExchangeReference.java](reference/ExchangeReference.java) tests 384
  life-total swaps and 676 positions each for exchanging control and power.
  The Java controller considers the opponent with the most life first.
* [DigReference.java](reference/DigReference.java) tests 960 timing
  decisions and 97 selections from the top of the AI's library. The
  private choices use Forge's implicit hand destination. The separate
  SpellReference probe specifies a hand destination and reveals the
  selected card. The compiler cannot distinguish different Java spell
  parameters that produce identical instructions.
* [MoveReference.java](reference/MoveReference.java) tests 10,368
  opportunities to give, take or transfer a +1/+1 or -1/-1 counter,
  including whether to use an activated ability at the opponent's end step.
* [LegendReference.java](reference/LegendReference.java) compares 900
  choices with competing creatures, ki counters, and lands with ice counters.
  The controller identifies the land by its compiled ice-removal ability.
* [CurseReference.java](reference/CurseReference.java) records 2,592 Aura
  movement decisions. It checks the profile threshold, both creature
  scores, targets and the permanent preferred for sacrifice. IronSmith
  identifies an activated attachment with a sacrifice cost and disabling
  restrictions from the compiled card.
* [ControlReference.java](reference/ControlReference.java) compares 3,840
  instant-speed control decisions across five priority windows and two
  turns in a three-player game. [TakeReference.java](reference/TakeReference.java)
  checks the ordered choices in 2,088 multi-target control and exchange
  decisions, including mixed types and optional target counts.
* [TutorReference.java](reference/TutorReference.java) checks the voluntary
  casting decision for Intuition using Forge's own definition on the Java side.
  In this revision the hidden-zone subability tries to target the controller
  when only an opponent is legal. ChangeZoneAi passes in all 100 cases.
  A separate Rust test forces the play, checks the prepayment observation,
  and masks one search result to verify that its identity stays hidden.
* [WalkerReference.java](reference/WalkerReference.java) checks 2,688
  declarations protecting a planeswalker, including attacks from pairs
  of creatures. [BlinkReference.java](reference/BlinkReference.java)
  compares 2,744 decisions to reset loyalty or remove harmful counters.
* [TeamReference.java](reference/TeamReference.java) compares 360 burn
  decisions in four-player free-for-all and team games.
* [LibraryReference.java](reference/LibraryReference.java) covers 3,888
  library decisions. [VariableReference.java](reference/VariableReference.java)
  compares 288 decisions to cast, choose X and assign damage.
* [ResourceReference.java](reference/ResourceReference.java) tests
  nonbasic-land damage and delayed face-down cards. [ProtectionReference.java](reference/ProtectionReference.java)
  tests how the source color, controller and target affect responses to
  a spell on the stack.

* [ArmyReference.java](reference/ArmyReference.java) compares attack and
  block declarations for pairs of attackers against one defender on 720
  boards. [SacrificeReference.java](reference/SacrificeReference.java)
  checks the creatures offered to satisfy a minimum total power.
* [ChoiceReference.java](reference/ChoiceReference.java) tests choosing
  X for a sequence of conditional effects. [ReplayReference.java](reference/ReplayReference.java)
  checks graveyard eligibility, willingness, mana reserves and weighting
  when deciding whether to grant permission to play from the graveyard.
* [GateReference.java](reference/GateReference.java) and
  [PowerReference.java](reference/PowerReference.java) cover Gate searches
  and a mass removal spell that uses a creature's power as its threshold.
  Each includes a third player.
* [ScrollReference.java](reference/ScrollReference.java) compares naming
  a card before a random reveal. [NameReference.java](reference/NameReference.java)
  tests naming a source of activated abilities. Forge's unseeded selection
  between otherwise tied noncreature artifacts is excluded. IronSmith
  uses a separate deterministic draw for those ties.
* [BuyReference.java](reference/BuyReference.java) compares 1,600 choices
  to pass, cast or pay extra. The Rust prompt uses mana-only costs.
  [CopyReference.java](reference/CopyReference.java) checks 1,680 responses
  to spells with seven different effects across all four profiles.
* [TokenReference.java](reference/TokenReference.java) tests sorceries,
  instants and activations with and without haste. [RiotReference.java](reference/RiotReference.java)
  checks the haste or counter decision in five timing windows.
* [MultiReference.java](reference/MultiReference.java) asks the simulation
  picker which creatures to destroy with an optional second target.

* [PairedReference.java](reference/PairedReference.java) compares 36 decisions
  to pass or trade a creature for one controlled by an opponent. The test
  checks the replay of both targets after simulation.
* [PriorityRemovalReference.java](reference/PriorityRemovalReference.java)
  compares 2,880 decisions to destroy a creature or wait, varying life,
  evasion, next-turn blockers, profile and seed.
* [DefenseReference.java](reference/DefenseReference.java) tests 2,368
  triggered decisions in three-player games. [DangerReference.java](reference/DangerReference.java)
  compares four threat predictions for each of 1,296 stack states.
* [BacklashReference.java](reference/BacklashReference.java) compares
  1,210 choices for Guilty Conscience and Grisly Sigil.
  [LoyaltyReference.java](reference/LoyaltyReference.java) checks 2,448
  activations or passes across Sorin, Gideon, Sarkhan and Ugin. The fixed
  loyalty costs that exceed current loyalty are excluded by the rules.
* [SurvivalReference.java](reference/SurvivalReference.java) compares the
  discard and search choices for Survival of the Fittest. IronSmith uses
  a seat's deck list and visible cards to estimate the remaining options.
  The engine supplies the actual candidate set when the search resolves.

* [JarReference.java](reference/JarReference.java) compares 3,840
  Brain in a Jar activations and refusals, including the final X value,
  with different spells in hand and in the remaining deck.

* [ShapeReference.java](reference/ShapeReference.java) compares 1,820
  Volrath's Shapeshifter decisions, including the identity of the discarded
  creature. With just a land in hand the Java handler can dereference
  a missing permanent spell. IronSmith passes in that situation.
* [EnergyReference.java](reference/EnergyReference.java) tests 2,820
  decisions to activate Electrostatic Pummeler and remember it as an
  attacker, varying combat role, damage, energy, life and opposing abilities.
* [GrantedReference.java](reference/GrantedReference.java) compares 2,048
  optional fight decisions across four seats with and without teams.

* [VatReference.java](reference/VatReference.java) compares 1,380
  pairs of Mimic Vat imprint and token decisions.
* [LotusReference.java](reference/LotusReference.java) compares spending
  Black Lotus for 2,700 combinations of remaining cost, available sources
  and deck composition. The Rust test also checks the payment prompt and
  the decision to begin casting.
* [BarrensReference.java](reference/BarrensReference.java) checks the
  activation, reservation and optional animation of Crawling Barrens in
  1,008 positions. [AnimateReference.java](reference/AnimateReference.java)
  records 22,080 AnimateAi decisions and targets for Mutavault, Celestial
  Colonnade, Mishra's Factory, Tough Cookie, the +1 of Karn, the Great
  Creator and Launch the Fleet across opposing boards, our artifacts,
  ready, sick, tapped and animated sources, five windows, two life totals,
  all profiles and four seeds. Forge applies evasion through static
  abilities of cards in play, so the attack prediction for the copy ignores
  its flying. AnimateAi.canPlayAI does not check mana, which IronSmith's
  legal actions supply. Launch the Fleet resets the targets chosen by its
  Attacking logic, so Forge never casts it on these boards. Crew (the
  crew branch of ComputerUtilCost.checkTapTypeCost) and mass animations
  (AnimateAllAi in timing.rs) are left to their own paths. When the
  animated target is a land, the port holds it for main 2 and refuses the
  ability when the mana cost cannot be paid without it, as Forge does; no
  fixture row targets a land.
  [BoostReference.java](reference/BoostReference.java)
  compares four combat bonuses per case for 480 activated abilities.
* [AristocratReference.java](reference/AristocratReference.java) records
  13,440 activation decisions for Nantuko Husk, Falkenrath Aristocrat,
  Carrion Feeder and Thallid Omnivore, read from their Forge scripts,
  with zero to three Human tokens, an ally that loses its combat or is
  burned on the stack, burn aimed at the outlet, the outlet attacking
  unblocked or into a 2/2 or 4/4, blocking, or out of combat, in both
  main phases and both declare blockers steps, two life totals, a tapped
  out or untapped defender, all profiles and four seeds. The harness
  registers the creature types, without which Forge never finds a Human
  for AristocratCounters.Human. PumpAi checks a pump on the stack with
  canPumpAgainstRemoval, which ignores a saviour that sacrifices another
  permanent, so the plain Aristocrat pump never answers removal. The
  outlets' AIPreference SacCost (other creatures, the type named by any
  "if the sacrificed creature was a ..." bonus first) is inferred from the
  compiled outlet shape; 92 further rows record the creature
  ComputerUtil.chooseSacrificeType pays each outlet with from Human tokens,
  a 0/1, a 2/2 and a Saproling token. CreatureEvaluator lowers the
  value only of a self-sacrifice ability, so the port restores the value
  evaluate.rs removes from an outlet before comparing creatures. The
  recognition reads only the compiled shape, so sacrifice outlets that
  compile the same way but carry no AILogic$ Aristocrat in Forge (for
  example Scarland Thrinax, Gobbling Ooze, Flesh Carver, Hungry Ghoul, or
  a "Sacrifice a creature: gains indestructible" outlet) also take the
  Aristocrat or AristocratCounters logic, where Forge would use the
  generic PumpAi or CountersPutAi; the compiled effects cannot tell the
  two apart without a card-name table.
* [NyxReference.java](reference/NyxReference.java) checks 2,280 choices
  to activate a land for devotion and the color it would produce.
* [WipeReference.java](reference/WipeReference.java) compares 9,408 mass
  returns and exiles, including mixed permanent types, across all profiles.
* [FogReference.java](reference/FogReference.java) and
  [CoverReference.java](reference/CoverReference.java) compare mana
  reservations, the choice of a Fog spell and the decision to cast during
  combat with one or three available lands.
* [EffectReference.java](reference/EffectReference.java) compares 6,880
  EffectAi decisions for Silence, Exhaustion, The Chain Veil, Skullcrack,
  Hallowed Moonlight, Aegis of Honor, Roiling Vortex, War Cadence, Peace
  Talks, Gideon, Ally of Zendikar's emblem, Sorin, Lord of Innistrad's
  emblem (AILogic$ Always, zero to three creatures) and the Effects without
  AILogic$ Misstep, Mana Vapors and Ranger-Captain of Eos, read from the pinned card
  scripts, across six windows (opponent's upkeep, draw and end steps, our
  first main phase, declare attackers and second main phase), four profiles
  and seeds 0 to 3 (Peace Talks adds four seeds, because the first float of
  seeds 0 to 3 always exceeds the 2/3 random gate). Boards vary tapped and
  untapped opposing lands and creatures, our planeswalkers and creatures and
  an opposing life gain, burn or reanimation spell on the stack. The AI has
  ten library cards, except in a second Hallowed Moonlight block with an
  empty library, where its draw subability refuses.
  Skullcrack delegates to its damage instruction: the 160 rows where the
  opponent is at 3 life outside the opponent's end step differ because
  damage.rs plays lethal damage to a player at once when no planeswalker
  can be targeted, while DamageDealAi holds it until that end step. The
  test counts these rows separately.
* [CharmReference.java](reference/CharmReference.java) checks willingness,
  mode counts, eligible modes and their targets in 768 positions. Forge
  shuffles equal choices independently of its seeded game random source.
  The comparison accepts any of those choices and requires the exact set
  when only one combination works. IronSmith uses a separate seeded shuffle.
* [ResponseReference.java](reference/ResponseReference.java) compares
  3,600 decisions to bounce, exile or gain life across five combat and
  end step windows. The comparison includes the next random draw even
  when the AI passes.
* [EvasionReference.java](reference/EvasionReference.java) checks 1,120
  decisions to grant flying before combat. The virtual attack uses the
  live permanent's blocking restrictions.
* [TrickReference.java](reference/TrickReference.java) compares 5,472
  decisions to cast a pump, commit an attacker or hold mana for blockers.
  The fixtures cover six combinations of combat abilities on offense
  and defense, all four profiles, and two random seeds. Both this fixture
  and the Berserk comparison use ordinary Forge cards. GameEntity.equals
  checks the concrete Java class when excluding a hypothetical attacker
  from the list of defenders during a counterattack.
* [TributeReference.java](reference/TributeReference.java) checks 3,024
  two-permanent payments, including the default sacrifice preference of
  the Experimental profile and the value of creatures linked to a Savior.
* [SacPrefReference.java](reference/SacPrefReference.java) checks 18,864
  sacrifice and discard choices with Forge card scripts under all four
  profiles and seeds 0 to 3: sacrifice costs of Ashnod's Altar, Carrion
  Feeder and Claws of Gix, the discard cost of Wild Mongrel, and the
  sacrifice effects of Accursed Centaur, Fleshbag Marauder, Minsc & Boo
  and Curse of the Cabal. The candidates include a token, Kitchen Finks, Bloodghast, Craw
  Wurm, Mox Pearl, a Forest, Basking Rootwalla, Squee, Roar of the Wurm and
  Gravecrawler, with and without Crucible of Worlds. Forge reads SacMe,
  DiscardMe and AIPreference values authored on these cards. IronSmith
  derives them from the compiled abilities, so cards authored with other
  levels can differ. Forge shuffles tied SacMe candidates, and IronSmith
  takes the first. No sacrifice board has a tie, so no row depends on the
  seed. IronSmith
  does not compile the "if Curse of the Cabal is suspended" condition, so
  the comparison uses the curse without it, and it asks the opponent's
  choice directly because the compiled "that player may" is decided by the
  curse's controller.
  Every sacrifice effect (not a cost) uses choosePermanentsToSacrifice.
  ExceptSelf is recognized from a creature's own entry trigger in which
  only its controller sacrifices. Fleshbag Marauder's each-player
  sacrifice is outside it and the fixture checks that it can sacrifice
  itself. Forge authors ExceptSelf on only four cards, and some cards of
  the same compiled shape, such as Spined Fluke and Abhorrent Overlord,
  lack it. For them IronSmith keeps the source when another creature can
  go, and Forge may sacrifice the source instead. They are not in the
  fixture.
* [WideReference.java](reference/WideReference.java) checks which four of
  five spells to play, their order and the decision to wait until after combat.
  Each opening hand has 205 possible nonempty sequences using up to four mana.
* [ModesReference.java](reference/ModesReference.java) checks the order of
  1,901 mode selections across 54 menus in the simulation picker.
* [MaximumReference.java](reference/MaximumReference.java) compares 48
  simulated X announcements, including repeated X and colored costs.
* [SelectorReference.java](reference/SelectorReference.java) checks 339 target
  menus for single spells and consecutive groups of permanents.
* [DistinctReference.java](reference/DistinctReference.java) compares duplicate
  pruning and the search order across two successive card choices. The Rust
  test reverses the live menus before replaying the plan.
* [BidsReference.java](reference/BidsReference.java) compares 19,440 choices
  across two to four seats, varying life totals, hand sizes, opposing armies
  and the number of cards left in the library. When a bid would give Java
  a random bound of zero, IronSmith uses the minimum legal bid.
* [TriggerNumberReference.java](reference/TriggerNumberReference.java)
  checks another 6,615 choices. A single Java repeat count is compared with
  the number of confirmations in IronSmith. An optional discard is capped
  by the available cards in hand.

* [SweepNumberReference.java](reference/SweepNumberReference.java) records
  9,720 casting and target decisions with and without life loss on the
  current or preceding turn.
* [MixedLandReference.java](reference/MixedLandReference.java) compares
  3,024 land choices, mana estimates and decisions to defer a land drop.
  [AvailableReference.java](reference/AvailableReference.java) checks 1,680
  estimates with floating mana, tapped sources and activation costs. The
  reference counts a choice between two mana colors as three in its
  available mana estimate. Actual payments always use IronSmith's rules.
* [VoteReference.java](reference/VoteReference.java) records 1,160 voting
  situations. The controller can see earlier public ballots. For color
  votes it counts opposing public cards, while Java can inspect private
  zones. [SecretVoteReference.java](reference/SecretVoteReference.java)
  compares 280 votes for players in games with two to six seats.
* [ProductReference.java](reference/ProductReference.java) compares the
  traversal order for 11,520 target sequences across two or three groups.
  [DivideReference.java](reference/DivideReference.java) checks 504 divisions
  of counters. IronSmith replays each division against a reversed menu.
* [WeightedReference.java](reference/WeightedReference.java) checks 1,687
  ordered mode selections. Java's simulation iterator counts modes, so the
  fixture excludes selections that exceed the card's point budget.
  [PawReference.java](reference/PawReference.java) checks 1,024 normal
  casting decisions, including the mode costs and the resulting targets.
* [ArrangeReference.java](reference/ArrangeReference.java) compares the
  partition and seeded order for 5,184 scry and surveil decisions. The
  creature average uses the registered deck and visible battlefield
  adjustments. Cards created in hidden zones and face-down changes can
  make that estimate differ from the Java controller's full game view.

* [SeatReference.java](reference/SeatReference.java) covers 1,920 positions
  across two to six seats. Each compares six binary choices, including
  opposing power, mana value parity and the strength of adjacent players.
* [PonderReference.java](reference/PonderReference.java) compares 2,880
  library arrangements and subsequent shuffle decisions. Java returns the
  order of moves to the top, while IronSmith asks for the final order.
  Opposing private hands are excluded from the calculation.
  [PortentReference.java](reference/PortentReference.java) checks timing
  and player selection for 8,400 spells and activated abilities.
* [TribeReference.java](reference/TribeReference.java) records six policies
  in 2,304 three-player situations. They include restricted type choices,
  tokens, commanders and hands with more than one creature type. IronSmith
  counts public opposing cards and estimates its library from the deck list.

* [RoundReference.java](reference/RoundReference.java) plays 64 games
  across four pairs of ordered decks, four profiles and four seeds.
  The two full-game fixtures give the Java AI 120 seconds per spell
  decision because the five-second default can return a pass when the
  test machine is under load.
  Play begins after opening hands, with no mulligans, and continues through
  turn 16 or game end. The comparison includes 912 attack declarations
  and their blocks, life totals, hands, graveyards and battlefield state
  after each main phase and combat. The decks use Forests, creatures,
  damage and destruction. Copies of the same card are interchangeable.
* [GangReference.java](reference/GangReference.java) compares predicted
  group blocks, attacks and actual blocks in 840 positions.
  [StrikeReference.java](reference/StrikeReference.java) checks 5,000
  damage assignments including deathtouch and trample.
* [TypeReference.java](reference/TypeReference.java) tests seven choices
  per position in 1,024 positions. These include landwalk, protection,
  conditional cost reduction and untap restrictions.
* [ChanceReference.java](reference/ChanceReference.java) compares 2,304
  sequences of coin calls, retained results and die selections. Forge
  passes both faces as candidate results with the call flag set even
  for a no-call flip. IronSmith supplies its own physical rolls.
* [ChanceNumberReference.java](reference/ChanceNumberReference.java)
  records 6,510 decisions in
  [chance_and_numbers.txt](reference/chance_and_numbers.txt) with Forge
  card scripts. F rows activate Goblin Bangchuckers, Orcish Captain,
  Frenetic Efreet and Ground Pounder against no opposing creature, a 2/2,
  an Orc or both, at the opponent's end step, our end step, our declare
  blockers step with the source attacking unblocked or blocked, the
  opponent's declare blockers step with the source blocking, and the
  opponent's main phase with their destruction or 2 damage aimed at the
  source on the stack, at 5 and 20 life, for all four profiles and seeds
  0 to 3. F rows also activate RollDiceAi's cost gate on noncreature
  hosts (a {2} roll, a {T} roll, a sacrifice-only roll, a +1 d20 loyalty
  roll and a 0 loyalty roll) at both end steps and our two main
  phases: mana or {T} waits for the opponent's end step, other costs are
  always paid (loyalty abilities only at sorcery speed).
  Destruction does not threaten the Efreet: predictThreatenedObjects
  only considers damage for a FlipACoin saviour. D rows decline Delina's
  repeat. B rows cast Mages' Contest, Illicit Auction and Pain's Reward
  with an empty stack, the opponent's removal on our creature, or our own
  removal on top. C rows record the raise for bids 0 to 11 at six life
  totals, the raise amount and Pain's Reward's opening bid. IronSmith never
  asks the high bidder, so Java's refusal in that case is recorded but not
  compared. N rows record Power Leak's payment with zero to four lands,
  Shapeshifter's Min, Yusri's Max and Expert-Level Safe's Random choice.
  Volcano Hellion's ChooseAnyNumber makes Forge ask announceRequirements,
  which returns the mana left over and ignores AILogic Min. That bug is
  recorded and excluded. Its chooseNumber answer, 0, is compared.
* [CounterKindReference.java](reference/CounterKindReference.java) compares
  counter placement, removal and adjustment for 2,560 menus. The engine
  supplies the selected recipient and the available counter types.

* [CounterTargetReference.java](reference/CounterTargetReference.java)
  checks the play decision and target for six counter spells on 640 boards
  in both main phases.
* [WhoReference.java](reference/WhoReference.java) tests seven player
  selection rules on 1,536 menus for two to six seats, including teams.
  The Rust tests repeat display names to check that choices follow seat IDs.

* [EarthReference.java](reference/EarthReference.java) compares 1,536
  earthbend positions with multiple land names, tapped lands, Auras,
  activated costs and lands that are already creatures.
* [PileReference.java](reference/PileReference.java) records splits, public
  and hidden pile choices and willingness to play across 2,048 pools.
* [SideboardReference.java](reference/SideboardReference.java) compares
  2,048 between-game decisions, including explicit plans and the next
  random roll. The input order is Forge's flattened main deck and sideboard.
  IronSmith uses oracle identities. The comparison uses Forge's unknown
  edition, no collector number and first art for all cards. Other printings
  can change the order of the random rolls applied to proposed swaps.
* [RecurReference.java](reference/RecurReference.java) compares creature
  scores and 8,640 block decisions with embalm and eternalize.
* [StallReference.java](reference/StallReference.java) compares 2,688
  attack declarations against blockers with more toughness than the
  attacker's power.
* [ExertReference.java](reference/ExertReference.java) tests 6,720 exert
  decisions across seven aggression levels. At this revision the additional
  condition for untapping other creatures evaluates with no ability context,
  so the count of tapped creatures controlled by the AI is always zero.
* [RescueReference.java](reference/RescueReference.java) tests seven pump
  and protection responses against 540 stacks with and without a counterspell.
* [EnlistReference.java](reference/EnlistReference.java) compares 1,536
  combat positions with competing attackers and a limited number of helpers.
* [PaymentReference.java](reference/PaymentReference.java) compares convoke,
  improvise and delve in 1,536 positions. A separate test checks that the
  engine can confirm the proposed delve payment after one replan.
* [DefendReference.java](reference/DefendReference.java) tests whether to
  reserve likely blockers for combat in 2,048 convoke decisions.
* [ForageReference.java](reference/ForageReference.java) compares the costs
  paid when a compiled forage action resolves in 768 positions.
* [EvidenceReference.java](reference/EvidenceReference.java) compares 1,536
  graveyards with zero-cost cards and ties. Rust checks each choice with
  both forward and reversed menu order.
* [BerserkReference.java](reference/BerserkReference.java) compares 5,472
  decisions to double a creature's power, give it trample and destroy it at
  the end step if it attacked. The Rust spell uses a different name.
* [TrampleReference.java](reference/TrampleReference.java) compares 1,600
  attacks where trample can deal damage through a single blocker.
* [SourceReference.java](reference/SourceReference.java) compares 768
  prevention decisions and source choices, including two pending spells
  and multiple blocked and unblocked attackers.
* [SiegeReference.java](reference/SiegeReference.java) compares 1,152
  sets of attacks against planeswalkers and a defending player.
  [TurnorderReference.java](reference/TurnorderReference.java) checks 420
  choices and the following random draw with reversed turn order, including
  duels where a single opponent has both the monarchy and initiative.
* [ToughnessReference.java](reference/ToughnessReference.java) compares
  both players' creature scores in 288 positions where the attacker's
  creatures assign combat damage using toughness.
* [MixedReference.java](reference/MixedReference.java) runs 144 spell
  picker scenarios with two creatures and a burn spell. It records the
  first spell, damage target and plan length in both main phases.
  With a 2/2 haste creature and a 2/2 opposing creature, three available
  lands and nine opposing life, the pinned Java simulator can fail its
  game-copy score check before returning a decision. Pass `--repro-copy`
  as the third argument to MixedReference to run this position separately.
  It is excluded from the 144 comparisons.
* [InteractionReference.java](reference/InteractionReference.java) adds 64
  games with instants, flying, reach, deathtouch and trample to the turn
  comparison. The fixtures record 1,017 attacks and passes through combat.
* [TacticsReference.java](reference/TacticsReference.java) adds 64 games
  with counterspells, bounce, exile, life gain, scry and selecting cards
  from the top of the library. The comparison includes 1,024 combat
  declarations across four profiles and four random seeds.
* [TableReference.java](reference/TableReference.java) follows all seats
  through 432 turns of three and four player free-for-all and two-on-two
  team games. It compares life, hands, battlefield, tapped state and
  graveyards after each turn.
* [BalanceReference.java](reference/BalanceReference.java) checks whether
  to equalize lands and creatures or all permanents, together with hands.
  It compares decisions and the next random draw in 1,920 positions with
  two to four players.
* [PlanarReference.java](reference/PlanarReference.java) checks 6,400
  decisions across all four profiles, the 24 distinct parameter sets and
  an unconfigured plane. It covers the roll decision and random stream.
  [ChaosReference.java](reference/ChaosReference.java) supplies the
  individual chaos triggers for the separate mapping check. It includes
  an upkeep trigger to disambiguate two identical reanimation effects.
  IronSmith currently compiles 122 of these 139 samples.
  The compiler cannot currently represent all plane effects, including
  some planar deck reveals and restrictions lasting until planeswalking.
* [ManifestReference.java](reference/ManifestReference.java) compares 1,728
  manifest and cloak decisions with six types of top card, known or hidden,
  varying library size and six timing windows.
* [EtbPreventedReference.java](reference/EtbPreventedReference.java)
  records 480 ComputerUtil.isETBprevented decisions with the real scripts
  of Grafdigger's Cage (the opponent's or ours), Containment Priest,
  Soulless Jailer and Worms of the Earth on the battlefield, or none. M rows
  cast Manifest and Cloak sorceries in our second main phase with a
  creature, artifact, instant or Forest on top of the library, known or
  hidden, with the next random draw. Z rows, under all four profiles and
  seeds 0 and 1, record activating Reassembling Skeleton from our
  graveyard and casting Reanimate (with its target) in four windows.
* [LevelReference.java](reference/LevelReference.java) tests nine Class
  rewards before and after combat on 1,440 boards.
* [DiscardReference.java](reference/DiscardReference.java) compares 1,296
  fixed and variable discard spells including the target, X and next
  random draw with two to four players.
* [DiscardChoiceReference.java](reference/DiscardChoiceReference.java)
  records 26,752 decisions under all four profiles and seeds 0 to 3. Our
  hand mixes lands (none to five), cards we can't cast with three Forests
  and castable spells; the opposing hand holds none, one or three cards.
  In the first main phase, the second main phase and the opposing end step
  it records casting Mind Rot, Faithless Looting, Illuminate History and
  Last Rites, then the cards we discard to Mind Rot, Faithless Looting,
  Illuminate History, Last Rites and Fervent Mastery, Professor Onyx's
  ultimate at six life totals and Mox Diamond, each with the next random
  draw. Forge refuses a sorcery in the opposing end step before any AI
  logic, so the Rust test does not offer it there. Fervent Mastery is
  resolved from its alternative-cost branch alone, and the looting choice
  keeps our hand by leaving the library empty. Its 216 ByOpp rows
  (Default and Reckless, seeds 0 and 1, checked by
  [discard_by_opponent.rs](reference/discard_by_opponent.rs)) record the
  DiscardMeByOpp preference: the two cards we discard to an opponent's
  Mind Rot and to our own, from twelve hands of Obstinate Baloth, Guerrilla
  Tactics, Lightning Bolt, Bloodghast, Loxodon Smiter, Forests and a
  five-mana sorcery, and the card we choose with Duress and Thoughtseize
  from fifteen opposing hands that add Wilt-Leaf Liege and Psychic Purge.
* [RelationsReference.java](reference/RelationsReference.java) checks
  soulbond partners and friend or foe choices from all four seats in
  256 free-for-all and team positions, including identical option labels.
* [CloneReference.java](reference/CloneReference.java) compares 1,024
  copy choices with and without the legendary supertype and 16 meld
  decisions varying ownership, control and presence of the other half.
* [MergeReference.java](reference/MergeReference.java) tests 512 boards
  for mutate targets, selection of the top face, cipher and haunt.
  In this revision, Forge's check for an unspecified blocker cannot
  detect a static restriction against all blockers. This affects cipher
  and creature evaluation. Actual block legality uses the game rules.
* [AttributeReference.java](reference/AttributeReference.java) checks
  576 four-player decisions for suspect and skipped combat, including
  teammates, plus 128 boards for changes to the source's own status.
* [FaceReference.java](reference/FaceReference.java) records 1,600
  decisions to turn a creature face up or down, including scores,
  prospective blocks, unblocked attacks and the next random draw.
* [AmbushReference.java](reference/AmbushReference.java) compares two
  combat timing settings across 224 combinations of phase, turn, life
  and profile. The Rust tests infer these settings from eight compiled
  triggers.
* [DebuffReference.java](reference/DebuffReference.java) compares
  keyword removal during combat and both main phases in 704 positions.
* [ConsultReference.java](reference/ConsultReference.java) compares
  552 reveal-until decisions. IronSmith repeats each position with the
  hidden library reversed.
* [MagnetReference.java](reference/MagnetReference.java) checks redirection
  of damage, pump and removal in 512 four-player situations with different
  targets, teams and mana available.
* [VariantReference.java](reference/VariantReference.java) checks 10,408
  positions for exchanges of life with power or toughness and for returning
  control of creatures to their owners. The self-toughness branch declines
  even when the exchange would improve life.
* [RedirectReference.java](reference/RedirectReference.java) compares
  492 redirection choices and decisions about optional triggers in duels,
  team play and four-player free-for-all games.
* [ActivatorReference.java](reference/ActivatorReference.java) records
  targets, activation decisions and subsequent random draws in 10,752
  positions with reusable damage and tap abilities.
* [RelayReference.java](reference/RelayReference.java) compares the first
  play and plan length in 128 searches with up to 40 triggered abilities
  from a single creature entering.
* [TransformReference.java](reference/TransformReference.java) checks
  3,240 decisions about changing faces, including combat and duplicate
  legendary permanents. [EntranceReference.java](reference/EntranceReference.java)
  covers 10,944 positions with optional and mandatory triggers.
* [ReplyReference.java](reference/ReplyReference.java) checks 1,024
  responses to a spell on the caster's own stack. [WeaveReference.java](reference/WeaveReference.java)
  checks Aura Swap activation and selection in 1,440 positions.
* [ReachReference.java](reference/ReachReference.java) records 720 forecasts
  of noncombat damage. [SeasonReference.java](reference/SeasonReference.java)
  plays 64 games across pairs of profiles, comparing combat declarations,
  life totals and cards in public zones and hands at turn checkpoints.
* [SiphonReference.java](reference/SiphonReference.java) and
  [VolleyReference.java](reference/VolleyReference.java) check 2,720 mana
  decisions and 3,400 damage decisions in two-player, team and four-player
  games. They compare willingness, player choice and the next random draw.
* [PageantReference.java](reference/PageantReference.java) checks 4,608
  decisions about mass animation, keyword removal and tapping creatures.
* [GlimpseReference.java](reference/GlimpseReference.java) checks 2,160
  decisions about looking at cards and revealing them. [SurveyReference.java](reference/SurveyReference.java)
  covers 1,608 searches with multiple card types.
* [BulwarkReference.java](reference/BulwarkReference.java) compares 2,880
  attacks against groups of blockers across all four profiles.
* [ProcessReference.java](reference/ProcessReference.java) covers 6,804
  decisions about repeating effects for players and permanents.
  [DemandReference.java](reference/DemandReference.java) checks 42 casting
  decisions and 462 individual payment choices. [LevyReference.java](reference/LevyReference.java)
  checks the cards remaining in play and in hand, life totals and the
  next random draw across 1,680 resolutions with up to four payments.
* [PumpReference.java](reference/PumpReference.java) records 5,600
  decisions for ten targeted pumps and curses: a pump, flying, a pump with
  hexproof, can't attack or block, can't block, -2/-2, +X/+X, a bonus that
  lasts while an artifact remains tapped, detain and Soul's Grace (life gain
  equal to a target's power, no AILogic, refused in every row). Each pump is tested against five opposing boards, including
  creatures with flying and reach, in seven windows, with four profiles and
  four seeds. Each row records the play decision and the chosen target.
* [PumpAllReference.java](reference/PumpAllReference.java) records 22,400
  decisions for ten mass pumps and curses: Overrun, Holy Light, Infest,
  Rallying Roar, -2/-0 to a target player's creatures, Turn the Tide,
  +1/+1 to a target player's creatures, +1/+0 and haste as a sorcery and
  as an instant, and +1/+1 followed by an untap of our lands (not
  UntapCombatTrick). The haste spells run in main phases only, with our
  creatures summoning sick and, on odd boards, a {T} ability on the first
  of them. Our one to four creatures meet up
  to four opposing creatures in our first and second main phases, our
  declare blockers step, and the opponent's declare attackers and declare
  blockers steps, with and without a 2-damage sweeper on the stack, for four
  profiles and four seeds. Sorceries are tested only in main phases with an
  empty stack. Each row records the play decision, the targeted player and
  the decision for the same ability as an optional trigger.
* [PumpLogicReference.java](reference/PumpLogicReference.java) records
  1,680 decisions of PumpAi card logics on Forge card scripts in
  [pump_specials.txt](reference/pump_specials.txt), for four profiles and
  seeds 0 to 3. S rows activate Aeromoeba (SwitchPT) in our first and
  second main phases and in both declare blockers steps against no
  creature, a 1/4, a 4/1 or a 3/3, and in our declare blockers step with
  4 damage to Aeromoeba or 3 damage to the opposing creature on the
  stack. Forge treats the hidden switch keyword as a useful keyword, so
  it switches whenever combat allows it, whether or not the switch wins
  the fight. With a spell on the stack it asks canPumpAgainstRemoval,
  which never predicts that the switch saves Aeromoeba. K rows cast Might of Old Krosa
  (Main1IfAble) with a 2/2 against no creature, a 3/3 or a 1/1 in our
  first main phase, our declare blockers step, their main phase with 2
  damage to the 2/2 on the stack and our second main phase. Forge
  evaluates +2/+2 because the spell has not been cast yet. F rows activate
  Spike Feeder and Spike Colony with another creature of ours in our main
  phases, their end step and their main phase with 3 damage to the Spike or
  the other creature on the stack. The value comparison ignores power,
  toughness and mana value, so a vanilla creature never beats a Spike.
  T rows activate Kenrith, the Returned King (PumpForTrample) with an
  optional summoning sick 3/3 of ours. D rows cast Declaration in Stone
  (SameName) against opposing creatures with repeated names in our first
  and second main phases; pumpTgtAI refuses it after declare blockers. V rows choose
  the attack trigger targets of Vaevictis Asmadi, the Dire on 56 boards
  through the target prompt, with one requirement for each player. Three
  K rows with Might of Old Krosa against a 3/3 in our first main phase
  (Cautious seeds 1 and 3, Experimental seed 3) reach the random part of
  shouldPumpCard, where the shared instant pump evaluation in
  [timing.rs](timing.rs) draws the attack predictions and the hold roll in
  a different order. The test lists them as known differences. Not
  covered: SwitchPT in our beginning of combat and declare attackers steps
  (the port approximates doesSpecifiedCreatureAttackAI), the MoveCounter
  checks in combat (willKillAtLeastOne is approximated by the destruction
  predictions), the MoveCounter logic of PumpAi (no Pump script uses it)
  and PowerStruggle, whose targets Forge picks at random like the card
  itself.
* [CostGatesReference.java](reference/CostGatesReference.java) checks ten
  activation costs on 13,824 boards across the four profiles: paying life,
  sacrificing another creature or the source, removing a +1/+1 counter,
  discarding, tapping another creature, a -1/-1 counter and damage. It also
  records 12,960 decisions to pay {1}, {3}, 2 life, a sacrifice or a discard
  for an own or opposing source, alone or among several payers. The boards
  vary life, other creatures, hands with and without lands, two or six lands,
  and the window, including blockers against a lethal attack. Further rows
  check the repeated activation and runaway rolls, the AlwaysOnDiscard
  exception, playReusable and the mandatory target fallback. Forge asks
  every payer even after one has paid. IronSmith stops asking, so the
  comparison omits offers that were already paid. No card script uses
  AlwaysOnDiscard. IronSmith keeps its limit of eight activations per turn,
  so the runaway roll, which starts at ten, does not occur in play.
* [ZoneReference.java](reference/ZoneReference.java) records 12,288
  ChangeZoneAi casting decisions for Reanimate, Unearth, Raise Dead, Unsummon,
  Demonic Tutor and Sneak Attack, using the card scripts from the pinned
  checkout. The boards vary the graveyard (up to three creatures, one with
  a life-loss entry trigger), zero to three lands in hand, a creature of
  our own and the window: our first main phase, an opposing attack, our
  second main phase and the opponent's end step. Each row records the play
  decision, Forge's reason and the announced target, for four profiles and
  four seeds. Further rows record the card chosen when a library search,
  Sneak Attack, Kor Skyfisher or Azorius Chancery resolves, and the
  targets of the mandatory entry triggers of Man-o'-War and Sigrid,
  God-Favored. Further rows record whether Sneak Attack and a probe that
  puts a land card from hand onto the battlefield are activated, with a
  legendary creature in hand that may already be in play, and the card
  returned by Roaring Primadox (no AILogic, so the source stays a
  candidate), First Responder (BounceOwnTrigger with counters after the
  return) and Aviary Mechanic (BounceOwnTrigger with nothing after it).
  IronSmith recognizes AILogic$ BeforeCombat from haste and a sacrifice at
  the next end step, NeverBounceItself from a mandatory untargeted return
  of a permanent you control on the source's own entry trigger,
  BounceOwnTrigger from an optional return of another one, and its
  SubAbility from instructions after the return. A mana source estimate
  replaces hasEnoughManaSourcesToCast. The fixture is two-player, so the
  strongest-opponent choice of useRemovalNow off the opponent's turn is
  not exercised. The fixture does not cover chooseSingleAttackableEntity,
  ExilePreference or the sacrifice and life checks of willPayCosts.
* [DamageReference.java](reference/DamageReference.java) records 8,832
  DamageDealAi and DamageAllAi decisions with Lightning Bolt, Forked Bolt,
  Fireball, Jeskai Charm, Pestilence and Stuffy Doll, using the card scripts
  from the pinned checkout. Opposing boards have up to three creatures with
  toughness 1 to 4 and an optional planeswalker at loyalty 2 or 4 with a -5
  ultimate. The windows are our first main phase, an opposing attack, our
  second main phase and the opponent's end step, with the opponent at 20 or
  7 life, four profiles and four seeds. Each row records the decision, X,
  the targets with any division and the next random draw. Forge ranks a
  planeswalker it cannot kill only by its ultimate, and IronSmith infers the
  ultimate from the largest loyalty payment. Jeskai Charm is tested only on
  boards without creatures, because CharmAi shuffles the modes independently
  of the seeded random source and the first mode would then compete. Forge
  checks Stuffy Doll by name, and Guilty Conscience also names Boros Reckoner
  and Spitemare. IronSmith recognizes a creature whose trigger passes the
  damage dealt to it to another recipient that is not its own controller
  or owner (Jackal Pup does not count). The Backlash comparison compiles
  those three cards for this reason. Pestilence, Pyrohemia and Withering
  Wisps carry Forge's DmgAllCreaturesAndPlayers logic, which waits for any
  opponent's end step. IronSmith recognizes them by their end step trigger
  that sacrifices the source when no creatures are on the battlefield;
  other repeatable sources of damage to each creature and each player
  (Thrashing Wumpus) check the race in any phase. The fixture does not
  cover the DiscardLands, DiscardCMCX, BurnCreatures and
  AssumeAtLeastOneTarget logics, battles, chooseSingleEntity, chkDrawback
  or doTriggerNoCost.

* [DamageLogicReference.java](reference/DamageLogicReference.java) records
  32,832 decisions of the DamageDealAi card logics with four profiles and
  four seeds: Drain Life and Soul Burn with Swamps and Mountains, Firecannon
  Blast with and without an attacking creature, Walking Ballista and
  Triskelion with 1 to 4 counters (including attacking, blocked and blocking
  cases), Polukranos's monstrosity and the division of its trigger for X up
  to 9, Fiery Justice, Sarkhan the Mad's three loyalty abilities, Fireslinger,
  Hidetsugu's Second Rite, Chandra, Fire of Kaladesh, Nin, the Pain Artist and
  Master of the Wild Hunt with 0 to 2 Wolves, against 0 to 4 opposing
  creatures in our main phases, combat and the opponent's end step. Each row
  records the decision, X, the targets with any division and the next random
  draw. Forge reads Soul Burn's XColor list "Black,Red" as a colorless shard,
  so determineLeftoverMana finds no X and the AI never casts it; IronSmith
  reproduces that reading for any X restriction naming more than one color.
  The fixture does not cover PowerAtLeast (Dragon's Fire) or the
  DiscardLands, DiscardCMCX and Sorin, Grim Nemesis branches. The Polukranos
  trigger division is exercised directly; the trigger's own target prompt
  does not call it yet, because the trigger's X (the monstrosity amount) is
  not visible to the controller when its targets are chosen. When no safe
  creature can take the remaining damage, Forge falls through to the general
  target loop; the port returns no division there and leaves it to the
  generic chooser.

* [DrawReference.java](reference/DrawReference.java) records 4,450 decisions.
  Sign in Blood, Night's Whisper, Words of Wisdom and Stroke of Genius are
  cast at 2, 5 or 20 life with 1, 3 or 40 library cards and 1 or 7 cards in
  hand, in the first and second main phases, the opponent's end step and
  our upkeep, for all four profiles and seeds 0 to 3. Rows record the
  decision, the player target and X. Further rows place Laboratory Maniac
  on either side with 0 to 2 library cards, test Necropotence with and
  without Yawgmoth's Bargain and an opposing Black Vise, activate the
  Bargain through DrawAi, and choose the number of cards for Truce
  (GainLife) and an optional draw (OptionalDraw). The Necropotence rows call
  SpecialCardAi directly, as in the Resource comparison. Forge identifies
  Laboratory Maniac and Black Vise by name. IronSmith recognizes the
  compiled draw replacement and the upkeep damage equal to cards in hand
  minus four. Other draw programs, activated draw abilities, ConsiderPrimary,
  LifeLessThan, RespondToOwnActivation, DoSacrifice, the LowPriority unless
  cost and DrawAi.confirmAction are not covered.

* [RitualReference.java](reference/RitualReference.java) records 55,268
  ManaAi decisions with the card scripts from the pinned checkout. Dark
  Ritual, Seething Song, Black Mana Battery with zero to four charge counters
  and Rousing Refrain against zero to nine opposing cards are tested with
  one to three Swamps, Mountains or both, and with hands containing a black
  3-, 4- or 5-drop creature with or without haste, a red 4- or 5-drop, a
  black instant, a green creature, a colorless artifact creature, or none.
  The windows are our first and second main phases and the opponent's end
  step, for all four profiles and seeds 0 to 3. Rows record the decision,
  the number of counters removed and the target. Further rows activate
  Llanowar Elves or a Forest, with and without Tyvar the Bellicose, in both
  main phases and both end steps. No decision depends on the profile or
  seed. Forge does not check its own cost or summoning sickness at this
  point. IronSmith compares the same willingness, and the priority menu
  checks only actions the engine offers. A further 2,916 rows (Default
  profile, seed 0) cast Songs of the Damned with zero or five creature
  cards in our graveyard, Cabal Ritual with zero or seven, Rite of Flame
  with zero or two Rite of Flame in our graveyard, and the Mana spells
  without AILogic Channel the Suns, Manamorphose and Irencrag Feat, over
  the same hands, lands and windows. Forge reads AILogic$ ManaRitual,
  ManaRitualBattery and ActivateOnce from the scripts. IronSmith reads the
  shape every ManaRitual script shares: mana of one color (or colorless)
  for its controller, possibly retained or restricted, with nothing beside
  it but a target and the card's own exile. A Mana spell of any other shape
  (more than one color, any color, a combination, a draw or a restriction
  effect) is passed, as ManaAi.checkApiLogic answers CantPlayAi for it.
  manaReceived is the root production only, evaluated for the game
  (graveyard counts, threshold self-replacements), as
  AbilityUtils.calculateAmount computes Amount$; later production effects
  such as Rite of Flame's SubMana are not counted. IronSmith recognizes a
  battery from a cost that removes any number of counters with mana for
  each counter removed, and recognizes ActivateOnce from a trigger on a
  resolving mana ability limited to once each turn. Infernal Plunge
  (sacrifice a creature, add {R}{R}{R}, no AILogic) compiles to the same
  shape as Culling the Weak (AILogic$ ManaRitual), so IronSmith treats it
  as a ritual where Forge passes. Mana scaled by a creature sacrificed for
  the cost (Sacrifice) is not read as a ritual. The fixture does not cover
  RestrictValid spending restrictions, ManaRitual on activated abilities
  such as Magus of the Coffers, activateForCost, willUntap, mana that
  persists between phases (canRampPool), mana burn or ManaReflected
  triggers. The Produced$ X searchCMC adjustment never applies at the
  pinned revision, as no ManaRitual script has Produced$ X.

* [TapReference.java](reference/TapReference.java) records 51,072 TapAi
  and TapAllAi decisions. Icy Manipulator, an instant tapping up to two
  creatures (Frost Breath without its untap drawback), an instant tapping
  one creature (Pressure Point without its draw), Sleep without its untap
  drawback, a land with {1}, {T}: tap target creature (with and without a
  Citadel of Pain that grants AITapDown to lands), an artifact that taps
  itself (Defined) and an instant tapping X creatures for {X}{1} are tested
  against 19 opposing boards of zero to three untapped, tapped or summoning
  sick creatures, a mana rock, a utility land, an artifact without abilities
  and a creature sacrificed when targeted, with no creature, a ready 2/2 or a
  summoning sick 4/4 of our own. The windows are the opponent's upkeep,
  beginning of combat, declare attackers step and end step, and our first
  main phase, beginning of combat and second main phase, for all four
  profiles and seeds 0 to 3. Rows record the decision and the targets. No
  decision depends on the seed. Sleep is offered only in our main phases,
  as the engine offers a sorcery. Forge marks a creature that dies when
  targeted with SVar Targeting:Dies. IronSmith recognizes the compiled
  sacrifice trigger. Goblin Polka Band (SpecialCardAi.GoblinPolkaBand) is
  not covered: IronSmith does not compile its Oracle text, either the
  {R} paid for each target or random targets. Mandatory triggers
  (tapUnpreferredTargeting), TargetingPlayer, castSpellInMain1 SVars and
  subabilities, the Arena and AtLeast logic, the Copperhoof Vorrac,
  Stoneshaker Shaman (end-step sacrifice of an untapped land), Well of Life
  and Well of Discovery forms of AITapDown (the two Wells grant it only to
  lands you control, so a recognizer for them needs a controller check that
  tap_down does not have), an ability whose only cost is a tap
  (handled by the reusable activation check) and willPayUnlessCost are not
  covered.
* [TokenAiReference.java](reference/TokenAiReference.java) records 2,240
  TokenAi and ManifestBaseAi decisions across the four profiles. X tokens
  (Secure the Wastes with {X}{G}) are tested with one to five Forests in
  four windows and four seeds, including the number paid. Monster and
  Cursed Role sorceries are cast in both main phases with up to two of our
  creatures and up to two of the opponent's, with seeds 0 to 4; seed 4's
  draw fails the 80% token chance, which a Role skips once it has a
  target. "Target player" and "target opponent" create a token in both
  main phases, and a Flash Foliage token blocks one of seven attacking
  groups, including the target. These two use w_1_1_soldier and
  g_1_1_saproling, which are in the CMM token set: TokenInfo.getProtoType
  draws twice for such a token (TokenDb picks a printing, then
  PaperToken.getImageKey an art), and only once for a token outside the
  edition such as w_1_1_warrior, which tokens::preview does not model.
  A 4/4 flier entering
  attacking chooses among the defending player and up to two
  planeswalkers while its source attacks the player or a planeswalker.
  Najeela's optional token is offered with no combat, an attack by us and
  an attack by the opponent. Scroll of Fate manifests from ten hands of
  lands, creatures, artifacts, an enchantment, a planeswalker and an
  instant, and the same hands are offered as an optional choice, which
  declines when no card qualifies (a planeswalker's loyalty counters are an
  ETB replacement in Forge, so it never qualifies). getMaxXValue's isManaSourceReserved rolls were measured on the
  Java AI: each affordable X rolls once per source, and the failed
  increment rolls two fewer than the last affordable payment (one fewer
  than the fixed part when no X is affordable). tokens.rs keeps this count
  locally; the shared choices::maximum_x rolls the full last payment again.
  Not covered: canInterruptSacrifice beyond the existing stack check,
  willPayUnlessCost (Fabricate and Development), RandomPT, the mandatory
  tgtRoleAura and opponent-only trigger targets of doTriggerNoCost,
  canBeBlockedProfitably when several players defend, BuffedBy hints,
  tokens with modes, manifest X, and the AILogic Curse checks of
  ChangeZoneAi, ComputerUtil and ComputerUtilCard.
* [AttachReference.java](reference/AttachReference.java) compares 7,344
  attach decisions across the four profiles and four seeds. Nine Aura spells
  (stealing a creature or permanent, reanimating, Curiosity, Rancor,
  flying, +1/+1 and haste, and two that keep a creature tapped) are cast
  in both main phases on twelve boards with sick, tapped, evasive and
  defending creatures and creature cards in either graveyard. A player
  curse is aimed among 27 life totals in a three-player game, and Cranial
  Plating's instant attachment is tested in the main phases and our
  declare blockers step. The Java program loads NonStackingKWList.txt as
  FModel does at startup. Without it every keyword is treated as stacking,
  so a redundant keyword would be considered useful. Not covered: the
  EnchantMe and EquipMe magnet hints (including Once), the Heroic and
  ETB damage filters, AIValid and Guilty Conscience (SpecificCard), the
  ChangeType, Animate, HighestEvaluation, Unenchanted and MoveTgtAura
  logics, the general curse preference (other curses keep the role ranking),
  chooseSingleCard, confirmAction, doTriggerNoCost and the GainControl
  checks in ChangeZoneAi, ChangeZoneAllAi and DestroyAi.
* [NonStackingReference.java](reference/NonStackingReference.java) records
  392 NonStackingAttachEffect decisions across the four profiles. Five
  curse Auras are cast in our first main phase at an opposing 4/4 and a
  1/1, 2/2, 3/3, 4/4 or 0/4 defender, with and without a copy already on
  the 4/4. Three are hinted (can't block with no activated abilities,
  can't attack, can't attack or block). Pacifism has no hint but the same
  shape, and Forge's can't attack filter already drops the enchanted
  creature. A -2/-0 can't block Aura stacks. Three Equipment (first
  strike and base 5/5, both hinted, and a stacking +2/+2) are equipped
  among a 4/4 or 2/2, a 2/2 and a 3/3 or 1/1. The first creature may
  carry a copy, and the source may already equip the second creature.
  Without the hint port, 112 rows differ. Forge never moves an Equipment
  that is already attached on these boards.
* [CountersPutReference.java](reference/CountersPutReference.java) records
  4,576 CountersPutAi decisions on Forge card scripts across all four
  profiles and seeds 0 to 3: Bristling Hydra and Longtusk Cub with 0 to 7
  energy in eight windows (main phases, attacking unblocked or blocked,
  blocking, an opposing end step, and 3 or 4 damage to the source on the
  stack), Tetzimoc's prey counter and its target in four windows, both
  Tempered Veteran abilities with their targets, and the Graft triggers of
  Sporeback Troll and Simic Initiate. Rows whose energy cannot pay the cost
  are omitted because the engine does not offer them. The compiler does not
  read "Reveal Tetzimoc, Primal Death from your hand", so the Rust test
  uses "Reveal this card from your hand", and it offers the activation only
  when the engine lists it as legal. IronSmith resolves the Graft trigger
  before asking, so the port takes the newest other creature as the one that
  entered. Not covered: AlwaysWithNoTgt (Capricopian does not compile),
  CheckDFC, FromDiceRoll, ExiledCreatureFromGraveCMC,
  BoonCounterOnOppCreature, MoveCounter (Spikes), the Tribute
  OppHasCardsInHand logic, Aether Spike and the PayEnergy X choices of
  DamageDealAi and PumpAi, the willPayCosts sacrifice and counter checks,
  and shouldPumpCard inside combat for targeted +1/+1 counters.

* [MillReference.java](reference/MillReference.java) records 10,776
  MillAi decisions in [mill.txt](reference/mill.txt) on Forge card scripts.
  Glimpse the Unthinkable, Doorkeeper, Psychic Drain (X), Liliana, the Last
  Hope's -2, Ghoulcaller's Bell, a self-mill instant, an each-player X
  mill, Jace, the Perfected Mind's -X (the third of its abilities, the
  second that mills, with X bounded by its loyalty) and a targeted mill
  sorcery with a mass +1/+0 subability are cast or activated across all four profiles and seeds 0 to 3, with
  libraries of 3, 8, 10 or 40 cards on each side and zero or one creature
  card in our graveyard (for the mass pump sorcery, a creature on our
  battlefield instead: castSpellInMain1 accepts a PumpAll subability only
  while we control a creature), in our first and second main phases and, for
  instant-speed cards, at the opponent's end step. Each row records the
  decision, the targeted player and X. The trigger rows call doTrigger for
  a targeted upkeep mill, optional and mandatory, with empty and small
  libraries. IronSmith's trigger target prompt does not consult MillAi yet,
  so those rows call the ported doTriggerNoCost directly. Mind Grind is a
  DigUntil ability and Chandra, Torch of Defiance's +1 a Dig ability, so
  neither reaches MillAi; Psychic Drain stands in for the X mill. Not
  covered: chkDrawback for a mill subability, the AtOppEOT logic and X paid
  in an activation mana cost, which have no case in the fixture.

* [LifeReference.java](reference/LifeReference.java) records 6,848
  decisions of the six life handlers on Forge card scripts. Healing Salve's
  life mode, Zuran Orb, Sovereign's Bite, Exsanguinate, Sorin Markov's -3,
  Blessed Wind, Time Walk and Sage of Hours are cast or activated across all
  four profiles and seeds 0 to 3, with both life totals at 1, 4, 10 or 20, in
  our first and second main phases and, for instant-speed cards, while a
  3/3 attacks us and at the opponent's end step. A further set repeats
  each case with an opposing Platinum Angel. Each row records the decision,
  the targeted player and X. Healing Salve's charm is reduced to its life
  mode because CharmAi shuffles the modes outside the seeded random source.
  The trigger rows call doTrigger for Sun Droplet's upkeep payment, Phage's
  combat damage loss and the poisonous trigger of Virulent Sliver, optional
  and mandatory, with and without combat, poison counters at 0, 5 or 9 and
  the angel. IronSmith asks only about the optional payment, through its
  yes/no prompt, so the other rows call the ported doTriggerNoCost directly
  with the damaged player. Not covered: the lifegainPositive and
  lifegainNegative replacement hints (IronSmith treats any possible gain as
  positive), wouldExtraTurnBeSkipped, the Dawnglow Infusion and Ugin special
  cases (a gaining loyalty ability stays with the loyalty strategy), the
  Torgaar and Eternity Vessel triggers, LifeLoseAi.willPayUnlessCost and
  combatantWouldBeDestroyed in playImmediately.
* [PredictReference.java](reference/PredictReference.java) records 660
  single blocks of eleven attackers against twelve blockers in five mana
  configurations. Each row holds the four predicted bonuses,
  canDestroyAttacker, canDestroyBlocker, attackerWouldBeDestroyed,
  blockerWouldBeDestroyed, dealsDamageAsBlocker and shieldDamage. It adds
  1,440 lifeInDanger and lifeInSeriousDanger checks with Worship, Elderscale
  Wurm and Vorinclex, including the remaining life and poison, and 20 seeded
  block declarations per profile. Eight more declarations per profile
  ("tally" rows) send one or two attackers into the controller's own
  unblocked damage and poison tally (combat.rs assign, forecast.rs): 1-power
  and 2-power infect attackers with and without a tapped Vorinclex on the
  defender's side, and two 5/5 attackers against a tapped Elderscale Wurm at
  8 and 10 life. combat_predict::unblocked_cut applies poisonIfUnblocked's
  halved single counter and the per-source floor of
  sumDamageIfUnblocked to that tally. The Wurm rows agree with or without the
  floor, because lifeInDanger already excepts a holding floor. Forge
  evaluates Rampage's count before the trigger has an attacker, so it
  predicts -N/-N, and Player.staticReplaceDamage applies Elderscale Wurm's
  floor but not Worship's. The port reproduces both.
  Not covered: canGainKeyword, possibleDamagePrevention, static damage
  prevention and replacement other than a life floor, continuous bonuses for
  attacking or blocking creatures, exalted, damage and -1/-1 counter block
  triggers, persist, undying, MustBeBlocked, commander damage, toxic and
  poison triggers, and attackerHasThreateningAfflict. Block and blocked Pump
  triggers are read only from the creature's own abilities that pump
  itself; Forge also collects them from every other permanent on the
  battlefield and in the command zone (for example "Whenever a creature you
  control becomes blocked, it gets +1/+1"), which the port ignores. A
  targeted regeneration ability counts as able to target any creature.
  Regeneration and activated pump abilities count only when every cost is
  mana or {T}; Forge's AI cost filters for other costs (checkLifeCost,
  sacrifice costs, isSacrificeSelfCost, and the Monstrosity and Adapt
  exclusions) are not modeled, so those abilities are never counted.

* [AttackRulesReference.java](reference/AttackRulesReference.java) records
  18,688 attack declarations under all four profiles and seeds 0 to 3. Each
  row runs AiController.declareAttackers, which includes reinforceWithBanding,
  then pays the attack costs in declaration order as PhaseHandler does. It
  covers Propaganda, Ghostly Prison and Sphere of Safety with zero to six
  Forests and one to three attackers with and without trample or evasion,
  Silent Arbiter on either side and Crawlspace, Noble Hierarch and Sublime
  Archangel with zero to three other attackers, an opposing Rafiq of the
  Many and Noble Hierarch at four life totals, Benalish Hero and Shield
  Bearer bands, bands with a vigilant Benalish Hero against an opposing
  Rafiq of the Many at low life (the creature notNeededAsBlockers keeps
  home is never an attacker, and vigilant creatures are always free), and
  the payment order under Propaganda, where sortAttackers declares a
  creature with an attack trigger before stronger ones. Rows record the attackers, the mana paid and the creatures
  in a band. Forge's isEffectiveAttacker leaves out a Sublime Archangel
  whose power equals our exalted count in a multiple attack. The port
  reproduces this. The fixture does not separate the tax order inside
  doAssault (with its evasion prediction of used-up blockers) from the
  payment order, and it does not record exert choices.

* [AttackTriggerReference.java](reference/AttackTriggerReference.java)
  records 16,128 attack declarations under all four profiles and seeds 0
  to 3. Each row is a fresh game that runs AiController.declareAttackers
  with Hero of Bladehold, Ulamog's Crusher, Goblin Rabblemaster and a
  Bear, a 0/3 whose attack trigger creates a Thopter (with Forge's
  HasAttackEffect hint) alone and with a Bear, a vanilla 0/3 with a Bear,
  Hero with two Bears, Hero with the vanilla 0/3, a 0/3 whose attack
  trigger only works while we control a creature with power 2 or greater
  (IsPresent$) alone and with a Bear, the vanilla 0/3 with our enchantment
  whose creature attack trigger needs 15 or more life (CheckSVar$), and a
  1/3 whose attack trigger only draws (with the hint), against zero to three 2/2 blockers at 3,
  10 and 20 life for both players. The hazards are an opposing Lightmine
  Field, Revenge of Ravens, Season of the Witch, Darien, King of Kjeldor
  with and without our Rabble Rousing, and our Beastmaster Ascension with
  five quest counters. Card scripts are read from the pinned checkout and
  the game is in the Play stage, where Trigger.requirementsCheck lets
  combatTriggerWillTrigger see attack triggers. declareAttackers adds
  forced attackers from parallel futures that race in Combat.addAttacker,
  so the reference runs the rows on the only worker of the common pool.
  The harness loads no creature type lists, so Forge doesn't recognize a
  subtype like Bear in a presence check; the presence trigger uses power.
  Rows record the attacking creatures. Kazuul, Peacewalker Colossus and
  Masako the Humorless are not covered.

* [CopyPermReference.java](reference/CopyPermReference.java) records
  13,840 decisions under all four profiles and seeds 0 to 3 on boards with
  creatures of different value, a legend and a creature named like the
  source on either side, artifacts and creature tokens. P rows run
  canPlayWithSubs for Rite of Replication, Kiki-Jiki, Saheeli Rai,
  Reflection of Kiki-Jiki (Different), a nonlegendary copy, Cytoshape and
  Shapesharer in the first main phase, our declare attackers step, the
  second main phase and the opponent's end step, with the chosen target.
  T rows record Cryptoplasm's CloneBestCreature target and confirmAction,
  D rows Delina's CopyBestCreature.IgnoreLegendary target, M rows Phantasmal
  Image's entry copy and S rows Second Harvest's DuplicatePerms. The
  Felidar Guardian preference of Saheeli Rai is a name check and is not
  ported. Soul Foundry (AtEOT), Prototype Portal and Cleaver Skaab
  (AtOppEOT), IfDefinedCreatureIsBetter, MomirAvatar, the token-copy player
  and attack choices and the RemoveDeck filter are not compared.
  DuplicatePerms is recognized only when the for-each copy is the
  program's leading instruction; a choice ahead of it (Kindred Charge's
  creature type) leaves the decision to that effect's handler, as Java's
  top-level API does. The AtEOT first-main-phase gate after the
  DuplicatePerms count follows Java's order but has no rows, since Second
  Harvest has no end-step removal.

* [ManaOrderReference.java](reference/ManaOrderReference.java) records
  22,768 decisions under all four profiles and seeds 0 to 3. Every row runs
  canPayManaCost and, when it passes, the real payManaCost, and records the
  state of each source (untapped, tapped or sacrificed) and the life total.
  A rows cast {1}{G}, {2}, {1}{U} and {W} probes, Garenbrig Paladin
  (AIManaPref) and Tin Street Hooligan (ManaNeededToAvoidNegativeEffect)
  with basic lands, Adarkar Wastes, Llanowar Elves, Rogue's Passage and
  snow lands in different orders and hands needing blue, green or both.
  B rows cast Blood on the Snow on snow and nonsnow lands and Pirate's
  Landing and Jaded Sell-Sword (ManaFrom Treasure) with Treasures. P rows
  pay Dismember and Gitaxian Probe at 2, 3, 5 and 20 life, T rows Shatter
  targeting a Treasure, G rows Genju of the Cedars's animation and H rows
  casting it onto a Forest. X rows run canPayCost for a probe, which can't
  be countered or not, under our or an opposing Nether Void and Spelltithe
  Enforcer, and under an opposing Rhystic Study, which asks for {1} but
  carries no AI_SpellsNeedExtraMana: only an unless-payment by the caster
  whose unpaid branch counters the spell or sacrifices counts. C rows pay
  the four probes in the first and second main phase, with an empty hand
  or one needing blue, on boards with Barren Moor (cycling works only from
  the hand, so isPossible adds no 13), Treetop Village and Faerie Conclave,
  Mana Confluence and Horizon Canopy (pay-life costs make them limited
  sources), Sylvan Caryatid and Llanowar Elves (CombatUtil.canAttack fails
  after declare attackers, so the second main phase drops 13). They also
  pin two side effects of the test payment: canPayManaCost's
  predictManaReplacement marks every chosen ability with a sub-ability as
  not undoable, so the real payment scores it 50 higher (the port reruns
  the test payment first; Forge keeps the mark for the rest of the game,
  the port only for that payment), and getAvailableManaSources orders
  limited sources by evaluateCreature, which counts a land's play ability.
  A source whose mana ability sacrifices another permanent goes last
  (useLastManaSources); no row covers it, since such abilities make more
  than one mana or sit on creatures. java_sort reproduces TimSort below
  32 elements only; a shard list of 32 or more abilities hands the
  payment back to the engine. The harness adds Treasure to the artifact types, which Forge
  loads from its type lists. ManaCostBeingPaid keeps unpaid shards in a
  hash map; rerunning with shifted identity hashes changed no row. Gitaxian
  Probe's AIPhyrexianPayment$ Never and Gut Shot's OnFatalDamage are
  not recognizable from compiled effects; the harness removes the
  parameter. Java skips the tax of a counter trigger on an uncounterable
  spell only for Nether Void by name; the port skips any counter trigger.
  Converge, Cavern of Souls, mana reflection, energy costs, mana in pool,
  multiple-mana abilities, snow shards and X costs fall back to the
  engine's own payment.

* [UntapReference.java](reference/UntapReference.java) records 72,320
  UntapAi, UntapAllAi, RemoveFromCombatAi and UntapOrLeaveTapped decisions.
  A rows test Kiora's Follower, Voltaic Key, Arbor Elf, Maze of Ith,
  Spires of Orazca's untap ability, Relentless Assault, Early Harvest and
  an artifact with {2}: untap this artifact (untapped, then tapped) on four
  opposing boards and 18 boards of our own with tapped and untapped
  Forests and mana rocks, tapped creatures that attacked this turn, a
  creature that doesn't untap during its controller's untap step, a tapped
  Kiora's Follower and a tapped artifact creature. Arbor Elf also has a
  3 or 4 mana creature in hand. The windows are our first main phase, our
  declare attackers step with our attackers, the opponent's declare
  attackers and declare blockers steps (one attacker blocked by our 1/1),
  our second main phase and the opponent's end step, for all four profiles
  and seeds 0 to 3. Relentless Assault is offered only in our main phases.
  Rows record the decision, the targets and whether Java tapped a land for
  mana first: when PoolExtraMana finds no tapped land, Java taps the first
  untapped Forest and untaps it. The port chooses that Forest but does not
  tap it first. ComputerUtilMana.hasEnoughManaSourcesToCast counts tapped
  sources, so a tapped Forest makes a spell look castable; the port counts
  each mana source as one mana. G rows check that Gustcloak Sentinel's
  optional trigger is declined, tapped or not, in each window. E rows
  resolve Endoskeleton's bonus on no creature, our 2/2, our 4/4, a 2/2 that
  then dies or an opposing 2/2, with seven sets of other creatures, before
  the untap step choice. L rows make the same choice for Amber Prison's
  lock (on our 2/2, our 4/4, a 2/2 that then dies or an opposing 2/2) and a
  Blackstaff-style Animate of our artifact (in play or dead), with no other
  creature, a 2/2 or a 5/5; Java untaps in every case. No decision depends
  on the seed. The harness marks
  the blocked attacker as blocked, as declaring blockers does. The UntapMe
  SVar (Time Vault), AITapDown on an untap source, the Animate subability
  branch (Koth of the Hammer), untapUnpreferredTargeting for mandatory
  triggers, chooseSingleCard, willPayUnlessCost for UnlessSwitched
  (Paralyze) and NothingRemembered (Coffin Queen) are not covered.

* [PlayReference.java](reference/PlayReference.java) records 6,208
  PlayAi, ReplaySpell, DiscoverAi, RevealAi and PeekAndRevealAi
  decisions in [play_reveal.txt](reference/play_reveal.txt) for all four
  profiles and seeds 0 to 3. The windows are our first main phase and the
  opponent's upkeep, draw and end steps, with Island, Island and Mountain
  (plus Plains or Forests where a row needs them), zero or one opposing
  2/2 and optionally an opposing draw spell on the stack. S rows resolve
  Snapcaster Mage's trigger (optional and mandatory) with no card,
  Lightning Bolt, Counterspell or both in the graveyard. D rows confirm a
  discovered land, 2/2 creature, Murder or Lightning Bolt. M rows offer
  Terminus's miracle reveal with zero to two creatures of ours, zero to
  three opposing creatures and with or without a Plains. V rows reveal
  Delver of Secrets's top card (Bolt, a sorcery, Counterspell, a land or a
  creature). H rows activate Mosswort Bridge with no card, a land, a 2/2
  or Bolt exiled with it, total power below or at least 10 and an empty or
  busy stack. I rows activate Isochron Scepter with nothing, Bolt or
  Counterspell imprinted and choose the card to cast. Kefnet's RevealAi
  logic, revealHandTargetAI, playReusable, NeedsChosenCard, WithTotalCMC,
  CastTransformed, DigAi's AlwaysConfirm, MoJhoSto and spell-based
  ReplaySpell (Arcane Heist's targeted cast) are not covered.

* [SacrificeAiReference.java](reference/SacrificeAiReference.java) records
  26,952 SacrificeAi, SacrificeAllAi and DestroyAllAi decisions in
  [sacrifice_ai.txt](reference/sacrifice_ai.txt) with Forge card scripts.
  C rows cast Diabolic Edict, Innocent Blood, Liliana's Triumph, Barter in
  Blood, Hellion Eruption, Wrath of God, a spell making a target player
  sacrifice three creatures, one making a target player sacrifice X
  creatures, one sacrificing a creature of ours and Imperial Edict
  (Destroy$ True: the opponent chooses a creature, which is destroyed, and
  the AI refuses when the opponent controls an indestructible valid
  permanent), against zero to three
  opposing creatures (one indestructible) and eight boards of up to five
  cheap or expensive creatures of ours with three Forests, in our first
  main phase, the opponent's end step (sorceries become instants) and our
  second main phase, for all four profiles and seeds 0 to 3. Rows record
  the decision and the target player. Java chooses X = 0 for the X spell:
  sacrificeTgtAI calculates the amount before choosing X and limits X to
  that amount. The port pays the maximum affordable X, so the recorded X
  is not compared. T rows resolve Fleshbag Marauder's trigger, a
  creature whose entry destroys all creatures and Wei Assassins'
  Destroy$ True trigger, as optional and as
  mandatory triggers, on the same boards. R rows decide Raiding Party's
  sweeper with zero, one or three Plains of ours, zero to two untapped and
  zero or one tapped white creature of ours, zero, two or four opposing
  Plains, zero to two opposing white creatures and an optional opposing
  4/4. L rows test Minsc & Boo's Lethal sacrifice with six boards of ours,
  four opposing boards and opposing life 20, 5 or 1. E rows choose
  doSacOneEachLogic targets for Vaevictis Asmadi on 56 boards. U rows ask
  for Icy Prison's unless cost, controlled by either player, with one or
  two payers. No decision depends on the profile or the seed. Hellion
  Eruption is never cast: its doMassRemovalLogic finds no opposing
  creature among those it sacrifices. Burning of Xinye's Destroy$ True
  pair (Defined$ You, then a target opponent), the mandatory self-target when no opponent can be targeted,
  SacMe values above 3 (IronSmith recognizes at most 3), FellTheMighty,
  the Always logic and willPayUnlessCost of DestroyAllAi are not covered.
  The port accepts any subability after the sacrifice, as Liliana's
  Triumph's discard. Optional and mandatory sacrifice and sweeper
  triggers, doSacOneEachLogic and the single-payer unless cost are compared
  through the port's functions: IronSmith asks for optional triggers
  through yes/no prompts and has no target hook for doSacOneEachLogic.

* [DestroyReference.java](reference/DestroyReference.java) records 8,736
  DestroyAi decisions in [destroy.txt](reference/destroy.txt) with Forge
  card scripts. Rows cast Murder and Vindicate or activate a synthetic
  creature with "{1}, Sacrifice this: destroy target creature", Vraska,
  Relic Seeker's -3 at loyalty 3, 4 and 6, Spirit Mirror with and without
  Grave Pact, Diaochan, Artful Beauty and an opposing Lethal Vapors, against
  thirteen opposing boards (River Boa with an untapped or a tapped Forest, a
  planeswalker or an expensive artifact beside a creature, an
  indestructible creature, a creature with a shield counter, a lone Lotus
  Petal whose mana ability sacrifices it, and an untapped Forest and a 2/2
  beside an artifact that regenerates only white creatures or beside a 1/1
  that regenerates any target creature), in our
  first main phase and the opponent's declare attackers, declare blockers
  and end step, for all four profiles and seeds 0 to 3. Trigger rows choose
  the target of a mandatory "destroy target creature" trigger with one of
  our creatures beside its source. The Rust test offers each action only in
  the windows its timing permits. The any-target regenerator is a creature
  because timing.rs's port of ComputerUtilCard.useRemovalNow treats any
  noncreature with an activated ability as a threat, which Forge does not;
  with an artifact regenerator Vindicate would pick it in Rust only. The
  X-cost branch (Heliod's
  Intervention), TargetingPlayer, MustTarget, AITgts, stolen permanents
  under a GainControl aura, the activated-this-turn gate of checkAiLogic,
  chkDrawback subabilities, Always, AssumeAtLeastOneTarget and
  AtOpponentsCombatOrAfter are not covered. The last two exist only as
  script hints (Bloodchief's Thirst, Deepfire Elemental) without a
  distinguishing compiled shape. MinLoyalty generalizes Vraska's
  MinLoyalty.4 to every destroying loyalty ability.

* [RequiredBlocksReference.java](reference/RequiredBlocksReference.java)
  records 128 decisions in
  [required_blocks.txt](reference/required_blocks.txt) for the Default and
  Cautious profiles. A 3/3 and a 1/3 or 2/3 menace creature attack two
  2/2 blockers while a 2/2 of the attacker's stays home. The 3/3 has a
  lure, or both blockers must block the 3/3, the 3/3 and the creature at
  home, or both attackers (Card.addMustBlockCard), or nothing. The
  blockers have no extra capacity, can block an additional creature, two
  additional creatures, or any number. Blockers that must block two
  creatures and can block more also gang-block the 1/3 menace attacker
  in makeGangNonLethalBlocks; makeRequiredBlocks itself never adds a
  second block because mustBlockAnAttacker fails once one requirement is
  met. Further rows make the blockers block only the second attacker (a
  1/4 or 2/4 without menace), only the menace attacker, or the 3/3 under
  two timestamps. A blocker whose requirement is the second attacker
  blocks it rather than the first attacker in order, because
  CombatUtil.canBlock(attacker, blocker, combat) refuses non-required
  attackers while mustBlockAnAttacker holds. A requirement on the menace
  attacker alone is no requirement at all: mustBlockAnAttacker asks
  whether the defender's other creatures could block it by themselves,
  and one other 2/2 cannot. The 3/3 named twice counts once, since
  getMustBlockCards copies the timestamp-keyed collections into a
  CardCollection, which is a set. The Rust test records the must-block
  cards as the resolved effect does and compiles the lure and capacity
  statics.

* [BlockOrderReference.java](reference/BlockOrderReference.java) records
  7,090 decisions in
  [combat_blocks_and_ordering.txt](reference/combat_blocks_and_ordering.txt).
  Menace rows declare blocks against a 2/3, 3/3 or 4/3 menace attacker
  with two 1/x blockers of toughness 2 to 5 at life 20 and 4. Chump rows
  face a 3/3 or 5/5 menace attacker, with and without trample, with one
  to three 1/1 blockers at life 2, 4, 6 and 20. Cadence rows give the
  attacking player a permanent with a block tax of 1 or 2 (War Cadence
  after resolution) against two 2/2 attackers and a 3/3 and a 3/3 or 4/4
  blocker with zero to three untapped Forests. Lure rows attack with a
  1/1, 3/3 or 5/5 that all creatures able to block must block, against
  every nonempty subset of a 1/1, a 2/2 and a 4/4. Block rows run for all
  four profiles and seeds 0 to 3. The Rust test records the lure
  requirement as the resolved effect does. Blockers and attackers rows
  call orderBlockers (with and without deathtouch) and orderAttackers for
  dealers of power 1 to 7 and ordered triples from six creatures of
  differing evaluation. Triggers rows call orderPlaySa for every set of
  two to four of ten upkeep triggers (loot, discard, optional rummage,
  evolve, a counter on itself, counters on each creature, a token, a pump
  of itself, a pump of each creature and life gain), in ascending and
  descending order, with an empty hand, a creature in hand and a card
  with DiscardMe in hand. The Rust test uses a flashback sorcery for the
  DiscardMe card and reverses the Java push order, since the engine asks
  for the top of the stack first.

* [PunisherReference.java](reference/PunisherReference.java) records
  27,648 chooseSpellAbilityToPlay decisions for twelve cards in hand (a
  1/1, a 2/2, a 2/2 with flash, a vanilla artifact and enchantment, a
  Plains, Platinum Angel, Leyline of Sanctity, Glorious Anthem, Utility
  Knife, Holy Strength and Chalice of the Void) against sixteen boards:
  none, an opposing Chalice at 1 and 2, Ruric Thar, Ankh of Mishra,
  Painful Quandary, Lethal Vapors, Presence of the Master, Price of Glory,
  Bazaar of Wonders with a same-name creature on the battlefield or in the
  graveyard, our Platinum Angel, Leyline of Sanctity, Glorious Anthem or
  1/1, and four opposing 1/1s. It varies our life (2, 6 and 20), both main
  phases and the opponent's end step, all profiles and seeds 0 to 3. The
  punishing permanents are the Forge scripts of those cards. Lethal Vapors
  omits its {0} ability, which the comparison does not offer to the other
  player. Forge casts a second Platinum Angel, which has no
  NonStackingEffect hint, and casts a card sharing a name with a
  nontoken creature under Bazaar of Wonders, as checkCurseEffects only
  looks for names among the curse permanents. The libraries are empty, as
  the Chalice choice cannot see the opponent's library.

* [PermanentReference.java](reference/PermanentReference.java) records
  3,200 PermanentAi and PermanentCreatureAi decisions (1,632 of them in
  windows where the spell can be cast) for Everflowing Chalice with zero
  to four lands, Chamber Sentry with seven sets of basic lands, Bitterblossom
  at 3, 4, 5 and 20 life, Transcendence at 3, 5, 6 and 20, Mass Hysteria
  with no copy, our copy or an opposing copy, Ball Lightning with and
  without flash, a dashed Goblin Heelcutter with three or four Mountains
  and with or without an opposing 4/4, a blitzed Tenacious Underdog,
  Brothers Yamazaki with zero to two copies in play, a creature sacrificed
  each upkeep unless its controller pays {2}, a 1/1 under our own or an
  opposing -1/-1 anthem, Necropotence at 6, 7 and 20 life, Viashino
  Sandstalker (returned to hand at the end step), a creature sacrificed at
  our end step only if we didn't attack, Phyrexian Unlife at 20 life,
  Grinning Demon at 3 and 20 life and a noncreature enchantment
  sacrificed at the end step. The
  windows are our first main phase, beginning of combat and second main
  phase and the opponent's end step, under all four profiles with seeds 0
  to 3. Rows record "-" where SpellAbility.canCastTiming refuses the
  spell, the X paid for converge and the number of kicks. The scripts
  omit the PlayMain1 hints (and Ball Lightning's and Brothers Yamazaki's
  unrelated abilities) so the Main 1 timing follows the keywords alone.
  Forge casts a third Brothers Yamazaki, as Card.ignoreLegendRule exempts
  the new copy while exactly two are in play. FLASH_ENABLE_ADVANCED_LOGIC
  is on in all four profiles, so the basic flash hold is not ported.
  IronSmith checks the X and kicks through its X and optional cost prompts.
* [CountersAllReference.java](reference/CountersAllReference.java) records
  6,240 decisions across the four profiles. Gavony Township, Black Sun's
  Zenith with three or five Swamps, Ajani Goldmane's -1, Ajani Steadfast's
  -2 with and without another planeswalker of ours, and Leyline of
  Abundance meet none to three creatures of ours and of the opponent in
  our first main phase, the opponent's declare blockers step, our second
  main phase, our end step and the opponent's end step, with seeds 0 to 3;
  sorcery-speed abilities are tried only in our main phases. Rows record
  the play decision and the X paid. An optional trigger putting a +1/+1
  counter on each creature we control is offered on the same boards.
  Aether Vial's upkeep trigger is offered with zero to four charge
  counters over eight libraries of creature cards, and Ratchet Bomb's
  charge activation with zero to three counters against nine opposing
  boards of nonland permanents and lands. Endure's choice is recorded for
  Fortress Kin-Guard, a 0/1 defender enduring 3, a hasty 2/2 enduring 2
  and a 2/2 enduring 2 as it attacks, just entered or able to attack in
  our main phases, attacking, or on the opponent's turn, against five
  opposing boards. Krumar Initiate's endure X is tried in both main phases
  with one, three or six Swamps at 3, 5, 8 and 20 life. The program loads
  the w_x_x_spirit token script and the Tarkir Dragonstorm edition so
  EndureAi can evaluate the Spirit. ComputerUtilCost.checkLifeCost reads
  Krumar's X life payment before X is set and never refuses it.
  CountersPutAllAi.confirmAction is not compared, as optional triggers
  reach doTrigger instead. Not covered: the AILogic Always (Avenger of
  Zendikar's optional trigger cannot be told apart from compiled effects),
  non -1/-1 curses, a targeted player's permanents, the 80% roll of a
  second activation in a turn, the tapped creature-source check of
  subabilities, the EndOfTurnLeavePlay hint, targeted endure, and the
  getAvailableManaEstimate count of nonland mana sources (IronSmith counts
  untapped lands).
* [DelayedTriggerReference.java](reference/DelayedTriggerReference.java)
  records 6,824 decisions across the four profiles. Doublecast and Howl
  of the Horde are tried with no other card, a Bolt, two draw sorceries,
  a draw instant with rebound, a creature or another copy spell in hand,
  two to six Mountains, in our first main phase, the opponent's end step,
  the opponent's declare attackers step and the opponent's first main
  phase with its Bolt at us on the stack, with seeds 0 to 3. The -2 of
  Narset Transcendent meets the same hands with zero, two or four
  Mountains. Reincarnation is tried with six boards of ours against a
  destroy, 3 damage or 1 damage spell on the stack aimed at either
  creature, recording its target. Two sorceries schedule a draw or 3
  damage to each opponent at the next end step. A Grist -2 (sacrifice a
  creature, then destroy) meets five boards of ours and six opposing
  boards. A Heart-Piercer Manticore entry trigger records the decision
  and the creature sacrificed. A Ball Lightning with a pump ability and
  the same creature without its end step sacrifice are sorted with the
  copy spells and other hand cards in 96 saEvaluator orderings. Hand
  cards have their activating player set, as the AI's own menu does.
  SacForDamage is read only by choosePermanentsToSacrifice for devour and
  exploit, so the Manticore's cost takes the worst creature through
  chooseSacrificeType; [tribute.rs](tribute.rs) therefore keeps the
  AILogic Lethal sacrifice choice for mandatory sacrifices only. The
  AILogic Always of five delayed subabilities is a drawback that the
  primary handler already accepts. RemoveDeck's -10 is an authored deck
  hint and is not ported, and neither is the 9 of Ajani's Welcome, Angelic
  Chorus and Pandemonium or the 1 of Wildgrowth Walker, which no compiled
  shape tells apart from unhinted cards with the same triggers.
* [ChooseCardReference.java](reference/ChooseCardReference.java) records
  5,100 decisions. Duneblast, Goblin War Cry, Slaughter the Strong and
  Sadistic Shell Game meet twelve boards of ours and twelve opposing
  boards (tapped creatures included) at 3 or 20 life in our first main
  phase across the four profiles, recording canPlayWithSubs and the cards
  chosen when Forge's ChooseCardEffect resolves. Orzhov Advokist resolves
  for both players on the same boards, and so does Mount Doom's choice of
  up to two creatures (AILogic$ Duneblast, Amount$ 2) on a sorcery host:
  Forge returns the same best creature twice and its CardCollection keeps
  one copy, which the port matches by stopping at a repeated pick. Tangle Wire, with one to three fade
  counters, makes the active player tap from fifteen boards in either
  upkeep. Phylactery Lich, Stronghold Gambit and Monomania choose from
  sixteen, fourteen and eleven artifact or hand sets, and ReplaceDamageAi
  picks among sixteen sets of damage sources. The harness clears the
  host's chosen cards before each gate. Goblin War Cry is never cast: its
  choices name the targeted player before a target is chosen. Sadistic
  Shell Game is never cast: DestroyAllAi's mass-removal check refuses its
  destruction of the chosen cards, none of which exist before resolution.
  Sadistic Shell Game and Monomania use their cardsfolder sub-abilities
  verbatim (DestroyAll ValidCards$ Card.ChosenCard, Discard Mode$
  Defined). CardLists'
  filterToughness keeps toughness at most 1, so LowestCMCCreature prefers
  creatures with toughness 1 or less. The native test compares selections
  as sets, since IronSmith selections are unordered, and treats a single
  mandatory candidate that the engine selects itself as chosen. The
  next-turn attack check that DestroyAllAi makes after the first main
  phase is not ported. Not covered: WorstCard, Clone, NeedsPrevention,
  OwnCard, NotSelf, RandomNonLand, Ashiok, GoodCreature, NextTurnAttacker,
  BowToMyCommand, AtLeast1 and the MustBeBlocked SVar of ReplaceDamageAi.
* [ProtectReference.java](reference/ProtectReference.java) records 28,800
  decisions across the four profiles, plus 994 Default rows described
  below. Gods Willing, Apostle's Blessing,
  Mother of Runes, Akroma's Blessing and a mass grant of protection from
  the color of your choice meet our 3/3 targeted by no spell, 3 or 1 red
  damage, a black destroy or a white exile, against no creature, a green,
  black or artifact 4/4, a green 1/1, or a green and a black 2/2, with the
  opponent at 4 or 20 life, in the opponent's first main phase, our first
  main phase, our declare attackers and declare blockers steps (attacking,
  blocked by every opposing creature), the opponent's declare blockers
  step (blocking its first creature) and our second main phase, with
  seeds 0 to 3. Rows record canPlayWithSubs, the target, the next random
  number and the color chosen by chooseProtectionType with the spell put
  on the stack above the threat; an activated ability resolves as the
  copy MagicStack makes, so the harness asks the copy. 144 mandatory
  trigger rows record protectMandatoryTarget with no creature, our 3/3, a
  1/1 with protection from every color, or both. 112 G rows (Default,
  seeds 0 to 3) activate Giver of Runes in our first main phase, listed
  before or after our 3/3: getProtectCreatures rolls the unblockable
  chance for Giver before ValidTgts$ Creature.Other drops it. 840 D rows
  activate Knight of Dawn (Defined$ Self) in every window against every
  threat, adding a green 2/2 beside three black 2/2s where only the green
  one fights; chooseProtectionType has no target card for a Defined grant
  and falls back to the most prominent opposing color. 42 C rows record
  the color a mandatory trigger picks for the target it chose in combat;
  the port reads the targets the controller last chose for that source.
  Not covered: sorcery-speed protection (ported, without boards), Choices
  that list card types, Gains$ TargetedCardColor, untargeted damage
  threats, the curse Aura threat, the MostProminentHumanCreatures AILogic
  and choosePreferredDefenderPlayer among several opponents (the first
  opponent is the defender). ProtectAllAi accepts every ProtectionAll
  trigger; an optional one keeps the general yes/no handler here.
* [PreventReference.java](reference/PreventReference.java) records 76,800
  DamagePreventAi, RegenerateAi and PhasesAi decisions across the four
  profiles and seeds 0 to 3. Healing Salve's prevention mode, Samite Healer,
  River Boa, Drudge Skeletons, Wrap in Vigor, Teferi's Protection, Death
  Ward, Shield of the Ages, Rainbow Efreet and Reality Ripple meet our 3/3
  and 1/1 (and the card itself when it is a creature) with no spell, 3 or 1
  damage to the victim, 3 damage to us, a destroy or an exile on the stack,
  against no combat, a 4/4 blocked by or blocking the victim, an unblocked
  4/4, a 1/1, or two 4/4s also fighting our 1/1, with an optional existing
  regeneration shield on the victim and our life at 3 or 20, in the
  opponent's first main phase and declare blockers step and our declare
  blockers step and second main phase. Rows record canPlayWithSubs, the
  target and the next random number. 360 mandatory trigger rows record
  phasesUnpreferredTargeting (Shimmering Efreet), regenMandatoryTarget and
  preventDamageMandatoryTarget, and six rows record chooseCardsForEffect for
  a phase-out of any number of creatures with and without AILogic$
  DontPhaseOut (Change of Plans and Ripples of Potential). Healing Salve is
  reduced to its prevention mode because CharmAi shuffles the modes outside
  the seeded random source. Not covered: divided prevention, prevention
  shields already on a player, Defined$ Self prevention, infect damage to
  players, the CantRegenerate sub-effect of a damage threat and untargeted
  phase-outs of other objects (ported, without boards).

* [DigScryReference.java](reference/DigScryReference.java) records 2,797
  decisions from real scripts. 2,224 rows compare ScryAi and SurveilAi
  canPlayWithSubs for eleven cards across phases, hand contents, life
  totals, mana and empty libraries in all four profiles, with the next
  random draw. Glimmer of Genius and Omen of the Sea check BestOpportunity
  and the reservation rolls of its castability test. 480 rows compare DigAi
  for Lead the Stampede, Genesis Wave, Kayla's Reconstruction and Vivien,
  Champion of the Wilds, including the X paid. 28 rows record the
  DigForCreature choice, 15 rows Oath of Druids' DigUntil confirmation and
  50 rows Hermit Druid and Mind Funeral. Seeds 0 to 3 all begin with a
  float near 0.73, above both chance gates, so the rows use seeds 0, 5000,
  12345 and 99999. IronSmith recognizes BestOpportunity from its compiled
  shape (an instant that scries and then draws more cards, or a
  sacrifice-and-mana activation that only scries), so Delightful Discovery,
  which has Glimmer's shape but no hint, would follow BestOpportunity in
  IronSmith but not in Forge. Not covered: targeted scry (ported without
  rows), doTriggerNoCost, PayXButSaveMana (Depala's trigger),
  DigAi.confirmAction (Raiders' Karve, Nylea, Keen-Eyed), EmulateScry (no
  script uses it), the morph branch of DigForCreature, playImmediately for
  a threatened source and MadSarkhanDigDmg.

* [ZoneAllReference.java](reference/ZoneAllReference.java) records 15,824
  ChangeZoneAllAi decisions across the four profiles. Relic of Progenitus,
  Scavenger Grounds and Tormod's Crypt in our first main phase, the
  opponent's end step and our end step, and Twilight's Call, Rise of the
  Dark Realms, Ghastly Conscription, a hand shuffle and a return of our
  creature cards to hand in our first main phase, meet five graveyards of
  ours and eight of the opponent's (zero to seven cards, zero to five
  creature cards, three or four card types) with seeds 0 to 3. Rows record
  canPlayWithSubs and the targeted player. Bag of Holding and Bomat Courier
  rows vary the cards exiled with the source from zero to seven and the
  hand from zero to seven; Shadow of the Grave rows vary the cards
  discarded this turn; graveyard shuffle rows vary both zone sizes and a
  Living Death in hand. 1,440 rows record doTrigger for optional triggers
  that exile a targeted graveyard, put all creature cards onto the
  battlefield under our control, or return our creature cards. Not
  covered: the predictThreatenedObjects case of DiscardAllAndRetExiled
  (a threatened source), the Ugin, Profaner of the Dead and Dawnbreak
  Reclaimer name checks (Dawnbreak's choice is not a mass change in
  IronSmith), multiple-zone origins other than Timetwister, library
  origins, and the IsReanimatorCard count in the library, which would
  read hidden cards.

* [CostChoiceReference.java](reference/CostChoiceReference.java) records
  2,376 rows. 760 rows record the objects AiCostDecision chooses for a
  Crew 3 vehicle and for tapping, untapping and returning one or two
  creatures on random boards of untapped, summoning-sick and tapped
  creatures, and for exiling a creature card from the graveyard, putting
  a card from the hand on top of the library and revealing a creature
  card from the hand with zero to three lands. 720 rows record the
  counter tables of a Tayam remove-three-counters cost, the modal Power
  Conduit with the ANY priority, a Hexavus-shaped self-pump with no
  priority hint, untyped and +1/+1 remove-two costs and a single +1/+1
  counter cost on boards with persist, undying, +1/+1, -1/-1, vigilance,
  flying, training and awakening counters; the Rust test also pays the exact
  tables through the engine's prompts. Counters are set with the map form
  of setCounters so that keyword counters grant their keywords. Forge's
  removeCounter can assign more counters than the cost asks for or than a
  permanent has; such tables are compared but not paid. 896 rows record
  chooseCardsForSplice for an Arcane burn spell and an Arcane draw
  spell with Desperate Ritual, Glacial Ray and a four-mana splice card,
  two to five Mountains, all profiles and seeds 0 to 3.

* [GenericChoiceReference.java](reference/GenericChoiceReference.java)
  records 6,048 ChooseGenericAi decisions in
  [choose_generic.txt](reference/choose_generic.txt) with Forge card
  scripts, for all four profiles; each row also records the next random
  draw. K rows choose for Citadel, Frontier, Outpost, Monastery and Palace
  Siege, Struggle for Project Purity, Mirrodin Besieged and Battle of
  Hoover Dam with seeds 0 to 3, 4000, 5000, 31337 and 123456 (Java's first
  two-way draw is the same for seeds 0 to 3). Battle of Hoover Dam takes
  NCR although its logic is Legion: only Khans and Dragons are matched to
  a choice. B rows resolve Season of Gathering's artifact or enchantment
  mode on 72 boards of artifacts, enchantments and creatures in our first
  main phase and the opponent's upkeep and end step. The choices are
  subabilities whose restrictions require the battlefield, so the
  resolving sorcery never finds a willing choice and Java takes the first
  (Catastrophe and Essence Filter are never cast for the same reason). E
  rows ask the opponent of Soul Echo's controller at six life totals. R
  rows make Liar's Pendulum's guess and Decoy Gambit's choice with zero
  to three opposing creatures, one to six cards in hand and the three
  windows. O rows record Feed the Machine's SelfOthers choice with zero to
  three creatures; IronSmith does not compile "chooses self or others",
  so they are not compared, and the test fails once it does. The
  willingness column of K and B rows (checkAiLogic) is not compared:
  IronSmith makes these choices only during resolution. The Timetwister,
  CreativitySpark and AtOppEOT logics, Counters (Elspeth Conquers Death)
  and the other SelfOthers schemes are not covered.

* [PongifyReference.java](reference/PongifyReference.java) records 14,624
  decisions in [pongify_upgrade.txt](reference/pongify_upgrade.txt) with
  Forge card scripts and token scripts, for all four profiles and seeds 0
  to 3. S rows cast Pongify, Rapid Hybridization, Crib Swap and Polymorph
  against opposing Threats worth less or more than one and a half tokens,
  a tapped Threat and an indestructible creature, with our Threats, an
  indestructible creature and a creature that can't attack or block, in
  our first and second main phases, the opponent's main phase and the
  opponent's main phase with their removal targeting our creature on the
  stack. doPongifyLogic does not consult the stack, so the threatened
  creature is treated like any other. U rows record the willingness, the
  AIPreferenceOverride mana value, the creature getCardPreference
  sacrifices and the target of Birthing Pod, Natural Order and Recurring
  Nightmare with colorless and green creatures on the battlefield, in the
  library and in the graveyard, in both main phases. Proteus Staff,
  Eldritch Evolution and Resculpt are recognized by the same shapes but
  not compared; Contraband Livestock rolls a die before its token and is
  not recognized. The Polymorph shape requires destroy or a move to the
  library, so Transmogrify and Blessed Reincarnation (exile, no AILogic)
  keep the ordinary ChangeZoneAi. Afterlife (destroy, then a Spirit token
  for its controller) has no AILogic in Forge and plain DestroyAi, but its
  compiled shape is the same as Crib Swap's, so the port gives it
  doPongifyLogic; this divergence is accepted and not compared.
* [SmallHandlerReference.java](reference/SmallHandlerReference.java)
  records 2,252 decisions in
  [small_handlers.txt](reference/small_handlers.txt) for all four
  profiles. B rows activate Trap Runner in three combat windows on either
  turn against attackers with and without trample. M rows activate Tangle
  Angler (AllowNonLethal through infect) and a plain lure while attacking
  or not, once per turn, against untapped, tapped and deathtouch
  blockers. P rows decide and target Provoke against boards with tapped
  creatures at two opposing life totals. C rows choose the clash opponent
  among two with empty libraries or known top cards; Forge reads the
  opponents' hidden top cards, so the port needs them known and the test
  marks them as seen. S rows target the Springjack Knight clash trigger.
  R rows cast Bring the Ending and Anticognition against creature spells
  of four costs with one or two open lands, with and without the
  corrupted or eight-card graveyard condition, seeds 0 to 3. A rows
  target the Rampaging Geoderm trigger on either turn; no battle is
  attacked, so the battle preference is untested. V rows record the
  canPlaySa viability and the random room of Lost Mine of Phandelver and
  Tomb of Annihilation, seeds 0 to 3; the Storeroom's CountersPutAi draws
  for shouldPumpCard are reproduced, including the post-combat window
  where only the hold and zero-chance draws remain. D rows pick the
  dungeon at seven life totals against an opponent at 1 or 20 life. L
  rows learn from Lesson sideboards and hands of up to three cards; Forge
  chooses from one list while IronSmith asks for the rummage first. K rows
  activate Karn Liberated's ultimate with exiled piles, an exiled Aura and
  opposing creatures at 20 and 4 life. The sorcery and end-step timing of
  VentureAi.canPlay is ported but not compared; LearnAi and ClashAi
  always play, which the default spell evaluation already does. Like
  Forge's API selection, these handlers apply only when the instruction
  heads the program (past its target selection and May/If wrapper), so a
  venture sub-ability (Fates' Reversal, Bar the Gate) keeps the head's
  handler; the venture_sub_ability_keeps_head_handler test checks it. A
  BranchCounter unless cost of 0 refuses, as CounterAi's CantAffordX does;
  no fixture row has one.
* [OpeningReference.java](reference/OpeningReference.java) records 20,944
  decisions in [opening_lands_livingend.txt](reference/opening_lands_livingend.txt)
  for all four profiles and seeds 0 to 3. O rows order the opening-hand
  actions of hands with Leyline of the Void, Leyline of Singularity,
  Gemstone Caverns and Chancellor of the Annex, on the play and on the
  draw; the Rust test also checks that priority takes the first action or
  continues. U rows call getBestLandAI for library searches over subsets of
  Urza's Mine, Tower and Power Plant, another nonbasic land and a Forest,
  with pieces on the battlefield and in hand. N rows choose a land with a
  legendary land or Flagstones of Trokair in play, ours or the opponent's,
  in both main phases. E rows play a Living End turn with Street Wraith and
  cycling-1 creatures, a cascade instant and a cascade creature, 0 to 6
  creature cards in the graveyard, 0 or 4 creatures in play, a 9 or 12
  card library with or without Living End, life 3, 6 and 20, and two
  opposing 5/5s or none. M rows score hands of 4 to 7 cards holding 0 to 2
  copies of Living End with one or no card to bottom. Forge detects the
  Living End mode by name in the library, while IronSmith reads the
  registered deck less the visible cards, and Forge excepts Flagstones of
  Trokair by name; a renamed card with the same shapes behaves differently
  in Forge and is not compared.
* [ReplacementReference.java](reference/ReplacementReference.java) records
  1,376 decisions in [replacement_choices.txt](reference/replacement_choices.txt)
  for all four profiles and seeds 0 to 3. G rows choose among ordered
  pairs and some triples of Rhox Faithmender, Leyline of Hope, Tainted
  Remedy (controlled by the opponent), Rain of Gore, Lich, Nefarious Lich
  and Sulfuric Vortex. W rows choose among draw replacements: Golgari
  Thug's dredge, Laboratory Maniac and Obstinate Familiar. D rows confirm
  Golgari Thug's dredge from libraries of 0, 5, 8, 9 and 40 cards, with or
  without Laboratory Maniac and with or without a 6/6 creature card in the
  graveyard; Forge ignores the graveyard card. O rows confirm Obstinate
  Familiar's optional skip from libraries of 0, 1 and 5 cards. IronSmith doesn't offer Dredge 4 from a library
  of fewer than four cards, so the Rust test builds the same two options
  for those rows.
* [CopyAbilityReference.java](reference/CopyAbilityReference.java) records
  368 decisions in [copy_spell.txt](reference/copy_spell.txt) for all four
  profiles and seeds 0 to 3. A rows ask Tawnos, Abstruse Archaic, Vantress
  Visions and Weaver of Harmony to copy our activated ability, our
  enters trigger or an opposing harmful trigger of an artifact
  enchantment; Forge declines all of them. C rows respond with a copy
  spell to Memory Deluge, Dawnglow Infusion, a plain four-mana draw spell,
  the same draw spell with an "if {G} was spent" life gain in its second
  clause, or Graven Lore, cast by either player; Forge copies the last two
  wherever it copies the plain draw spell. K rows choose the casualty amount for Grisly Sigil
  with a creature to sacrifice.

* [NameCostReference.java](reference/NameCostReference.java) records 4,832
  decisions in [name_and_cost_exceptions.txt](reference/name_and_cost_exceptions.txt)
  for all four profiles and seeds 0 to 3. D rows target with a {1}
  remove-all-counters ability (Vampire Hexmage's own sacrifice is refused
  by checkSacrificeCost, its evaluation being above 150) in our second main
  phase and the opponent's end step, with Dark Depths, a Thespian's Stage
  copy of it, the opponent's Dark Depths or a plain snow land holding 1, 2,
  3 or 10 ice counters, with or without Marit Lage and an opposing
  planeswalker with 5 loyalty. The Rust test names the land Abyss. S rows
  pay the discard of Reality Smasher's trigger, or of a plain creature's,
  with hands of one to three cards and 0, 2 or 7 lands, and choose the
  discard. T rows pay four spells with Pristine Talisman, Zhur-Taa Druid
  and basic lands. C rows pay Elf and non-Elf spells costing {1}{G} or {2}
  with Cavern of Souls naming Elf and count the mana that makes the spell
  uncounterable. The Rust test casts from the stack, where the engine
  checks the chosen-type restriction.

* [HandlerNameReference.java](reference/HandlerNameReference.java) records
  3,248 decisions in [handler_name_exceptions.txt](reference/handler_name_exceptions.txt)
  for all four profiles and seeds 0 to 3 with Forge card scripts. F rows
  run FightAi.canFight for Savage Punch with PumpAi's +2/+2 in our second
  main phase against the creatures of the fight fixture, with and without
  a creature of power 4 or greater. D rows cast Detention Sphere and
  Suspension Field (without the PlayMain1 hint) in our second main phase
  with vanilla creatures and an artifact on either side. M rows choose
  fabricate for Marionette Master and Cultivator of Blades, just entered,
  beside zero to five artifacts and zero to five 1/1 creatures; the Servo
  preview needs the Commander Masters token set. B rows target Felidar
  Guardian's entry trigger with Saheeli Rai, a plain planeswalker, a
  creature and an artifact; the Rust test confirms the optional exile at
  resolution, where IronSmith asks it, and declines when Forge chooses no
  target.
* [OneCardReference.java](reference/OneCardReference.java) records 2,443
  decisions in [one_card_logics.txt](reference/one_card_logics.txt) for
  all four profiles and seeds 0 to 3 with Forge card scripts. G rows cast
  Goryo's Vengeance (BeforeCombat) with no creature, a legendary creature,
  a nonlegendary creature or both in our graveyard, in each step of our
  turn, the opponent's end step and the opponent's declare attackers step.
  K rows cast Capsize (PriorityOptionalCost) with and without buyback,
  with three or six Islands, one or two copies in hand and 20 or 3 life,
  in our first main phase, the opponent's declare blockers step with their
  4/4 attacking and the opponent's end step; the Rust test expects a cast
  when Forge plays the plain spell, or the buyback spell with six Islands.
  B rows cast Surprise Deployment (SurpriseBlock) in each combat step of
  either turn with no creature, a colorless or a white creature in hand.
  U rows activate the shuffle of Urza, Lord High Artificer (OwnMain2) in
  each window of either turn. D rows play the other shuffle-first cards
  in the same windows: Mind's Desire (Always) and Hazoret's Undying Fury
  cast from hand, and Magus of the Mind's sacrifice ability (no AILogic).
  M rows record the counters Aetherborn
  Marauder moves (FromValid) from creatures and an artifact with +1/+1
  counters, Default profile only.
* [CounterChoiceReference.java](reference/CounterChoiceReference.java)
  records 872 choices in
  [counter_choice_pick.txt](reference/counter_choice_pick.txt) for all
  four profiles. The opponent has a 4-mana creature or sorcery on the
  stack in their second main phase with zero to four untapped Islands; we
  have four Islands and hold pairs and triples of synthetic counters: a
  plain counter, a counter unless its controller pays {3}, one unless
  {1} with a return-an-Island alternative cost, a noncreature counter and
  a spell-or-ability counter, with a tap counter ability on a creature and
  a discard-your-hand counter artifact holding zero, one, two or five
  cards. Snake rows hold a flash creature whose entry trigger counters a
  spell, alone, beside a direct counter or in the graveyard. Binder rows
  put an opposing {4}, {T} draw ability on the stack against a flash
  creature whose entry trigger counters an activated or triggered ability
  (Tishana's Tidebinder, Green Slime), alone, beside Stifle, Disallow or
  a spell-only counter, or in the graveyard. The Rust
  test compiles the same cards, takes the engine's legal actions and
  checks the controller's first priority action.
* [CombatHintsReference.java](reference/CombatHintsReference.java)
  records 1,168 rows in [combat_hints.txt](reference/combat_hints.txt)
  for all four profiles with seed 0. A rows run declareAttackers for a
  3/3 attacker (plain, enrage with HasCombatEffect, afflict 2, a
  becomes-blocked trigger with HasAttackEffect Blocked, a combat damage to
  a creature trigger with HasCombatEffect) against eleven sets of 2/4 and
  1/4 blockers (plain, a blocks trigger with HasBlockEffect, enrage,
  lifelink, alone or beside a 1/1 lifelink chump) with the opponent at 8
  or 20 life. L rows record Fireslinger's ping (DamageAiBase.avoidTargetP)
  with no Aura, Spirit Link on it, on another creature or controlled by
  the opponent, or Armadillo Cloak on it, for our life and the
  opponent's of 3, 10 and 20 in four windows. E rows record
  evaluateCreature for Mardu Blazebringer, Runaway Carriage, Stoic
  Ephemera, Fog Elemental, Crumbling Colossus, Keldon Battlewagon, a
  vanilla 4/4 and a 4/4 defender with an end of combat sacrifice. Keldon
  Battlewagon's script makes it unable to block with a static ability,
  which CreatureEvaluator's keyword test does not see, so its row is
  compared without evaluate.rs's -10 for can't block.
* [FreeSpellReference.java](reference/FreeSpellReference.java) records
  432 first plays in [free_spell.txt](reference/free_spell.txt) for all
  four profiles with seed 0, using the Forge scripts of the hint cards
  under short names. Our turn 5 has two to five untapped lands (Island,
  Mountain, Forest, Island, Swamp) against three Plains and a 2/2. A rows
  in the second main phase hold a draw-two sorcery and a vanilla 3/3 for
  three, alone or beside Frantic Search or Cloud of Faeries (each first
  and last), Snap, Burning-Tree Emissary, Priest of Urabrask, Hidden
  Herbalists or Treachery, and Cloud of Faeries with the 3/3 and with or
  without a zero-cost artifact. B rows in either main phase with one to
  three lands hold a Forest and a 1-drop alone, with Mox Diamond (before
  or after the 1-drop) or Thundering Wurm, two Forests with Thundering
  Wurm and the 1-drop, a Forest with Mox Diamond and the draw sorcery,
  or Mox Diamond or Thundering Wurm alone, and one or two Forests with
  Scorched Earth (with the 1-drop beside two Forests). Forge never casts
  Scorched Earth there: ComputerUtilCost.checkDiscardCost refuses
  discarding the land cards without a DiscardMe preference, and
  [costs.rs](costs.rs) reads a discard restricted to one card type as a
  typed discard part so the same check refuses it. The Rust test
  compiles the same cards, takes the engine's legal actions and checks
  the controller's first priority action.
* [BlightReference.java](reference/BlightReference.java) records 2,952
  BlightAi decisions in [blight.txt](reference/blight.txt), the same in
  all four profiles. T rows ask canPlayWithSubs of an optional
  "{1}: target opponent blights N" and doTrigger of the mandatory
  trigger, for N of 1 and 2, in a duel against nine opposing boards and
  in a three-player game against every pair of them. The boards mix
  vanilla 1/1 to 3/3 creatures, a 1/1 that can't have counters put on it
  and a 1/1 with undying. C rows ask chooseSingleCard for blight 1 to 3
  over every nonempty subset of a 3/3 with undying, a 2/2 with undying
  and a +1/+1 counter, a 1/1 with undying and two +1/+1 counters, a
  vanilla 1/1 and 4/4, and a 1/1 that can't have counters put on it,
  with BlightEffect's options. The Rust test checks the target prompt
  and resolves "Blight N." and "Target opponent blights N." with the
  Forge prompt handlers for both players, then reads which creature got
  the counters.

* [GideonWeaverReference.java](reference/GideonWeaverReference.java)
  records 120 decisions with the renamed Forge scripts of Gideon
  Blackblade and Spike Weaver in all four profiles. G rows run
  chooseSpellAbilityToPlay in our first main phase with Gideon at 4
  loyalty, none, a 2/2, or a 2/2 and a 5/5 flier of ours, and no
  opposing creature or a 3/3, recording the chosen ability and its
  target. W rows ask canPlaySa and canPayCost for Spike Weaver's fog
  (three +1/+1 counters, two Forests) at 20, 12 and 6 life against one
  unblocked attacker of power 3 to 6, in the declare attackers and
  declare blockers steps. The Rust test drives the priority path.

* [AntiBuffedReference.java](reference/AntiBuffedReference.java) records
  960 PermanentAi decisions in [anti_buffed.txt](reference/anti_buffed.txt),
  the same in all four profiles: canPlayWithSubs in our first main phase
  for a green 2/2, a white 2/2, a green 2/2 Sliver or an artifact with
  an activated ability, with two Plains and two Forests, against none of
  or one of the 16 real Forge scripts carrying AntiBuffedBy (read from
  the pinned cardsfolder) and three unhinted cards (a vanilla 3/3,
  Fervor and Angel's Feather). Seat 0 is a duel; in seats 1 and 2 a
  three-player game where the weakest opponent (10 life) holds the
  opposing card, or the other opponent does. The harness registers the
  creature types it uses, as Forge's type lists aren't loaded and a
  Sliver otherwise wouldn't parse. The Rust test drives the priority
  path.

For the native comparisons, run the following from the repository root.

```sh
RUST_MIN_STACK=67108864 cargo test --locked -p ironsmith-engine --example ai_duel forge::
```

To compare all the checked-in expectations against Java, set `FORGE` to
the pinned checkout and `FORGE_CP` to the compiled forge-core, forge-game
and forge-ai classes plus their Java dependencies. From this directory
run the following with a JDK compatible with Forge.

```sh
sh reference/compare.sh
```

To rerun selected suites, pass the class names without their
`Reference` suffix. Use `Reference` for the four base profile checks.

```sh
sh reference/compare.sh Control Take Reserve
```
