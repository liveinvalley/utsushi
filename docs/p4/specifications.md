# P4 specifications

Version 1.3 (2026-12-31). Changed in 1.3, after check 8 of stage 6: a client that sends no *caps* gets a text at once, no longer a *notify* (§1.1 point 8, §6; `unasked` and `offer`). Changed in 1.2, with stage 4: `Running::request` and `step` are given the time, and `turn` joins them to the supervisor (§5); the service, not the helper, knows whose text it is (§6, §8); a second mark for texts that are not sent, and the level of the helper (§8, ADR-021); the question of §2.5 is answered. Version 1.1 (2026-12-29). Version 1.0 was approved by the Owner on 2026-12-29 with pull request #76. Changed in 1.1, by decision of the Owner after stage 3: a slot keeps its notes (§3.2, `notes_kept`), what counts as a key for a character (§2.5), and a form recorded for later (§2.7).

This document maps each property of the [P4 instruction](../instructions/p4.md) §4 to its formal text and says how the text expresses the words. It also gives the mapping of keys (§2), what is noted for the next helper (§3), the right to operate (§4), Ctrl+Alt+Del (§5), the clipboard (§6), the messages (§7) and the threads (§8). The formal text is in the code; where this document and the code differ, the code is what gets approved.

"Measured" refers to [keyboard-tests.md](keyboard-tests.md).

## 1. What is fixed by approval

As in the [P3 specifications](../p3/specifications.md) §1: public types and signatures, `requires` and `ensures`, every `open spec fn`, the statements of lemmas, the constants, and every method of a trait. Not fixed: bodies, proofs, private fields, `closed spec fn` bodies.

The new text stands beside the code of today, which stays in use until the stage named here replaces it:

| Module | Holds | Bodies and proofs in |
|---|---|---|
| `utsushi-rfb/src/keys.rs` | K-1, K-2, K-4: the service's half of the mapping | Stage 2 |
| `utsushi-os/src/helper/typing.rs` | K-1, K-3: the helper's half. Only definitions and two lemmas, which are proved | Stage 2 (the code that follows them) |
| `utsushi-ipc/src/input.rs` | The new messages, texts in parts | Stage 3 |
| `utsushi-os/src/holding.rs` | What a connection holds, for both sides | Definitions only |
| `utsushi-os/src/helper/noted.rs` | R-1, H-1, Z-1: the injector | Stage 3 |
| `utsushi-os/src/service/desk.rs` | K-2, R-1 to R-3, Z-1, Z-2: the arbiter and `PipeSink` | Stage 3 |
| `utsushi-os/src/service/notes.rs` | Z-1, L-3: the section of notes | Stage 3 (a trait and definitions only) |
| `utsushi-rfb/src/clipboard.rs` | P-1 to P-6, X-1, X-2 | Stage 3 |
| `utsushi-os/src/service/clips.rs` | T-2 | Stage 4 |
| `utsushi-os/src/service/sas.rs` | T-1 | Stage 4 |

Since stage 4 every module is proved; no crate has `proofs-pending-modules`.

### 1.1 Beyond the earlier decisions

The decisions of 2026-12-29 are carried out as decided. The formal text needed answers beyond them. **These were approved with this document:**

| # | Point | Where |
|---|---|---|
| 1 | More named keys than today: the keypad, Pause, Print, Menu, Num Lock, Scroll Lock, `Meta_L`, `Meta_R` | §2.2 |
| 2 | With `repeat = false`, a press while the key is still down is dropped too, not only one soon after a release | §2.4 |
| 3 | Caps Lock, Num Lock and Scroll Lock are not debounced unless an entry with `repeat = false` says so. ADR-009 debounced them always. | §2.4 |
| 4 | While no helper takes messages, nobody holds anything. So Ctrl+Alt+Del cannot be asked for in that time | §4.2 |
| 5 | With `first`, an older connection that moves to the session takes the right from a younger one | §4.1 |
| 6 | Delete that was held before Ctrl and Alt does not ask for Ctrl+Alt+Del | §5 |
| 7 | The limits of the clipboard: 64 MiB for skipping, parts of 64 KiB, 16 KiB for a step of the unpacking | §6 |
| 8 | A client that sent no *caps* gets the text at once, up to the 20 MiB that the specification of the extension names. Until 1.2 it got a *notify*, which libvncclient, and so Guacamole, ignores | §6 |
| 9 | The arbiter is in `utsushi-os`, not in `utsushi-session` as design §4 has it, since it shares its definitions with the helper. `utsushi-rfb` depends on `utsushi-ipc` for the type of a key. | §4 |

