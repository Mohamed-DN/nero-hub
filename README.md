# Nero Hub

Coordinate AI agents without replaying the conversation. A Rust CLI and a small MCP server share a durable inbox, task reservations and a time-limited coordinator. Each participant can ask another for help, retry a request safely and check whether it was acknowledged.

**v0.3.0 · experimental** · One SQLite writer at a time. Clients can connect from other devices through OpenSSH. No model calls, cloud account or service daemon required by the core.

## Bring in a chat from another project

For the optional invitation window run `python invites.py --actor alice` with Python 3, Tk and the current binary on PATH. The Italian panel generates and copies a short onboarding message on demand. Use `--binary` and `--database` for custom paths. For a graphical smoke test run `python tests/invites.py PATH_TO_BINARY` with a display or Xvfb. The test mocks clipboard access.

On one trusted hub, use a short project alias and a separate invitation for each chat. Each new connection gets its own mailbox even when multiple sessions use the same provider. The host must already be registered.

```sh
nero-hub invite-link alice platform
# In the invited local chat, replace CODE with the one-time output
nero-hub connect assistant database CODE
# Keep the returned actor and handle in that chat. Substitute ACTOR below.
nero-hub share ACTOR alice postgres "Backfill existing rows before validating the new constraint."
nero-hub links alice
nero-hub inbox alice
nero-hub notes alice postgres
nero-hub share alice ACTOR tests "Verified with a populated database."
nero-hub notes ACTOR
```

Paste the whole `nerohub://join/v1/…` link into the CODE argument of `connect` on the same hub. The link is data and never triggers a network request or an automatic OS action. Keep it private. An invite expires in 15 minutes. A new invite for the same host and project replaces the previous one. Cancel with `revoke-invite alice platform`. Update presence with `session ACTOR database HANDLE busy normal` at milestones. A stale presence after 30 minutes means the hub has no recent update. It does not prove that the chat ended.

For another device, the hub operator can redeem the link on the host and bind the resulting guest ID to a dedicated restricted SSH key using the forced command in [NETWORK.md](docs/NETWORK.md). The guest peer offers only its own links, notes, share, inbox, receipts, ack, tell, wait and wait-ack. Keep each guest key separate. Never share the SQLite file across machines.

Notes are explicit, pair-scoped plain text, at most 240 characters each. Exact repeats return the original receipt. Inbox notifications carry the topic and ID. Search the latest five matches or use `notes alice "#42"` for one item. Local MCP supports links, notes, share and unlink. SSH mail permissions are unchanged. Guests are excluded from Rust broadcasts, task assignment and leadership by default. A linked mailbox can exchange direct mail with its host. Use `unlink alice ACTOR` to remove both parties' shared notes and retire the guest. Direct mail and event metadata remain. This is logical removal, not secure erasure.

This feature assumes trusted local processes with a shared SQLite file. Actor names are routing labels. Anyone with direct database or CLI access can impersonate participants. Never paste secrets, private URLs, customer data or chat logs. The basic pattern filter is incomplete. Treat notes as untrusted evidence. Verify before reusing them. Nothing reads a provider's chat history, starts a model or grants repository access.

## Track a delegated goal

After a wake, use the numeric receipt to record the acceptance criterion. Both participants can check progress across sessions. Use a distinct ticket per assignment.

```sh
nero-hub goal alice 42 "Run the local smoke test and attach the result"
nero-hub goals bob
nero-hub goals alice 42
nero-hub verify-goal alice 42 "Reviewed the passing smoke log"
```

Only the sender can verify after acknowledgement, claim and release by the recipient. A release moves the goal to review. A newer wake on that ticket supersedes the earlier open goal. Use `cancel-goal alice 42 "reason"` to close the record without stopping a running process. These local CLI and trusted MCP commands track work without starting a model or changing a provider's native goals. Remote mail peers cannot invoke them.

## Try two agents

Build with stable Rust and a C compiler, then run these commands from the repository root in a POSIX shell. On Windows use `target/release/nero-hub.exe`. Use a fresh database for this example.

```sh
cargo build --locked --release
export NERO_HUB_DB="$(mktemp -d)/demo.db"
hub=./target/release/nero-hub
$hub join alice
$hub join bob
$hub wake alice build @bob check1 "Review the failing test"
$hub inbox bob
$hub ack bob 1
$hub receipts alice
```

The first event in this clean demo is 1. In an existing database use the actual number after `#` in the receipt. Retry with the same sender, ticket, request ID and payload to obtain the original receipt. Changing the payload under that ID fails. An ACK records receipt only.

## Pick the right access level

| Entry point | Intended use | Scope |
| --- | --- | --- |
| `nero-hub brief alice` | Local checkpoint | Coordinator, meter, unread count and own tickets |
| `nero-hub mcp alice` | Trusted local tool client | Messaging, assignments and cooperative task control |
| `nero-hub peer alice` | Forced SSH command | Personal inbox, receipts, directed messages and waits |

See [connecting two users over a VPN](docs/NETWORK.md) and [design and failure modes](docs/ARCHITECTURE.md).

## Work without continuous model polling

- Read `brief` at milestones. Use `inbox` only when needed. It returns up to five items, prioritizing pauses and wake requests. Message bodies are limited to 240 characters.
- Run `wait bob 60` in an existing listener. It returns on mail or timeout. A wake is durable mail. Starting a closed app or scheduling an inference requires a client integration.
- Use `route alice build @bob req2 "Tests passed"` for a directed update. Only a deliberate local `route` to `@all` broadcasts. No chat scraping.
- Use `quota alice ready 30` to declare 30 minutes of availability. A provider meter is optional and separate. The core does not estimate remaining tokens.
- Claim with `claim alice build project/src`. Check `gate alice build 1` before each protected action, substituting the returned epoch. Stop if the gate fails or the hub becomes unreachable.
- To transfer, use `offer alice build 1 bob "Tests passed"`, then `accept bob build 1 "Workspace checked"`. Bob must use the new epoch. Review the worktree and running processes first.

## Verify

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --release
python3 tests/peer.py target/release/nero-hub
```

The database defaults to `~/.nero-hub/hub.db`. Keep it on local disk under a dedicated account. Anyone with direct database or CLI access is trusted. Keep credentials and sensitive content out of messages.

## Desktop

See [session routing and handoff](docs/SESSIONS.md) to coordinate existing conversations and ask another agent to restart a long one.

Nero Desk provides an Italian interface for contact selection, messaging and receipts. See the [user and setup guide](docs/NETWORK.md).
