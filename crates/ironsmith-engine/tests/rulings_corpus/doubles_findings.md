# The Peregrine Dynamo copy failure

Wave 6b reproduced one interaction across five rulings (67341, 67343, 67344, 67347, 67348). The player controls both The Peregrine Dynamo and another legendary artifact that is not a commander. The Dynamo should copy the triggered ability from that artifact. The original and the copy should each have their own stack entry.

The original trigger included its ability index and source snapshot. The printed ability's target filter accepted it. Resolving the manually placed Dynamo activation with no optional retargeting left one entry instead of two, before the checks for resolution choices, division, modes, order or source identity. The same original trigger works with other copy cards.

The remaining distinction is between validating the target at resolution and executing the copy. The next fixture pays the activation cost through priority, checks the chosen ability's stack ID and revalidates the binding before the stack count assertion. This tests whether the earlier fixture lacked an activation detail.

The two duplicate legend failures from wave 6 cleared after using nonlegendary copies for the extra permanents.
