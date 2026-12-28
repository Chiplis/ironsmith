### Wicked Guardian, r75068

In wave 18a the controller accepted the enters ability with Mark of Asylum protecting both eligible creatures and four cards available to draw. The hand remained empty. The ruling requires one draw even when damage is prevented. Both the ordinary case (r75070) and removing Guardian before resolution (r75067) dealt two damage and drew a card.

The compiled program follows optional damage with a Happened condition. It may check actual damage instead of the choice to deal it. The revised test checks zero marked damage before the draw assertion to verify prevention on rerun.
