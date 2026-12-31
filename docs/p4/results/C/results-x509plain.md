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

All as expected. **Not checked here:** input and clipboard through X509Plain (the second test, below), a connection without the tunnel, and the delay after failed logins (the logins were too far apart; the tests in `crates/utsushi/tests/x509plain.rs` cover it).

When the viewer is closed, the log says `closed error=peer closed connection without sending TLS close_notify`. TigerVNC ends the connection without the end of TLS; nothing is wrong.

Afterwards the build, the configuration and the state of the machine (stopped) were set back to what they were.

## Second test: the Owner with TigerVNC on Windows

Date: 2026-12-31 · utsushi from CI run 53049295075 (22dec59), keyboard `us` · TigerVNC viewer 1.16.2 on Windows (as in P2, by the Owner), through the same tunnel · a new certificate for `localhost`, made in the same way. Times are UTC; the lines are at the end of [the log](utsushi-owner.log).

| # | Test | Time | Seen |
|---|---|---|---|
| 1 | Without `X509CA` | 23:01:20 | The viewer warns: "This certificate has been signed by an unknown authority". Its serial number and `pin-sha256` are those of the certificate made on the server. After **No**: `TLS handshake failed error=received fatal alert: UnknownCA`, before any login |
| 2 | With the certificate as `X509CA` | 23:05:41 | No warning; the login works |
| 3 | Input | 23:06:43 | Sign-in as `tester`, then `abc ABC 123 @&*():=+` in Notepad, all right |
| 4 | Clipboard, over the same connection | 23:07:31 to 23:08:23 | Two Japanese lines right in both directions (59 and 60 bytes); 2 MB skipped (1,514,961 bytes), the connection stays, and a short text arrives |

**All passed.**

**Found: the warning counts against the 30 s for TLS.** TigerVNC shows it *during* the TLS handshake, not after it as ADR-022 (point 7) assumes, and utsushi waits 30 s for TLS. The answer in test 1 came after 29 s. Another connection (23:03:48) ended with `TLS handshake timed out` after 30 s, with the warning left open; the Owner took a picture of it, among other things. A user who reads longer has to connect again. With the right certificate there is no warning. **The 30 s stay for now** (Owner, 2026-12-31).

Afterwards the listener, the certificate and its key were deleted, the configuration and the log level set back, and the machine stopped.