## 2. The mapping of keys

### 2.1 The parts

```
 client ── keysym, scan code ──▶ KeyPath (service)  ──▶ Desk (service) ──▶ pipe ──▶ Noted (helper) ──▶ SendInput
                                 overrides, named keys,  right to operate,           layout, state of
                                 repeats                 Ctrl+Alt+Del, held          the keyboard, notes
```

A `KeyCode` is what goes from one part to the next: a scan code, a virtual key, or a character. The first two are fixed; only a character needs the layout.

### 2.2 In the service (`keys.rs`)

`mapped` gives the order. The first that applies decides:

1. an entry of the listener's `keysym_overrides`, **also for a client that sends a scan code**;
2. the scan code of the client;
3. the named keys (`named`);
4. the character of the keysym: Latin-1, or 0x01000000 plus the code point;
5. nothing: the event is dropped, and the log says only that a key had no mapping.

**The named keys hold nothing that belongs to a language**: Backspace, Tab, Return, Escape, Pause, Print, Insert, Delete, Home, End, Page Up, Page Down, the arrows, Menu, F1 to F12, the keypad, the three locks, and Shift, Control, Alt, Super and Meta on both sides. The configuration's documentation lists them. A Japanese key arrives by the scan code of a client that sends one, or by an entry of the table; the keysyms 0xff21 to 0xff30 have no entry of their own any more. `ISO_Level3_Shift` (0xfe03) has none either: which key it means depends on the layout.

**The modifiers go as virtual keys, whichever way they came** (`keycode`). So left Shift by scan code (TigerVNC) and by keysym (Guacamole) is one key, and the release of one client does not lift that of another.

### 2.3 `keysym_overrides`

A table of the listener. The left side is a keysym by its X11 name or its number, the right side a key:

| Written as | Means |
|---|---|
| `"VK_CONVERT"` | The virtual key with that name in the Windows documentation |
| `0xF2` | The virtual key with that number, 1 to 254 |
| `{ scancode = 0x29 }`, `{ scancode = 0xE05B }` | A scan code of set 1, with the prefix 0xE0 if it has one |
| `{ key = "VK_KANJI", repeat = false }` | The same, for a key that switches something (§2.4); also with `scancode` |

An unknown name, a number out of range, or a keysym that comes twice, by name and by number, stops the service at start (`table_ok`).

**Nothing for a language is built in.** The documentation carries this sample for Japanese:

```toml
[listener.keysym_overrides]
Zenkaku_Hankaku   = { key = "VK_KANJI", repeat = false }
Muhenkan          = "VK_NONCONVERT"
0xff23            = "VK_CONVERT"    # Henkan
Hiragana_Katakana = 0xF2            # Hiragana key
0xff25            = 0xF2            # the Hiragana key as Guacamole sends it
```

These virtual keys did the same on a server with a Japanese and one with a US keyboard (measured). The scan code 0x29 did not.

### 2.4 Repeats (K-4)

`repeated`: a press counts as a repeat if its entry says `repeat = false` and

- the key is still down, or
- its last release arrived less than `keysym_toggle_debounce_ms` ago, whether or not the press before it was dropped.

The interval is **50 ms** by default instead of 200; 0 leaves only the first rule. Guacamole's own repeats have at most 0.64 ms between a release and the next press, and a fast double press by hand has 113 ms or more (measured), so 50 ms lies between the two.

