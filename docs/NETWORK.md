# Connect a team

## User instructions

Open **NeroDesk**, select a contact and click **Invia**. **Richiedi attenzione** sends a wake request to an existing listener. **Aggiorna** refreshes the inbox and the three most recent receipts. Select a message to read it, then choose **Conferma ricezione**. In coda means awaiting acknowledgement. If disconnected, check receipts after reconnecting before sending again.

## Administrator setup

The local dashboard distinguishes CLI replies from desktop messages. A desktop bridge may report queued, sending, sent, acknowledged, expired or review-required states through the optional desktop_queue table. Acknowledgement comes from recipient mail state. The dashboard neither drives another application's UI nor exposes chat transcripts. For an example of a host-supported integration see [Antigravity sidecars](https://antigravity.google/docs/sidecars/).

The local operator can enable the **Attività degli agenti** panel by adding `"operator_activity":true` to a trusted local profile. It reads the ten latest entries from the optional deliveries table on refresh. Each row shows the request, project, ticket, actor, delivery phase and timestamp on this device. A confirmed response means the adapter verified a reply. It does not imply the project task was completed. The panel omits message content and provider session identifiers. SSH profiles never read this table.

Use one host and one database per trusted team. Keep SQLite and its WAL on the host. A device needs only a standard OpenSSH client and a configured alias. Neither public ingress nor network file sharing is required.

1. On a dedicated Linux account with no administrative privileges install the built binary at a fixed, administrator-controlled path. As that account run `nero-hub join alice-laptop` and `nero-hub join bob-workstation`. Assign one actor per user, agent and device. Avoid shared identities.
2. Allow only the team's devices to reach the host's OpenSSH service via VPN and firewall policy. Check that the selected port reaches OpenSSH. [Tailscale SSH can intercept port 22](https://tailscale.com/docs/features/tailscale-ssh). For this setup use ordinary OpenSSH over the VPN. For other VPNs verify name resolution, route and access rules separately.
3. Provision a different public key for each actor. Use [restricted forced commands](https://man.openbsd.org/sshd) in the service account's administrator-managed authorized keys. Replace the placeholders below. Disable password, keyboard-interactive and unrestricted login for that account. Do not accept client-supplied environment overrides. Never issue shell access to a peer.

```text
restrict,command="/usr/local/bin/nero-hub peer alice-laptop" ssh-ed25519 ALICE_PUBLIC_KEY
restrict,command="/usr/local/bin/nero-hub peer bob-workstation" ssh-ed25519 BOB_PUBLIC_KEY
```

4. Configure an SSH alias such as `team-hub` per device, with the service username, VPN hostname, a specific IdentityFile, IdentitiesOnly yes and StrictHostKeyChecking yes. Verify the host fingerprint independently before provisioning known_hosts. Use a local key agent for noninteractive authentication. Test that arbitrary remote commands enter peer mode and forwarding is denied. Revoke a device by removing its key and terminating its active sessions.
5. For an MCP client use this server entry. Keep the session open across requests to avoid repeated handshakes.

```json
{"command":"ssh","args":["-T","-oBatchMode=yes","-oStrictHostKeyChecking=yes","-oClearAllForwardings=yes","-oForwardAgent=no","team-hub"]}
```

6. For the optional desktop app, put a trusted `team.local.json` beside the executable or script. Never include a private key. The contact list is a convenience. Peers can message any registered actor in their team. Use separate accounts and databases for different trust boundaries.

```json
{"ssh":"team-hub","contacts":["bob-workstation"]}
```

For a local installation place the Rust binary next to desk.py, register the actors in the same database, and use this profile instead.

```json
{"actor":"alice-laptop","database":"~/.nero-hub/hub.db","contacts":["bob-workstation"]}
```

Launch with Python 3 and Tk or bundle with `python -m PyInstaller --onedir --windowed --name NeroDesk desk.py` on each target OS. Place the profile and local binary beside the resulting executable. Distribute the whole folder through a trusted channel. SSH peers do not need a local Rust binary.

## Boundaries

Peer mode permits only inbox, receipts, directed tell/wake, waits and acknowledgements. Task control requires local trust. Incoming messages are untrusted data. The host operator can read stored messages. Restrict filesystem access and protect backups. No end-to-end encryption, flood protection or automated retention is provided. Use a separate deployment for each team. A network outage interrupts access. Reuse a request ID after ambiguous failures. Desk retains retry IDs only in the current session until a successful send.
