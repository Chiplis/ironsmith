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
| DestroyAi and ComputerUtilCard | [land_removal.rs](land_removal.rs) evaluates exchanges of lands and selects an opposing land |
| ComputerUtil and SpecialCardAi | [tribute.rs](tribute.rs) chooses sacrifice payments, including a persistent preference after an exile |
| SpecialCardAi | [exile.rs](exile.rs) and [chain.rs](chain.rs) choose optional exile targets and evaluate the risks of giving opponents a copy |
| SpellAbilityAi and ability handlers | [spell.rs](spell.rs) derives strategy from compiled effects, costs, modes, filters and target requirements |
| AlterAttributeAi, SkipPhaseAi, UnattachAi | [attribute.rs](attribute.rs) ranks suspect targets, checks saddle and solve status, and chooses a player for skipped phases |
| MutateAi, CloneAi, EncodeAi, HauntAi, MeldAi | [merge.rs](merge.rs) chooses recipients, copy sources and the top face of a merged permanent |
| SetStateAi | [state.rs](state.rs) compares forms on private game copies and checks the outcome of hypothetical combat |
| PermanentCreatureAi | [ambush.rs](ambush.rs) recognizes combat effects on flash creatures and distinguishes defense from general combat use |
| ChangeTargetsAi | [magnet.rs](magnet.rs) checks the current targets, life payment and legality of redirecting the spell or ability to its source |
| DigUntilAi | [consult.rs](consult.rs) infers whether a match remains from the registered deck and visible cards |
| DebuffAi | [debuff.rs](debuff.rs) selects a creature with a keyword to remove |
| VoteAi and ComputerUtil | [voting.rs](voting.rs) handles vote timing, named options, votes for cards and votes for players |
| ComputerUtilMana and GameStateEvaluator | [production.rs](production.rs) estimates available mana, including sources that require payment, and scores land production |
| RepeatEachAi, RepeatAi and ChooseGenericAi | [process.rs](process.rs) assesses repeated effects, chooses X and reconsiders costs at each payment |
| AiController and ChooseNumberAi | [bids.rs](bids.rs) chooses secret bids, life payments, sweep thresholds and draw counts |
| PlayerControllerAi and ComputerUtilCard | [choices.rs](choices.rs) ranks prompt choices and checks constraints |
| ComputerUtil, PlayerControllerAi, DigMultipleAi, PeekAndRevealAi and RearrangeTopOfLibraryAi | [library.rs](library.rs) evaluates scry and surveil choices, orders retained cards and decides whether to shuffle |
| ChooseTypeAi and ComputerUtilCard | [tribe.rs](tribe.rs) and [kinds.rs](kinds.rs) compare creature, card and land types in the relevant zones and break ties in Java map order |
| PlayerControllerAi and FlipCoinEffect | [chance.rs](chance.rs) handles coin calls, retained flips, ignored dice, payment and exchanges |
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
| CountersProliferateAi | [proliferate.rs](proliferate.rs) compares gains to activation costs and chooses recipients |
| SpecialCardAi | [intuition.rs](intuition.rs) groups search results by name and utility. [donate.rs](donate.rs) recognizes drawbacks and chooses recipients |
| ChangeZoneAi | [blink.rs](blink.rs) evaluates exile and return choices, loyalty, harmful counters, attachments and entry triggers |
| SpecialCardAi | [loyalty.rs](loyalty.rs) scores loyalty abilities and chooses costs and targets |
| SpecialCardAi | [backlash.rs](backlash.rs) handles reflected and conditional damage |
| SpecialCardAi | [survival.rs](survival.rs) weighs creature discards against a registered deck and ranks the revealed search candidates |
| SpecialCardAi and ScryAi | [charge.rs](charge.rs) chooses when to spend charge counters and how many to remove |
| SpecialCardAi | [energy.rs](energy.rs) evaluates power-based energy boosts, threats and combat commitments |
| ActivateAbilityAi, DrainManaAi, DamageEachAi and AnimateAllAi | [timing.rs](timing.rs) selects players, checks land control and predicts attacks for mass animations |
| ZoneExchangeAi | [equipment.rs](equipment.rs) evaluates Aura Swap and the legal choices at resolution |
| AiController and SpellAbilityAi | [entrance.rs](entrance.rs) checks the targets and drawbacks of entering permanents |
| Triggered choices | [pending.rs](pending.rs) remembers public identities during priority, including automatic passes |
| PlayerControllerAi and AiController | [payment.rs](payment.rs) selects convoke, delve, improvise and waterbend sources and chooses cards for forage and collect evidence |
| AiAttackController and AiCostDecision | [exert.rs](exert.rs) and [enlist.rs](enlist.rs) rank attackers and helpers for optional combat costs |
| ComputerUtilMana and SpecialCardAi | [lotus.rs](lotus.rs) reserves single-use mana sources and checks alternate payments |
| ChooseSourceAi | [source.rs](source.rs) checks incoming damage and selects a source for prevention |
| ComputerUtil | [threat.rs](threat.rs) checks stack effects, pending counters and redundant removal |
| SpecialCardAi, CountersPutAi and AnimateAi | [barrens.rs](barrens.rs) predicts land animation in combat and reserves the land until the second main phase |
| SpecialCardAi and ChooseColorAi | [nyx.rs](nyx.rs) evaluates devotion, available mana and follow-up plays |
| ComputerUtilCard and AiController | [trick.rs](trick.rs) reserves mana for a combat trick and evaluates whether it saves or kills a creature or adds enough damage |
| BalanceAi | [balance.rs](balance.rs) evaluates losing permanents and cards in hand against the opponent with the smallest battlefield |
| ClassLevelUpAi | [level.rs](level.rs) checks immediate triggers granted by the next Class level |
| RollPlanarDiceAi | [planar.rs](planar.rs) selects a roll policy from the compiled chaos ability and checks board, timing and profile restrictions |
| FogAi | [fog.rs](fog.rs) reserves mana, compares expected damage with the danger threshold and checks for existing prevention |
| LegendaryRuleAi | [tribute.rs](tribute.rs) chooses a legend to keep and compares ki or ice counters when appropriate |
| LifeExchangeAi, LifeExchangeVariantAi, PowerExchangeAi, ControlExchangeAi, ControlGainAi and ControlGainVariantAi | [exchange.rs](exchange.rs) chooses opponents and ranks permanents for exchanges and control changes |
| FightAi | [fight.rs](fight.rs) evaluates pairs of creatures, power-based damage and the probability of trading |
| TokenAi | [tokens.rs](tokens.rs) checks the phase, token abilities and available blocks |
| ComputerUtilAbility | [ordering.rs](ordering.rs) ranks actions and sorts creature spells within their original slots |
| SpecialCardAi | [special.rs](special.rs) recognizes selected strategies by compiled effect sequences, costs and counters |
| PlayerControllerAi and AiAttackController | [controller.rs](controller.rs) and [multiplayer.rs](multiplayer.rs) support multiple seats and select opponents |
| GameStateEvaluator, GameSimulator and SpellAbilityPicker | [simulation.rs](simulation.rs), [projection.rs](projection.rs) and [announcement.rs](announcement.rs) score actions, project combat and compare choices |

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
profile if no branch can be scored. Each branch can resolve any number
of existing stack entries while the stack keeps shrinking. The search
stops a branch after 32 segments that leave the stack the same size or
larger. Failed payments and opaque actions can also prevent scoring.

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
  1,008 positions. [BoostReference.java](reference/BoostReference.java)
  compares four combat bonuses per case for 480 activated abilities.
* [NyxReference.java](reference/NyxReference.java) checks 2,280 choices
  to activate a land for devotion and the color it would produce.
* [WipeReference.java](reference/WipeReference.java) compares 9,408 mass
  returns and exiles, including mixed permanent types, across all profiles.
* [FogReference.java](reference/FogReference.java) and
  [CoverReference.java](reference/CoverReference.java) compare mana
  reservations, the choice of a Fog spell and the decision to cast during
  combat with one or three available lands.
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
* [LevelReference.java](reference/LevelReference.java) tests nine Class
  rewards before and after combat on 1,440 boards.
* [DiscardReference.java](reference/DiscardReference.java) compares 1,296
  fixed and variable discard spells including the target, X and next
  random draw with two to four players.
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