All other keys repeat as they arrive. A repeated press goes as the key was first pressed.

### 2.5 In the helper (`typing.rs`)

Before each new press the helper reads (`NotedOs::read`):

| What | Call | Note |
|---|---|---|
| The layout | `GetForegroundWindow`, `GetWindowThreadProcessId`, `GetKeyboardLayout` | As today. `None` on the desktop `Winlogon`, or if there is no window |
| The key for a character | `VkKeyScanExW` | With the state of Shift, Ctrl and Alt that it needs. If the layout has the character only with another state, such as Kana lock, that counts as no key: a shortcut made from it would be another one |
| **What that key types now** | `ToUnicodeEx` with the state just read and the flag that leaves the keyboard state of Windows as it is | The answers matched what Notepad got for five layouts, in all states of Shift, AltGr and Caps Lock (measured) |
| The state of Shift, Ctrl, Alt and Win | `GetAsyncKeyState` | **Asked of Windows**, not taken from what utsushi pressed: at a lock and at a UAC prompt Windows lets go of a held Shift itself (measured) |
| Caps Lock, Kana lock | `GetKeyState` | Followed other processes in a long-lived thread of LocalSystem (measured for Caps Lock) |
| Swapped mouse buttons | `GetSystemMetrics(SM_SWAPBUTTON)` | |

**So there is no table that could become old**, and no fixed table for a layout: `keyboard` keeps the one value `auto`. Kana lock and dead keys need no rule of their own; the answer of `ToUnicodeEx` covers them.

`choice` decides for a character, in this order:

| Case | Goes as |
|---|---|
| No layout can be read | Unicode |
| The key types exactly this character now, and no modifier makes it a shortcut (Ctrl and Alt together, without Win, count as AltGr) | The key |
| Ctrl, Alt or Win is held | A shortcut: the key, if its state of Shift is right or the character is a letter whose two cases sit on that key. With another state of Shift it is **dropped**, since it would be another shortcut. `a` to `z` that the layout lacks go as `VK_A` to `VK_Z`. |
| All else | Unicode |

A character outside the basic plane goes as its two surrogates.

**The state that is read right after a `SendInput` shows what that call pressed** (measured in stage 4, on both CI runners: 1000 changes of Shift and 100 of Caps Lock, none seen late). So a fast Shift and letter does not go as Unicode for that reason. The test stays in CI (`keyboard.rs`).

### 2.6 Swapped buttons

`SendInput` swaps the buttons when the user has swapped them (measured, both ways). `button_item` swaps them back, so a left click of the client is a left click. A button is released as it was pressed, even if the setting changed meanwhile.

### 2.7 Characters while Ctrl and Alt are held: recorded, not built

A character that arrives while Ctrl and Alt are held may be meant as text (the client typed it with AltGr) or as a shortcut. **Nothing in the event tells which.** `choice` takes it as text if the layout has it on AltGr, and as a shortcut otherwise.

So with a client that sends no scan codes and leaves Ctrl and Alt down:

