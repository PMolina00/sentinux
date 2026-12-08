# Security policy

**English** | [Español](SECURITY.es.md)

## Supported versions

Only the latest release receives security fixes. Sentinux is maintained by one person, so there are no long-term support branches.

| Version | Supported |
|---|---|
| 0.3.x | Yes |
| older | No |

## Reporting a vulnerability

Please do not open a public issue for a security problem.

Use GitHub's private reporting instead: on the repository page, open **Security**, then **Report a vulnerability**. The report stays private between you and the maintainer.

Include, as far as you can:

- the version (`sentinux --version`) and how it was installed;
- whether it affects the kiosk, the agent, an addon or the deployment scripts;
- the steps to reproduce it, or a proof of concept;
- what an attacker gains, and from where (same host, same network, the internet).

You can expect a first answer within seven days. If the report is confirmed, the fix is published in a new release and the report is credited to you, unless you prefer otherwise.

## Threat model

These are design limits, not vulnerabilities, but they decide how Sentinux can be deployed safely.

**What Sentinux assumes**

- The machines it monitors and the network between them are yours. The agent is meant for a
  **trusted LAN or a VPN** (WireGuard, Tailscale...), never for the open internet.
- Whoever has physical access to a kiosk screen and keyboard is trusted, or the kiosk is in a
  room you control.
- Addons and `config.yaml` are written by the administrator, not by users of the machine.

**Network: plain HTTP agent**

- The agent speaks **HTTP without TLS**. Tokens, metrics and assistant questions travel in clear
  text, so anyone on the same network segment (for example with ARP spoofing) can read them and
  reuse the tokens. Keep port 9095 closed to the internet, restrict it with a firewall or a VPN
  interface (`bind_address`), or put a TLS reverse proxy in front of it.
- The agent **refuses to start** on a non-loopback address without `agent.api_token`. The
  override `agent.allow_insecure_no_token` exists for emergencies and is not recommended.
- **Two tokens.** `api_token` allows reading. `write_token` allows `POST /api/action` and
  `POST /api/ask`; without it those routes answer 403. Use long random values
  (`openssl rand -hex 32`) and different ones.

**The agent runs as root**

- `sentinux-agent.service` runs as `root` with a reduced capability set (`CAP_DAC_READ_SEARCH`,
  `CAP_DAC_OVERRIDE`, `CAP_SYS_PTRACE`, `CAP_KILL`, `CAP_SETUID`, `CAP_SETGID`, `CAP_SYS_RAWIO`)
  and systemd sandboxing (`ProtectSystem=strict`, `ProtectHome=read-only`, `PrivateTmp`, a
  system call filter...). It needs those rights to read SMART data, other processes and the
  Docker socket. A bug in the HTTP parser or in an addon would therefore run with those
  privileges: the code before authentication is kept minimal (headers only, no JSON).
- Addons inherit the privileges of the process unless `addons.run_as` names an unprivileged user.
  Sentinux refuses addons and addon directories that are writable by group or others, or owned
  by someone other than root or the user it runs as.
- `config.yaml` can hold tokens and declares commands (`custom_addons`). When Sentinux runs as
  root it refuses to load a `config.yaml` that is not owned by root or that is writable by group
  or others. Keep it at mode 0600.

**The `ask` proxy**

- `/api/ask` forwards a question (with a system prompt) to a chat gateway, and only accepts a
  loopback URL taken from the configuration, without redirects or proxies, so a client cannot
  make the agent reach other hosts.
- The risk is in the gateway: if it gives the model **tools** (shell, files, network), anyone who
  holds the `write_token`, or who can sniff it on the network, can try to make the model use
  them (prompt injection). Point `ask` at a profile **without tools**, or with tools you would
  accept being called by any holder of the token. If the gateway forwards questions to a cloud
  LLM, they leave your network.

**Physical access to the kiosk**

- The kiosk usually runs as root on the console (`sentinux.service` or kmscon on tty1). Anyone at
  the keyboard can use what the kiosk offers: switch views, open view addons (for example the
  media gallery, which runs mpv), and, if `assistant.write_token` is configured, acknowledge
  actions and ask the assistant.
- Quitting returns to a login prompt, not to a shell (`deploy/kiosk.sh`, `Restart=always`), and
  the in-app configuration editor only edits interface settings, not commands or tokens. Set
  `ui.allow_quit: false` on unattended screens, and do not configure a `write_token` on a kiosk in
  a public place.

**Deployment**

- Whoever holds the SSH deployment key can install a package that runs as root, unless
  `/etc/sentinux/deploy.pub` exists, in which case only packages signed with that minisign key are
  accepted.

## Verifying a release

Releases are built by GitHub Actions from a tagged commit. Each archive comes with a SHA-256 checksum and a build provenance attestation:

```bash
sha256sum -c sentinux-linux-x86_64.tar.gz.sha256
gh attestation verify sentinux-linux-x86_64.tar.gz --repo PMolina00/sentinux
```
