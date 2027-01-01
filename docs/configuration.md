# Configuration file

For administrators of utsushi. The service reads the file named by `--config` when it starts. A mistake in the file stops the start; the message names the listener and the key, or the line if the file is not TOML. So do [access rights](#access-rights-of-the-files) that are too open.

The file is [TOML](https://toml.io/), in UTF-8. It has one `[[listener]]` block for each address that clients connect to:

```toml
[[listener]]
name          = "operate"
bind          = "127.0.0.1:5900"
password_file = 'C:\ProgramData\utsushi\operate.pw'
select        = ["rdp:user=alice", "console"]
```

This listener shows the RDP session of `alice` while she is signed in by RDP, and the console otherwise: the sign-in screen if nobody is signed in there.

**By default, VNC traffic is not encrypted**, keystrokes and passwords typed in the session included. Then listen on `127.0.0.1` or on a network that you trust, or use [`security = "x509plain"`](#encryption-x509plain).

## Access rights of the files

The service runs as SYSTEM. Whoever can change the configuration file, or a file that it names, decides what the service does; whoever can read a password file or a private key can log in, or pose as the server. So the service checks these files when it starts, and **does not start** if one is too open. The message in the log names the listener and the key, and the account by its SID.

| What | Rule |
|---|---|
| The configuration file | Others may read it, and not change it |
| A `password_file` or `private_key_file`, and the file of `--password-file` | Others may neither read nor change it |
| The folder of each of them | Others may list it, and not create, delete or replace anything in it |
| A `certificate_file` | Not checked: it is public |
| The log file | Only a warning in the log if others can read or change it |

"Others" is everybody but SYSTEM (`S-1-5-18`), the group Administrators (`S-1-5-32-544`) and TrustedInstaller, which is Windows itself. The owner must be one of the three as well, since an owner can always change the rights. An administrator's own account does not count as the group: files made in a Command Prompt **as administrator** belong to the group.

A new folder under `C:\ProgramData` does not pass: every user may create files in it and read them. Restrict it before you put files in it, in a Command Prompt as administrator:

```
mkdir C:\ProgramData\utsushi
icacls C:\ProgramData\utsushi /inheritance:r /grant:r *S-1-5-32-544:(OI)(CI)F *S-1-5-18:(OI)(CI)F
```

If the message names an owner, also `icacls C:\ProgramData\utsushi /setowner *S-1-5-32-544 /T`.

Only the folder that holds a file is checked, not the folders above it. A link is followed.

## Keys of a listener

| Key | Value | Default |
|---|---|---|
| `name` | The name that clients see. No two listeners share one | required |
| `bind` | Address and port | required |
| `security` | How clients log in. `"vnc"`: VNC Authentication, with a password and no encryption. `"x509plain"`: TLS with a certificate, a user name and a password, [see below](#encryption-x509plain) | `"vnc"` |
| `password_file` | File with the password, in its first line. With `"vnc"`, only the first 8 bytes count; with `"x509plain"`, all of them, at most 1024 | required |
| `username` | The user name that clients must give, at most 1024 bytes. Not a Windows account | required with `"x509plain"`, else not allowed |
| `certificate_file` | The certificate of the server, in PEM form, followed by those that lead to its CA | required with `"x509plain"`, else not allowed |
| `private_key_file` | The private key of the certificate, in PEM form, not encrypted | required with `"x509plain"`, else not allowed |
| `select` | Which session to show: a list, and the first entry that matches counts. `console`, `rdp:active`, `rdp:signin`, `rdp:user=<name>`, `rdp:user=<domain>\<name>`, `session=<id>` ([meaning](design.md#61-select)). `rdp:active` and `rdp:signin` need the next two keys | `["console"]` |
| `trust_all_rdp_users` | `true`: you trust every user who can sign in by RDP. Required with `rdp:active`, not allowed without it; [see below](#selectors-that-follow-whoever-connects) | `false` |
| `trust_all_rdp_clients` | `true`: you trust everyone who can connect by RDP, without an account too. Required with `rdp:signin`, not allowed without it; [see below](#selectors-that-follow-whoever-connects) | `false` |
| `rebind` | `"follow"`: clients move to another session when `select` gives another one. `"on_connect"`: they stay until the last one leaves | `"follow"` |
| `monitor` | `"all"`, `"primary"`, or the number of a monitor, from 0 | `"all"` |
| `scale` | 1 to 16: clients see 1/N of the width and height, [see below](#an-overview-scale-and-update). Above 1 only with `view_only = true` | 1 |
| `update` | When the picture changes: `{ mode = "on_change" }`, or `{ mode = "interval", ms = N }`, at most once in N milliseconds, 100 to 60000 | `{ mode = "on_change" }` |
| `max_clients` | Clients at once that have logged in, at least 1. Connections that have not logged in yet do not count, [see below](#connections-that-have-not-logged-in) | 8 |
| `trusted_sources` | List of IP addresses whose failed logins are never delayed, and that have no limit of their own for connections that have not logged in. For a gateway such as guacd | `[]` |
| `view_only` | `true`: clients only watch. They send no input and have no clipboard, and the pointer is part of the picture | `false` |
| `input` | Who may operate: `"shared"`, everyone; `"exclusive"`, the client that operated last; `"first"`, the one that has been connected longest | `"shared"` |
| `shared_flag` | What happens if a client asks for exclusive access: `"always_shared"`, nothing; `"honor"`, the other clients of the listener are closed; `"refuse_exclusive"`, it is refused while others are connected | `"always_shared"` |
| `keyboard` | Only `"auto"`: the keyboard layout is that of the window in front | `"auto"` |
| `keysym_overrides` | Keys to replace, see below | none |
| `keysym_toggle_debounce_ms` | For entries with `repeat = false`, see below. 0 or more | 50 |

## An overview: `scale` and `update`

A small picture that changes once a second, for a wall of screens or a page with many of them:

```toml
[[listener]]
name          = "overview"
bind          = "127.0.0.1:5910"
password_file = 'C:\ProgramData\utsushi\overview.pw'
scale         = 3
update        = { mode = "interval", ms = 1000 }
view_only     = true
```

- Each pixel is the mean of the N×N pixels that it stands for. If the size cannot be divided by N, it is rounded up.
- With an interval, all changes come together when it has passed. After a quiet time a change is shown at once, and so are the first picture and a new size.
- Listeners with the same `monitor`, `scale`, `update` and pointer share the work of making the picture, if they show the same session.
- **The pointer** is in the picture for clients that only watch, and for those that cannot draw it themselves. It is made smaller with the picture.

## Encryption: `x509plain`

```toml
[[listener]]
name             = "remote"
bind             = "0.0.0.0:5901"
security         = "x509plain"
username         = "operator"
password_file    = 'C:\ProgramData\utsushi\remote.pw'
certificate_file = 'C:\ProgramData\utsushi\server.pem'
private_key_file = 'C:\ProgramData\utsushi\server.key'
```

The client must support the VeNCrypt security type `X509Plain`:

| Client | `x509plain` |
|---|---|
| TigerVNC viewer | Works (tested with 1.15 on Linux and 1.16.2 on Windows) |
| Guacamole | **Does not work**: guacd refuses to give the certificate settings that its VNC library asks for (by its source) |
| noVNC | **Does not work**: it knows no VeNCrypt type with TLS (by its source) |

For Guacamole and noVNC, use another listener with `"vnc"`, on an address that only the gateway reaches. One listener never offers both: an attacker on the network could lead a client to the weaker one.

- **The client must check the certificate**, or it may give the password to someone else. The name or address that the client connects to must be in the certificate as a subject alternative name. If the certificate is not from a CA that the client knows, give the client the certificate itself or that of your CA (TigerVNC: `X509CA`), instead of accepting a warning.
- Only SYSTEM and Administrators may be able to read the private key and the password file: see [access rights of the files](#access-rights-of-the-files).
- The files are read when the service starts. After you renew the certificate, restart the service.
- TLS 1.2 and 1.3 are accepted.

## Pictures through Guacamole

utsushi sends photos and video as JPEG inside Tight, if the client lists Tight and a JPEG quality. TigerVNC and noVNC do. Guacamole does so only if its connection has this parameter:

```
encodings = tight zrle copyrect raw
```

Without it Guacamole gets ZRLE, which has no loss and is much larger for video. Guacamole's parameters `compress-level` and `quality-level` have no effect.

## Selectors that follow whoever connects

`rdp:user=<name>` shows the session of one user. Prefer it: nobody else can change what the clients of the listener see and operate.

`rdp:active` and `rdp:signin` show the RDP session that connected last, whoever opened it. **Whoever can open such a session takes the clients of the listener with them**: the clients then see that session, their keystrokes and their clipboard text go there, and a password typed next goes to it. Both were done on a test machine (Windows Server 2025, 2027-01-01). So the service does not start with one of them unless the listener declares whom you trust; with the declaration it starts and writes a warning to the log.

| Selector | Key | You declare that you trust | Safe if |
|---|---|---|---|
| `rdp:active` | `trust_all_rdp_users = true` | every user who can sign in by RDP: the members of Remote Desktop Users, and the administrators | all of them are people who may see and operate whatever the clients of the listener do. For instance: a machine with one user, or one whose users are all its administrators |
| `rdp:signin` | `trust_all_rdp_clients = true` | everyone who can connect to the RDP port (3389), **without an account too** | only trusted machines reach the RDP port (a firewall, a VPN), **and** Network Level Authentication is on |

```toml
[[listener]]
name                  = "anyone"
bind                  = "127.0.0.1:5901"
password_file         = 'C:\ProgramData\utsushi\operate.pw'
select                = ["rdp:active", "rdp:signin", "console"]
trust_all_rdp_users   = true
trust_all_rdp_clients = true
```

- **Without Network Level Authentication, `rdp:signin` gives a session to anyone.** An RDP client without credentials got a sign-in screen; 3 s later the clients of the listener saw it; the operator signed in there; the session of that user was then on the screen of the RDP client. With Network Level Authentication on, the two attempts that were made got no session (no credentials; an account without the right to sign in by RDP). Other ways were not tried, so do not rely on it alone.
- utsushi does not read whether Network Level Authentication is on: the setting can change after the start, and it is not known to be enough.
- The keys are for each listener, and one does not stand for the other.

## Connections that have not logged in

Somebody who can reach a listener can open connections without the password. So that they keep nobody out:

- Such connections never take one of the `max_clients` places. Each listener has 64 places for them.
- One address has 8 of these at most; one more closes its oldest. All of `127.0.0.0/8` counts as one address, and so does an IPv6 `/64`. Addresses in `trusted_sources` have no such limit.
- If all 64 are taken, a new connection closes the oldest one that has not logged in.
- After a failed login, the next one from the same address waits: 1 s, 2 s, 4 s and so on, up to 30 s. Here too `127.0.0.0/8` and an IPv6 `/64` count as one address, and those in `trusted_sources` never wait. Many different addresses could still try one password each. So once addresses that have never logged in have failed more than 10 times in 10 minutes, such addresses are let in one for each 30 s, all of them together; an address that has logged in before does not wait for them. **While that lasts, somebody who connects from a new address may wait long, or not get in.** The service forgets who has logged in when it restarts. Use a password of 8 random bytes or more with `"vnc"`, and a longer one with `"x509plain"`.
- A client has 30 s in all to send its protocol version (with `x509plain`: to choose the security type, and 30 s more for TLS), and then 2 minutes in all to log in. The delay after failed logins is not counted.
- With `x509plain`, one address starts 30 connections in 10 s at most; further ones are closed at once.

A gateway that opens many connections at once from one address, such as guacd, belongs in `trusted_sources`.

## The log

The service writes to the file of `--log`, for example `utsushi.log`.

- **Two files.** `utsushi.log` has everything. `utsushi.login.log` next to it has, once more, only who logged in and who failed to: connections that never log in cannot push these lines out.
- **Both are bounded.** A file that has reached its limit (16 MiB; 4 MiB for the logins) becomes `utsushi.log.old`, in place of the one before, and a new one is begun. So the two take 40 MiB at most. If the file cannot be renamed, the service goes on writing to it.
- **A connection that does not log in gets no line of its own.** Every 10 s, each listener writes one line with how many there were: refused at once, closed for a newer one, ended in the handshake. To see each of them, with its address, set the environment variable `UTSUSHI_LOG=debug` for the service.
- **What was sent** is one line as well, every 10 s for each listener that sent something: `updates sent`, with the number of updates, the bytes, and the longest time that encoding one update took (`longest_encoding_us`, in microseconds).
- A login has one line, `authenticated`, with the address and the protocol version of the client; a failed one has `authentication failed`.

## Clipboard

Text goes both ways between a session and its clients: at most 1 MiB, and nothing but text.

- Clients with the Extended Clipboard extension (such as TigerVNC, noVNC, and Guacamole from 1.6.2 on) get any text. The others get Latin-1 only, with `?` for every other character.
- A client's text is taken only while that client may operate the session (`view_only`, `input`).
- Every client of the session that is not `view_only` gets what is copied in it. **Without `x509plain`, the traffic is not encrypted.** A text that a program marks as not to be monitored, or as not to be kept in the clipboard history, is not sent. Most password managers set such a mark; **Microsoft Edge does not** when a password is copied from its settings (version 158). **A program that sets none cannot be recognised**: where this matters, use `view_only` for the listener, or do not copy passwords in the session.
- After a client has moved to another session, it gets only what is copied there from then on.

## Ctrl+Alt+Del

A client sends Ctrl+Alt+Del as these three keys. Windows accepts it from a service only by a policy: *Computer Configuration → Administrative Templates → Windows Components → Windows Logon Options → Disable or enable software Secure Attention Sequence*, set to **Services and Ease of Access applications** (the value `SoftwareSASGeneration` = 3). utsushi does not change it, and warns in the log at start if it is set to anything else, or if User Account Control is off.

It does not work in a Remote Desktop session where nobody is signed in.

## Keyboard

A client sends either the key that was pressed (a scan code, as TigerVNC and noVNC do) or what is printed on it (a *keysym*, as Guacamole does). utsushi looks for the key in this order:

1. an entry of `keysym_overrides`;
2. the scan code, if the client sent one;
3. a named key from the list below;
4. a character. It is typed with the key that the current layout has for it, so that an IME in the session can be used, or else sent as the character itself.

If none applies, the key is dropped.

### Named keys

These work without an entry, by their X11 names:

| Group | Keysyms |
|---|---|
| Editing | `BackSpace`, `Tab`, `Return`, `Escape`, `Insert`, `Delete` |
| Moving | `Home`, `End`, `Prior` (Page Up), `Next` (Page Down), `Left`, `Up`, `Right`, `Down` |
| Function keys | `F1` to `F12` |
| Modifiers | `Shift_L`, `Shift_R`, `Control_L`, `Control_R`, `Alt_L`, `Alt_R`; `Super_L`, `Super_R`, `Meta_L`, `Meta_R` (the Windows keys) |
| Locks | `Caps_Lock`, `Num_Lock`, `Scroll_Lock` |
| Keypad | `KP_0` to `KP_9`, `KP_Add`, `KP_Subtract`, `KP_Multiply`, `KP_Divide`, `KP_Decimal`, `KP_Separator`, `KP_Enter`, `KP_Home`, `KP_End`, `KP_Prior`, `KP_Next`, `KP_Left`, `KP_Up`, `KP_Right`, `KP_Down`, `KP_Begin`, `KP_Insert`, `KP_Delete` |
| Others | `Pause`, `Print`, `Menu` |

**Keys that belong to one language are not in the list.** They work with a client that sends scan codes, if Windows has a keyboard with that key, or by an entry of `keysym_overrides`.

### `keysym_overrides`

The left side is a keysym, by its X11 name (as in [keysymdef.h](https://gitlab.freedesktop.org/xorg/proto/xorgproto/-/blob/master/include/X11/keysymdef.h), without `XK_`) or by its number in hexadecimal, such as `0xff23`. The right side is the key that Windows gets:

| Written as | Means |
|---|---|
| `"VK_CONVERT"` | The [virtual key](https://learn.microsoft.com/en-us/windows/win32/inputdev/virtual-key-codes) with that name |
| `0xF2` | The virtual key with that number, 1 to 254 |
| `{ scancode = 0x29 }`, `{ scancode = 0xE05D }` | A scan code of set 1; `0xE0` in front for an extended key |
| `{ key = "VK_KANJI", repeat = false }` | The same, for a key that switches something on and off; also with `scancode` |

- An entry also applies to clients that send a scan code.
- A keysym may have only one entry.
- **`repeat = false`**: Guacamole may repeat a key that was pressed once, or is held, as if it were pressed again and again. With `repeat = false`, a press does not count while the key is down, or less than `keysym_toggle_debounce_ms` after its last release. With 0, only the first of the two rules is left.

### Sample for Japanese

These entries make the keys of a Japanese keyboard work with a client that sends keysyms, also if Windows has a US keyboard. Put them below the other keys of the listener:

```toml
[listener.keysym_overrides]
Zenkaku_Hankaku   = { key = "VK_KANJI", repeat = false }
Muhenkan          = "VK_NONCONVERT"
0xff23            = "VK_CONVERT"    # Henkan
Hiragana_Katakana = 0xF2            # Hiragana key
0xff25            = 0xF2            # the Hiragana key as Guacamole sends it
```

If the client's own IME is on, a browser may keep these keys to itself, and nothing arrives at utsushi.
