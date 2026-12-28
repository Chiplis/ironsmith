# Target legality review, wave 14a

- 12704, Concussive Bolt. The illegal-player branch passed. In the legal control, A controlled three artifacts but B’s creature could still block after resolution and continuous-state refresh. Check how the metalcraft restriction selects creatures controlled by the targeted player. Cause unconfirmed. Added explicit player damage and friendly-blocker checks.
- 37300, Kogla and Yidaro. Assignment failed before resolution. The baked destroy instruction allows zero or one artifact or enchantment. Both the enemy artifact and no target should be valid. The rerun diagnostic now includes the actual requirements and selected branch. This is not yet evidence of a failure to counter the ability.
- 15957 and 60423 were fixture problems. Deathrite Shaman gains two life. Snapdax requires a mutation event. Rerun before counting.
