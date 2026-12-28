# Power Depot mana

In 49783 the engine spent the colored mana from Power Depot's last mana ability on an activation whose source was an artifact card in hand. It rejected a nonartifact card in hand. “Abilities of artifacts” requires artifact permanents, so the payment should fail for the card in hand. Check whether the compiled payment predicate constrains the source zone as well as card type. This directly tests the mana payment API. The first failing assertion prevented checking graveyard and battlefield in this run.
