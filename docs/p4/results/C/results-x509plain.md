# X509Plain on platform C

Machine: EC2 `t3.medium`, Windows Server 2025, as in [results-scripted.md](results-scripted.md) · date: 2026-12-31 · utsushi from CI run 52961200837 (`main`, 6d4adcc), as the installed service
Client: TigerVNC viewer 1.15 on Linux (arm64), started by a script of the Implementer (an AI coding assistant), through the tunnel of AWS

A listener with `security = "x509plain"` ([ADR-022](../../../decisions.md)) on `127.0.0.1:5904`, next to the four others. The certificate was made on the server for `localhost` (ECDSA P-256) and given to the viewer as `X509CA`. Times are UTC, from the log of utsushi.

| Login | Time | Seen |
|---|---|---|
| Right user name and password | 12:45:14 | TLS 1.3, `Authentication success!`, [the lock screen](pictures/x509plain.png) |
| Last letter of the password in the wrong case | 12:45:24 | `authentication failed`, in the viewer and in the log |
| Only the first 8 bytes of the password | 12:45:33 | The same |
| Wrong user name (`Operator`) | 12:45:43 | The same |
| Viewer that allows only VNC Authentication | 12:45:55 | `No matching security types`: the server offers only VeNCrypt with X509Plain |
| The listener `plain` with VNC Authentication | 12:45:57 (client) | `Authentication success!`, the same picture |

All as expected. **Not checked:** input and clipboard through X509Plain, a connection without the tunnel, and the delay after failed logins (the logins were too far apart; the tests in `crates/utsushi/tests/x509plain.rs` cover it).

When the viewer is closed, the log says `closed error=peer closed connection without sending TLS close_notify`. TigerVNC ends the connection without the end of TLS; nothing is wrong.

Afterwards the build, the configuration and the state of the machine (stopped) were set back to what they were.
