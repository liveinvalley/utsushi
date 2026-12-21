# Keysyms and scancodes sent by the clients (P1 stage 6)

Measured on platform B, 2026-12-21, with `utsushi-solo --log-keys`. The key log was deleted after this summary.

- **Server:** Windows 11 Pro 26H2 arm64, keyboard layout Japanese (106/109 keys).
- **Client device:** Windows 11 Pro 26H2, JIS keyboard, Edge 158.0.4370.61.
- **Clients:** TigerVNC viewer 1.16.2; noVNC 1.7.0; Guacamole 1.6.0 (guacd 1.6.0).

## Paths

- **TigerVNC and noVNC** sent every key as a QEMU Extended Key Event. The (keysym, scancode) pairs of the two are identical for every key they both sent.
- **Guacamole** sent keysyms only, although guacd lists the Extended Key Event encoding.

## Japanese keys, Extended Key Event clients (TigerVNC, noVNC)

| Key | keysym | scancode | Note |
|---|---|---|---|
| Hankaku/Zenkaku | 0xff2a Zenkaku_Hankaku | 0x29 | down and up in the same millisecond |
| Henkan | 0xff23 Henkan_Mode | 0x79 | |
| Muhenkan | 0xff22 Muhenkan | 0x7b | |
| Katakana/Hiragana | 0xff25 Hiragana | 0x70 | down and up in the same millisecond |
| Eisu (Caps Lock key) | 0xff30 Eisu_toggle | 0x3a | down and up in the same millisecond |
| Shift+Yen | 0x7c bar | 0x7d | |
| Ro | 0x5c backslash | 0x73 | |
| Shift+Ro | 0x5f underscore | 0x73 | |

The server uses the scancode on this path, so all of these reach Windows as the physical keys.

## Guacamole, JIS keyboard, client input Japanese with the IME off

The keys were pressed in the fixed order of the procedure (section 7, 38 keys). Shift came as `Shift_L` 0xffe1 down before and up after each shifted key.

| # | Key | keysym | Note |
|---|---|---|---|
| 1–5 | Hankaku/Zenkaku, Henkan, Muhenkan, Katakana/Hiragana, Eisu | 0xff25 Hiragana, once | See below the table |
| 6 | Yen | 0x5c backslash | |
| 7 | Ro | 0x5c backslash | the same as Yen |
| 8–16 | Shift+1 … Shift+9 | 0x21 … 0x29 (`!"#$%&'()`) | |
| 17 | Shift+`-` | 0x3d `=` | |
| 18 | Shift+`^` | 0x7e `~` | |
| 19 | Shift+Yen | 0x7c `\|` | |
| 20–29 | `- ^ @ [ ; : ] , . /` | 0x2d 0x5e 0x40 0x5b 0x3b 0x3a 0x5d 0x2c 0x2e 0x2f | |
| 30 | Shift+`@` | 0x60 `` ` `` | |
| 31 | Shift+`[` | 0x7b `{` | |
| 32 | Shift+`;` | 0x2b `+` | |
| 33 | Shift+`:` | 0x2a `*` | |
| 34 | Shift+`]` | — | no event in the log (`}` did arrive in check 4) |
| 35–37 | Shift+`,` `.` `/` | 0x3c 0x3e 0x3f | |
| 38 | Shift+Ro | 0x5f `_` | |

Keys 1 to 5:

- These five keys produced one keysym, 0xff25 Hiragana. The log does not show which of the five keys it came from.
- Guacamole then repeated it as down/up pairs every 50 ms for 47 s (927 pairs), until the next key.
- The server dropped every one (`keysym not mapped`).
- The Owner saw no effect from any of the five keys.

## Guacamole, JIS keyboard with the client input switched to English (US)

There was no US keyboard. Switching the input with Win+Space made Guacamole send `Meta_L` 0xffe7, which the server dropped. Then the 32 characters, in the order of the procedure:

- **28 of them** arrived as the keysym of the character aimed at: `` ` - = [ ] \ ; ' , . / ~ ! @ # $ % ^ & * ( ) _ + { } | : < > ?`.
  - `` ` `` and `~` came from the Hankaku/Zenkaku position.
  - `[` came from `@`, and so on.
- **Item 29 (`"`, Shift+`:`)** has no event in the log.
- **Between items 26 and 27** there is one extra Shift press, which the Owner noted as a mistake.

## For the mapping (stage 7)

- **The keysym path has no entry for the Japanese function keysyms** (0xff21 to 0xff30). So from Guacamole they are dropped, and the IME cannot be switched.
- **Guacamole's repeats.** If those keysyms are mapped, the mapping must cope with Guacamole repeating a key whose key-up the browser never delivered.
- **Meta_L/Meta_R** (0xffe7/0xffe8) are what Guacamole sends for the Windows key from Edge. The server maps only Super_L/Super_R.
- **Yen and Ro** are both 0x5c from Guacamole, so on the keysym path the server cannot tell them apart.
