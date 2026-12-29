# Design notes

## Database decision for multiple devices

Keep the current SQLite WAL database on one host. Use the Rust CLI or a restricted peer over SSH. Never mount a live WAL database on a VPN share. This mode has one writer and needs no database server. See [SQLite WAL](https://sqlite.org/wal.html).

For a managed multi-user deployment, use PostgreSQL 19 as the sole authority for assignments, session bindings, leases, message receipts and explicit knowledge grants. A local SQLite spool may retain unsent requests with stable request IDs. It must never acquire assignments offline. On reconnect, fetch committed state before continuing. A single authoritative writer avoids conflicting task ownership. Optional replicas serve reporting only. A failover procedure must fence the old primary and check pending leases.

Bind authenticated user, device, project and session at the service boundary. Use transaction-local scope and [row policies](https://www.postgresql.org/docs/19/ddl-rowsecurity.html) for a non-owner role without BYPASSRLS. Clients never receive a database login. For cross-project notes require both endpoints to be linked. Exclude private-mode chats from persistent sharing. Keep device-specific provider IDs local.

Queue claims use [SKIP LOCKED](https://www.postgresql.org/docs/19/sql-select.html), an expiry and a monotonically increasing epoch. Require that epoch for completion. Model execution and external effects still require idempotency. Use [NOTIFY](https://www.postgresql.org/docs/19/sql-notify.html) as an optional wake signal with no private payload. Always re-read durable rows on reconnect. Avoid adding a separate broker until measured queue latency warrants one.

Run `python tests/pg_coordination.py` with Podman and a cached PostgreSQL 19 Alpine image. The disposable experiment tests concurrent claims, duplicate requests, stale acknowledgements and transaction scope. It simulates a trusted service setting tenant and recipient. Direct SQL clients could change those settings. This experiment provides neither authentication nor a production backend. Migration still needs backup and restore checks, an authenticated service, parity tests and a fenced cutover. The running CLI continues to use SQLite.

```mermaid
flowchart LR
  A[Agent or Desk] -->|SSH over VPN| P[Actor-bound peer]
  B[Second user] -->|SSH over VPN| Q[Actor-bound peer]
  P --> D[(Local SQLite WAL)]
  Q --> D
  T[Trusted CLI or MCP] --> D
```

## Delivery and cost

Each message, mailbox row and deduplication record commits together. An acknowledgement belongs to the recipient. A retry of the same request returns the initial receipts. Downstream effects still need idempotency. Explicit acknowledgement follows the approach in [JetStream](https://docs.nats.io/nats-concepts/jetstream). The client reads five pending messages at a time and the sender sees ten recent receipts. CLI waits sleep between reads and stop within 300 seconds plus database time. MCP limits waits to 20 seconds. Desk refreshes on demand.

[SQLite WAL](https://www.sqlite.org/wal.html) permits concurrent readers on one host. Inbox and receipt queries avoid a write transaction. Schema initialization runs on first use. Multiple devices connect to processes on the same host. Loss of that host stops coordination. Back up with SQLite's backup API and test restores before deployment.

## Authority and failure

Coordinator terms draw on [etcd elections](https://github.com/etcd-io/etcd/blob/main/client/v3/concurrency/election.go) and [Patroni leases](https://github.com/patroni/patroni/blob/master/patroni/ha.py). This implementation uses a single transactional store with no distributed quorum. A coordinator has a 120-second renewable term. Candidates require a recent heartbeat within 300 seconds and an explicit ready declaration. A fresh low, limited or exhausted meter blocks election. Unknown meter data cannot prove available capacity. Use `prefer bob` or `prefer auto` locally. Assignments require a matching term.

Task epochs guard cooperative changes. Pause requires a checkpoint acknowledgement. Transfer requires acceptance. A local wrapper must check the gate before side effects. External tools do not enforce epochs automatically. Two-hour expired reservations remain blocked pending review and owner release. Clock changes affect deadlines. No process is forcibly killed.

The [MCP tools interface](https://modelcontextprotocol.io/specification/2025-11-25/server/tools) is implemented as a small newline-delimited stdio subset. Privileged local CLI access remains outside the peer protocol. These references informed the design. No upstream orchestration service is bundled.

## Next validation gates

Test an actual VPN outage and reconnection between two devices, key revocation, per-peer rate limits, long-running storage growth and signed desktop packages. Benchmark full workloads before setting latency targets.
