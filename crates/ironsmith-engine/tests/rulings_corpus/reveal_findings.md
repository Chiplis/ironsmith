# Hand and draw visibility findings

## Champion behold payments

Cases 10686, 10691, 10698, 10716 and 10720 each present an already revealed matching creature card in hand and four mana of the Champion's color. No legal cast action is offered. The other reveal-only behold cases work. These five have a second cost that exiles the object selected by behold. The compiled cost uses a tagged exile. The general exile cost validator in the engine's exile effect rejects unsupported forms, making chained-cost validation worth checking. The run does not prove that the prior reveal itself caused the failure.

## Howling Mine

Cases 31675–31677 originally shared the same matrix. An untapped Mine triggered after the turn draw, then a branch that tapped it before resolution drew one extra card anyway. The fixture checks the still-present case before the departure case, so this result may be limited to the latter. The source-tapped condition in condition_eval.rs checks the current tapped flag without an explicit departure lookup. This is a possible cause. The revised matrix separates departure and live-source checks and reports both flags. The additional-draw timing case now tests its own ruling independently.
