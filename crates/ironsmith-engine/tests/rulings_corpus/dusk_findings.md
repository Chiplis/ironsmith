# End-step and end-of-combat checks

Wave 13c raised a possible missed second check of “if you haven't cast a spell from your hand” across Canyon Crab (9651), Emergent Haunting (20371), Inventive Wingsmith (34244), Jem Lightfoote (35113), Prairie Dog (49832) and Wrangler of the Damned (76046). The end-step effects still resolved after recording a hand cast. The revised fixtures cast and resolve a real instant with the end-step trigger still on the stack. The no-response branch expects the effect. Verify with a rerun before counting any confirmed defect.

Two hand-size checks omitted the returned cards (5329, 42165). The linked back face, attributed counter placement, and combat history are now supplied in the respective transformation, counter, and end-of-combat tests. The initial failures in those groups do not independently establish engine bugs.
