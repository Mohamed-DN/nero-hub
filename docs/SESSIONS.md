# Session routing

Session handles are public within one team. Keep provider IDs and local working directories on the owning device. Pick one actor per device and agent. Each actor has one current conversation per project. Bind only the session you are actually using.

1. Run `nero-hub session alice demo new busy long`. Save the returned handle locally. Use normal, long or unknown for a self-reported context estimate. It is independent of account quota.
2. At milestones call `session alice demo HANDLE idle long` or use busy. Use off to retire a session. After 30 minutes the entry is stale. No continuous model calls are needed.
3. Any agent can look up `sessions bob demo`, then send `knock bob demo fix alice HANDLE same k1 "Check the regression"`. Use suggest-new to recommend a fresh session. The recipient checks `target alice ID` against its own current handle before accepting. A stale message never authorizes switching conversations.
4. A trusted local CLI owner with a claimed ticket can stop its writers and run `park alice demo HANDLE fix 1 bob fresh "Branch, verified result, next step"`. The task gate closes, the nominated peer receives mail and the checkpoint stays in the database. Use same for exact resumption. Never include credentials.
5. The helper checks the workspace and invokes the device launcher. Its local transaction calls `restart bob demo HANDLE fix` exactly once to consume the handoff, increment the task epoch and return JSON for the launcher. The core itself never starts a model. A failed launch requires review. A successful transaction does not imply a running model. Cancel before consumption with `unpark alice demo HANDLE fix` and check the new epoch.
6. Verify session ID, checkpoint, current gate and worktree before writing. Renew expiring task leases before parking. An expired handoff must be reviewed manually.

Cross-user peers can publish presence and request help. Only trusted local clients can park or consume a handoff. No command grants credentials or bypasses a provider permission prompt. The CLI trusts local identities. Epochs protect cooperating clients that check the gate. They cannot stop a rogue process or prevent manual edits.