| Server | Arrives | Result |
|---|---|---|
| US | `@`, `{` (they need Shift there) | Nothing |
| US | `[`, `\` | A shortcut, no text |
| German | `q` | `@`, as Ctrl+Alt+Q gives on a real German keyboard |
| German | `<` | `\|` |

**No client that needs another rule is known.** Guacamole, at the commit of ADR-020, lets go of Ctrl and Alt itself before it sends a printable character other than `A` to `Z` and `a` to `z` (`release_simulated_altgr` in `Keyboard.js`). So such a letter from it is a shortcut. TigerVNC sends scan codes, and noVNC does where the server takes them, as utsushi does.

If one turns up, the administrator says which characters are text, as a form of `keysym_overrides`:

```toml
[listener.keysym_overrides]
at        = { text_with = ["Control", "Alt"] }
braceleft = { text_with = ["Control", "Alt"] }
```

It means: while these modifiers are held, this character goes as Unicode. Without an entry nothing changes. **The configuration file does not accept this form today.**

Before it is built: a test on Windows whether programs take Unicode as text while Ctrl and Alt are down. If they do not, the form does not help. It would change `Override`, `KeyCode`, `choice` and the message `Key`, so the version of the codec too.

*Rejected:* to send Unicode whenever the key types another character with AltGr. That breaks Ctrl+Alt+Q, E and M on a German server, and does nothing for a US one.

## 3. What a dead helper leaves down

### 3.1 The comparison

| | E, today | F | **G, chosen** |
|---|---|---|---|
| In short | The service tells the next helper what it had sent | The helper counts the messages it carried out, in memory that outlives it | The helper writes each item into such memory before it presses it, and takes it out after the release |
| A helper that hung | Released are keys that were never pressed | Right | Right |
| A press that Windows refused | Released all the same | Released all the same | Right |
| The layout changed after the press | **The wrong key is released.** Since P4 that would concern every character | The wrong key | Right: the item itself is noted |
| A swapped button, a dropped shortcut | Wrong | Wrong | Right |
| A death between the note and the press | – | One message counted or not | One release without a press |
| Messages | `ReleaseAll` | `ReleaseAll` | None |
| Cost | None | A section, a fifth inherited handle | The same |

Why G: the service no longer knows which key Windows got, since the helper chooses it. Only the helper can say it.

**Its price** is the death between the note and the press. If the helper dies in the microseconds between the note and the press, the next one releases something that is not down. For a key that is harmless; for the right button it opens a context menu (F16). The other order would leave a key down, which is worse.

### 3.2 The section

- One for each slot of the supervisor, made before its first helper: from the paging file, without a name, 1024 places. Its first contents are zero, which names nothing.
- **The next helper of the slot gets the same section** (`z1_same_notes`), and only after the last one has exited (L-5). So no two write into it.
- **The slot keeps it from turn to turn** (`notes_kept` in `slots_kept`), whatever becomes of its helpers and also after a start that failed. Only two things end it earlier: the session signs out, or Windows refuses to change its inheritance, where L-3 goes first (`World::stuck`).
- It ends with the slot. A new session with an old id gets a new one.
- **L-3** now names five handles (`create_suspended`). L-4, L-5 and L-8 stay as they are.
- A place is written in one aligned store. If all are taken, the press is dropped and counts as refused. At most 256 keys of two items each and three buttons can be held by a connection, so this needs several clients that hold everything.

### 3.3 The text

- `NotedOs::send` may press only what is noted. `unnote` may take out only what is not down. `z1_the_notes_name_what_is_down` (proved) concludes from the first that a call of `send` leaves everything that is down named. So the notes are complete **at every moment**, not only between two messages, and the helper may die anywhere.
- `Noted::new` owes a release for each item noted. The helper calls `retry` before it takes its first message.
- `noted_ok` says, between two events: an item is down exactly while a connection holds it or its release is owed; and exactly these are noted.
- `carried_out` says what one message does. Released are only items that were owed or that this connection held; pressed are only items that it holds afterwards. **So no modifier is pressed or released for a character** (K-3).
- `r1_nothing_is_left` (proved): when nobody holds anything and nothing is owed, nothing is down.

### 3.4 At a desktop switch

Nothing is released for the switch itself; owed releases are tried again. Windows lets go of held keys on its own (measured), and a later release of such a key is harmless. Design §12.2 said that everything is released; it is corrected.

## 4. The right to operate (`desk.rs`)

One `Desk` for each entry of the registry. It knows who is bound to the session, who operated last, what each connection holds, and what was queued to the helper of now. It takes the place of `PipeSink` and `Record`.

### 4.1 The policies (R-2)

`may_operate`, for a connection that is bound here and not `view_only`:

| `input` | May operate |
|---|---|
| `shared` | Always |
| `exclusive` | The one that operated last; any other once that one was silent for 2 s, or for 10 s if it holds something. The first input of the other takes the right. |
| `first` | The one with the lowest id of its listener. Ids are given in the order of connecting and never again. So one that moves here from another session and has been connected longer takes the right. |

Listeners do not affect each other. Any input of a client counts, a movement of the pointer too.

`r2_at_most_one` (proved): with `exclusive` and `first`, never do two connections of a listener hold something.

**R-3.** Whoever loses the right lets go of everything first (`take_away`): the message `ConnectionClosed` goes before the first input of the new one.

### 4.2 What is sent

`key_plan`, `after_pointer`, `after_opened` and `after_release` give the messages of each call exactly.

- A release goes to the helper only if the key is held (R-1).
- `queued`: all messages of a call are queued, or the queue closed at one of them. Then the helper is being ended, as before.
- **While the queue is closed or there is no helper, nobody holds anything** (`held`). What a client goes on holding counts again from its next press. The other reading, to keep the last state, would let Ctrl and Alt seem held for ever, and a single Delete would ask for Ctrl+Alt+Del.
- **Z-2**: `StartCapture` is the last word to the helper exactly while a connection is bound. A new helper gets it in `attach`.

## 5. Ctrl+Alt+Del

**The request** (K-2, `key_plan`). A press of Delete or of Delete on the keypad, while Ctrl and the **left** Alt are held in the session, by whomever and by whichever path. It is judged after the overrides. The right Alt does not count: with AltGr, clients on Windows send Ctrl as well. The press is not sent and held by nobody, and neither are its repeats and its release. If Delete was down before, it stays an ordinary key.

**The way** (T-1, `sas.rs`), by the last reading that did not fail:

| The session | Way |
|---|---|
| Somebody is signed in | The process, with a token of this session's user |
| Nobody is, and it is the console | `SendSAS(FALSE)` by the service |
| Nobody is, and it is an RDP session; or not in the reading | None; logged |
| One runs there already | Dropped; logged |

- The process is created suspended, put into a job of its own, checked (T-3), then resumed. One that fails the check is ended without having run. It gets no handle. The five protections of ADR-016 are part of `create_sas`.
- `Running::step` ends it at the first step of the supervisor after 5 s, and tells the supervisor how long it may wait.
- **`turn` is one round of the supervisor thread**: a step of `Supervisor`, then one request or one exit, then `Running::step`. It is proved that it keeps what both need, and that nothing is started once the service stops. A request ends the wait of the supervisor early.
- **In the L-properties** it appears in L-3 only: nothing is inheritable while it is created. L-1 and L-2 are said for it anew in `SasOs` (`confine_sas`, `resume_sas`). The others speak of helpers and their sections; it is none and does not count for them. Its job ends it when the service ends.

## 6. The clipboard

**From a client** (`next_message`, `Stream`, `unpack_text`):

| Text | What happens |
|---|---|
| Up to 1 MiB, packed or plain | Taken |
| Up to 64 MiB | Skipped without being kept; logged with its length |
| More | The connection is closed |
| Packed, longer than 1 MiB once unpacked | The unpacking stops there; dropped and logged |
| Not valid zlib or UTF-8 | Dropped and logged |

- P-1 to P-5 are said again for the extended messages; no connection buffers more than `MAX_CLIENT_MESSAGE`. P-6 (`Stream::receive`) allows skipped bytes between the messages, and nothing else. It stops after a `SetEncodings`, since that decides how the next message is to be read.
- **X-1**: the trait `Unpack` stands for zlib. A step gives at most 16 KiB, and is asked for only while the text may still fit.
- **Each *provide* has a zlib stream of its own.** The specification says that the message consists of the header "followed by a Zlib stream". Stage 6 confirms it with real clients.

**To a client** (`Peer`, X-2):

| The client | Gets |
|---|---|
| Without the extension | `ServerCutText` in Latin-1, `?` for what is missing there |
| With it, and it has sent no *caps* | The text at once |
| With it, and its *caps* have *notify* | *notify*, then the text when it asks |
| With it, and its *caps* have no *notify* | The text at once, if it is within the size that the client gave |

- **A client without *caps*** is taken for one that knows every action and takes a text of up to 20 MiB unasked, as the specification says. libvncclient 0.9.15 is such a client: it sends no *caps*, ignores a *notify* and never asks (`rfbClientProcessExtServerCutText`). TigerVNC's server does the same. A client that sends its *caps* later can get a text unasked before they arrive; the specification allows it.
- The server sends its *caps* after each `SetEncodings` that lists the encoding, with the size 0.
- After a move the client may no longer ask for the text of the old session (`moved`).

**In the session** (T-2, `clips.rs`): a text goes only to connections that are bound here, not `view_only`, and only if it came after they were bound; not back to the one it came from. It is asked at each sending (`text_for`). From a client it is taken only while `Desk::may_operate` holds.

- The text of a client passes the service, so the service knows whose it is. It gives it to the helper, and to the other clients at once. The helper reports only what other programs put on the clipboard.
- If the clipboard gets something that is no text, too long or not to be monitored, the helper sends an empty text. The last text is then no longer given out.

**On the pipe**: UTF-8 with LF, at most 1 MiB, in parts of at most 64 KiB (`Part`). Only the newest text waits in each direction, outside the queue of the input. After each part the writer looks for input first. So an input waits for one part at most, and a text cannot fill the queue. `Assembler` puts the parts together; a part of a newer text drops the older one.

## 7. Messages

**Codec version 4.** `InputMessage` replaces the input messages of version 3; the rest stays.

| Type | Direction | Message | Changed |
|---|---|---|---|
| 3, 4 | to the helper | `StartCapture`, `StopCapture` | No |
| 6 | to the helper | `Key`: connection, `KeyCode`, pressed or not | Was keysym, scan code and shortcut |
| 7 | to the helper | `Pointer` | No |
| 8 | to the helper | `ConnectionClosed` | Also when a connection loses the right or no longer sees the session |
| 9 | to the helper | `ReleaseAll` | **Gone**, by way G |
| 10 | to the service | A part of a text | New |
| 11 | to the helper | A part of a text | New |

## 8. Threads

New is the thread **clipboard** in the helper. The other threads are those of the [P3 specifications](../p3/specifications.md) §6.

```
 service                                        ╎  helper
                                                ╎
 connection tasks ─ send() ─▶ queue ─┐          ╎            ┌─▶ queue ─▶ input ══ SendInput, notes
                   newest text ─▶ place ─▶ writer ══ pipe ══▶ reader
                                                ╎            └─▶ place ─▶ clipboard ══ Windows clipboard
 hub, Clips ◀─ reader ◀══════════════ pipe ══════ writer ◀─ place ◀──────────┘
 supervisor ── Ctrl+Alt+Del process, helpers
