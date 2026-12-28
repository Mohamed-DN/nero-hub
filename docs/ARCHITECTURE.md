# Design notes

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
