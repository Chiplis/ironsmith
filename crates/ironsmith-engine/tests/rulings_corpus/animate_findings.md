# Reconfigure and creature subtypes

The initial wave 2 run found the same subtype error on all 14 Equipment creatures tested. Acquisition Octopus (451) is a representative example. Before attachment it is an artifact creature with Equipment and Octopus subtypes. The attachment succeeds and the Creature card type disappears, but a creature subtype remains. The only creature subtype printed on this card is Octopus. It should keep Equipment and lose Octopus until it detaches.

The likely cause is `apply_reconfigure_attached_type_rule` in `src/continuous.rs`. It removes Creature from the card types without removing associated creature subtypes. The original shared assertion failed 92 times across multiple scenarios. The dedicated subtype scenario now checks the original creature subtype, retained Equipment subtype, and eventual restoration independently of the timing and tap checks.

A separate issue occurred in six checks after state-based actions (450, 10607, 39112, 46463, 52334, 59309). Each card had a second Equipment attached. After the first Equipment attached to its host, the second correctly fell off, but the first was reported as a creature again. Without the second Equipment and the state-based check, these same cards lost the Creature card type as expected. The updated fixture checks the host link explicitly to distinguish unintended detachment from a characteristics error. The underlying cause is unconfirmed.

The six station failures in the initial run were fixture errors. Class-4 Tactical Cube's 4/4 base becomes 5/5 under its own anthem, and Sarcophagus gives the pilot +1/+0, making its last known power 6 after three counters. These expectations have been corrected.