```

| Edge | Can it wait? | Why it joins no cycle |
|---|---|---|
| Reader of the helper → place of the clipboard | No: a newer text replaces the older one | – |
| Clipboard thread → Windows | Yes: another program may hold the clipboard open | It holds nothing that another thread needs. Input and capture go on. |
| Clipboard thread → writer | No: a place for the newest text | – |
| Writer → pipe | Yes, as before | Reads nothing (ADR-007) |
| Connection task → supervisor, for Ctrl+Alt+Del | No: an event | At most one process for each session |

- **The clipboard thread owns a window** for the notices of Windows, so it stays on `winsta0\default` and does not follow a desktop switch, which the capture and input threads must (A6). On the secure desktop it does nothing.
- It does not report a text that the service knows already. This covers its own changes, and programs that keep a history and put a text there again. The sequence number of the clipboard cannot tell its own changes: Windows raises it once more when the clipboard is closed (measured).
- **A text is not sent** if the clipboard holds `ExcludeClipboardContentFromMonitorProcessing`, whatever its data, or `CanIncludeInClipboardHistory` with the value 0. If the value cannot be read, it counts as 0.
- **Windows hides these formats from a process of the System level** (measured in stage 4). So the helper runs at the High level with the UIAccess flag (ADR-021). If it finds itself above that level, it sends no text of the session.
- It closes the clipboard under the anonymous token, since Windows gives the token of the last writer to any program. If it cannot take that token, it puts no text there.
- A thread that hangs in a call to the clipboard ends no helper: texts stop, the rest goes on. The log says so.

## 9. Properties

| Id | Formal text |
|---|---|
| K-1 | `KeyPath::event` with `wf`; `items`, `items_ok`, `k1_items_can_be_sent` (proved) |
| K-2 | `mapped`, `after`; `key_plan`; `choice` |
| K-3 | `typed_by`, `choice`, `k3_a_character_is_typed_as_itself` (proved); `only_for` in `carried_out` |
| K-4 | `repeated`, `after` |
| R-1 | `key_plan`, `after_release`, `desk_ok`; `noted_ok`, `carried_out`, `r1_nothing_is_left` (proved) |
| R-2 | `may_operate` in `after_key` and `after_pointer`; `r2_at_most_one` (proved in the trial) |
| R-3 | `take_away`; the third clause of `desk_ok` |
| H-1 | `releases_ok` in `noted_ok`; the field rules in `NotedOs::send` |
| Z-1 | `NotedOs::send` and `unnote`, `z1_the_notes_name_what_is_down` (proved), `Noted::new`, `z1_same_notes`, `notes_kept` in `slots_kept` |
| Z-2 | `capturing` in `desk_ok` |
| T-1 | `t1_may_start`, `t1_may_call`; `Running::request`, `step` |
| T-2 | `t2_may_get`; `Clips::text_for`; `Desk::may_operate` |
| T-3 | `checked` in `SasProcess`; `resume_sas`, `sas_ok` |
| P-1 to P-6 | `next_message`, `Stream::receive` |
| X-1 | `Unpack::step`, `unpack_text` |
| X-2 | `Peer::changed`, `requested`, `encodings` |

Lemmas marked "proved" in modules without the mark of pending proofs are proved by `scripts/verify.sh`. Those in `noted.rs` and `desk.rs` were proved in the trial of §11 and are checked by the script from stage 3 on.

## 10. What the text does not say

Tests cover these, as they did for the injector of P3:

- **That a repeat, a move or a step of the wheel is sent at all.** The text forbids wrong inputs; a helper that left these out would still meet it. The trial body did.
- Where the pointer goes: `absolute` has its contract since P2, but not that it is used.
- That the implementations of the traits do what their text says (ADR-019).
- `shared_flag`: one decision at the handshake (P4 instruction, stage 3).
- How fast the supervisor steps, for the 5 s of §5.

## 11. Trial bodies

Written in a copy, not part of the pull request. They show that the contracts do not contradict themselves. The proofs of stage 3 are still to be written, for the bodies of the product.

| Contract | Tried | Result |
|---|---|---|
| `Noted::new`, `message`, `retry` (R-1, H-1, Z-1) | A simple body: one list for all connections, one input for each call of `SendInput`, no repeats, moves or wheels. Assumed was only the conversion of an item into an `INPUT`, which is proved in today's code. | Proved |
| `Desk`: `key`, `pointer`, `opened`, `release`, `closed`, `attach`, `detach` | Not the bodies, but that the state each call promises meets `desk_ok` again | Proved |

Not tried: `Noted::end`, the bodies of `Desk`, and everything in `keys.rs`, `clipboard.rs`, `clips.rs`, `sas.rs` and `input.rs`.

Two mistakes were found while preparing the trial and corrected before it: Ctrl and Alt seemed held for ever once a queue had closed (§4.2), and nothing forbade taking a note away while its item was down (§3.3).
