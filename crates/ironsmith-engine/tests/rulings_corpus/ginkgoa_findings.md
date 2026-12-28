# Wave 22b

- Flood of Tears 24465. The unearthed Hellspark Elemental went to exile as expected, but the controller got no permanent back when three other nontoken creatures returned to hand alongside it. The below-threshold control passed. The ordinary four-permanent case 24464 also passed. Check whether the count excludes replaced destinations.
- Flunk 24552. The 3/6 creature remained unchanged at seven cards, then grew to 5/8 at nine cards. The reduction should stop at zero.
- Force Bubble 24708. Six damage produced six depletion counters, but checking for state triggers returned none. The expected sacrifice was never put on the stack, so the test did not reach the second hit.
- Forcefield 24718. The unblocked control lost all five life rather than one. The harness was overwriting the completed blocker declaration before damage. The revised fixture preserves that flag and explicitly selects the unblocked attacker. The blocked trample assertion was not reached in the original run.
