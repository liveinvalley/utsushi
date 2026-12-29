# Keyboard tests before and in P4

Date: 2026-12-28. Why: whether the server needs a keyboard table at all, and in which form, was open in the P4 instruction. These tests decided it ([ADR-009](../decisions.md), amended 2026-12-28).

- **Server:** the stack of [tools/p4-ec2](../../tools/p4-ec2/README.md): Windows Server 2025 on EC2, English display, input languages English (US) and Japanese (Microsoft IME). Windows reports a 101/102-key keyboard (type 4, subtype 0), also with the Japanese input language (layout 0411). Its console; utsushi from CI run 52260031027 (`main`, 63c8f2f), with P1's temporary mapping: a printable character goes as Unicode.
- **Client:** platform B, Japanese keyboard, Edge; Guacamole from the commits of ADR-020.
- The sign-in screen did not ask for Ctrl+Alt+Del (`DisableCAD`).

## With the product, by the Owner

| # | Did | Result |
|---|---|---|
| 1 | Typed user name and password on the sign-in screen; the password had symbols | Signed in: **the password box takes characters sent as Unicode** |
| 2 | Typed `@ : + * = & ( )` in Notepad, input language English | All eight right, although they sit on other keys of a US layout |
| 3 | IME on (あ), typed `ka`, then Space | `ka` stays; Space adds a blank. The IME does take the characters into its composition, but not as romaji |
| 4 | Guacamole's *text input* with the client's IME, 日本語, then Enter | Nothing arrives until one more character is typed; then `日本語a` |
| 5 | The three characters sent as keysyms through Guacamole, without the browser's input field (Architect) | `日本語`, code points checked |

On 4: the field ignores input events during a composition and sends at the next one after it (`guacTextInput.js`). That Edge sends its last event before the end of the composition is the likely cause, not measured. 5 shows that guacd and utsushi are not the cause.

## With `SendInput` from a script in the session, by the Architect

Before each step the IME was set as named. Its state was read with `WM_IME_CONTROL` (`IMC_GETOPENSTATUS`), the text from Notepad.

| Sent | IME after it | Text |
|---|---|---|
| `VK_IME_ON` (0x16) | on | |
| Virtual keys K, A, Enter | on | か |
| Virtual keys K, A, Space, Enter | on | か, no blank: Space went to the conversion |
| `VK_IME_OFF` (0x1A), then K, A | off | `ka` |
| `VK_IME_ON` six times | **on** | |
| IME off, then scan code 0x70 (Katakana/Hiragana) | **off** | |
| IME off, then scan code 0x29 (Hankaku/Zenkaku) | off | `` ` `` |
| IME off, then virtual key 0x19 (`VK_KANJI`), or 0xF3 | on, each | |

An earlier run mixed keys and Unicode in one composition: K, A, `(` as Unicode, K, I gave `か(き`, in order. In that run some other lines were not as expected, and the cause was not looked for; the table is from a later run that read the state after every step.

## What follows

1. Letters and Space must go as keys, or the server's IME cannot be used from Guacamole.
2. A character whose Shift state does not match can go as Unicode, as today. Changing Shift for it is not needed.
3. `VK_IME_ON` and `VK_IME_OFF` set a state, whatever keyboard the server has. The scan codes of the Japanese keys work only where Windows has a Japanese keyboard.

## Not shown

- Windows 11: P4 stage 6, on B. A server with a Japanese keyboard and the lock screen are in the next section.
- `SendInput` from the helper, which runs as LocalSystem; the script ran as the signed-in user.
- Programs other than Notepad.

# On a server with a Japanese keyboard (P4 stage 1)

Date: 2026-12-29. Why: what happens to the Japanese keys of clients that send scan codes, and how the helper can read Caps Lock, were left open by the P4 instruction (§3.2, §8).

- **Server:** the same stack, set up with `run.sh windows <folder> jis`. Windows reports type 7 and 12 function keys; the subtype was 0 on the first stack and 2, as set, on the second. With the layout 0411 the scan codes 0x29, 0x70, 0x79, 0x7B, 0x7D and 0x73 have a virtual key, and `@` and `:` sit on keys of their own: a real Japanese layout. With 0409 the codes 0x70, 0x79 and 0x7D have none.
- **Client:** platform B, Japanese keyboard, TigerVNC, which sends scan codes. utsushi was the build of CI run 52318738127, with P1's temporary mapping.

## With TigerVNC, by the Owner

| Did | Result |
|---|---|
| Typed the password on the sign-in screen and on the lock screen | Both take it. Symbols are at their US positions there, since these screens use the English layout |
| Hankaku/Zenkaku, `ka`, the same again | IME on: か; then off: `ka` |
| Katakana/Hiragana, Muhenkan | か; カ |
| Henkan | ｶ. It was pressed next to text already typed, so this does not show what the key does alone; see below |
| `@ : [ ] ^ \ _ \|` and the Yen key, input language Japanese | All nine as printed on the keys; Yen and backslash are both U+005C |
| Shift+Caps Lock, `a`, twice | `A`, then `a` |

## With `SendInput` from a script in the session, by the Architect

After each step `k`, `a`, Enter were sent as keys and the new text was read. Windows refused no input.

| Sent | IME after it | Text |
|---|---|---|
| `VK_IME_OFF` | off | `ka` |
| `VK_IME_ON` | on, hiragana | か |
| then scan code 0x7B (Muhenkan) | on, katakana | カ |
| then 0x79 (Henkan), at the start of a line | on, katakana: no change | カ |
| then 0x70 (Katakana/Hiragana) | on, hiragana | か |
| then 0x79, at the start of a line | on, hiragana: no change | か |
| IME off, then 0x70 | **on** | か |
| IME off, then 0x79 | **on**, and the text before the caret was converted again (`カか` to `華夏`) | か |
| IME off, then 0x7B | off | `ka` |
| IME off, then 0x29 (Hankaku/Zenkaku) | **on**; once more: off | か; `ka` |

**Kana lock.** `VK_KANA` (0x15) turned the lock on (`GetKeyState`: 0 to 1) and the IME with it, in kana input instead of romaji. A second one turned the lock off again; the IME stayed on and was back in romaji after the next keys. What the keys type in kana input was not read, since the composition was not finished.

## Reading Caps Lock

Another process toggled Caps Lock while a script read the state.

| Read by | Result |
|---|---|
| `GetKeyState` in a long-lived thread that reads no messages; in a new thread; after `AttachThreadInput` to the foreground window | Right each time |
| `GetKeyboardState` in a new thread | Right |
| `GetKeyboardState` in the long-lived thread | **One change behind** |

## With Guacamole, by the Owner

A second stack of the same day, also with a Japanese keyboard; Guacamole from the commits of ADR-020, Edge, client B with the Microsoft IME.

| Did | Result |
|---|---|
| Typed user name and password on the sign-in screen | Signed in |
| `@ : + * = & ( )`, input language Japanese, IME off | All eight right |
| The Japanese keys, one after the other, three rounds | **Only the IME of the client reacts. Nothing arrives at the server**: its log has no unmapped key, while 0xff25 sent once by a script through the same Guacamole was logged |
| Text by the client's IME, server's IME off: `日本語を入力する`, `今日は、GuacamoleでABCと打つ。` | Both lines right by code points, without extra key presses. This is the normal input, not *text input* |
| `ka` by the client's IME, server's IME on | か once, but Enter twice: the server's IME takes the character into a composition of its own |

In P1 the same five keys arrived as 0xff25, with Guacamole 1.6.0. The version is not the likely cause: both ignore a key that the browser marks as handled by the IME (key code 229). See "Why the Japanese keys do not arrive" below.

**Trial: characters as keys.** A throw-away helper sent every character that has a key on the layout as that key. The server's IME was switched with the mouse, the client's was off.

| Typed | Text |
|---|---|
| `nihongo`, Space, Enter | 日本語 |
| `kyouhaiitenkidesu`, Space, Enter | 今日はいい天気です |
| `(abc) @ : + * = &`, IME on | （あｂｃ）＠：＋＊＝＆, as the IME does it |
| `Hello, World! (test) @:`, IME off | the same |

Client and server had the same layout, so no state of Shift was wrong.

## Why the Japanese keys do not arrive, and a trial that changes it

A page of our own recorded what Edge reports for a key, by where the focus is (client B, Microsoft IME):

| Focus | Hankaku/Zenkaku | `k`, `a` | Katakana/Hiragana, Muhenkan, Henkan | IME of the client |
|---|---|---|---|---|
| A text field | key code 229, no name | 229 | 229 | reacts |
| An element that is no text field; a password field | `Hankaku` and `Zenkaku` in turn | `k`, `a` | `Hiragana`, `NonConvert`, `Convert` | **does not react** |

Guacamole takes its keys in a hidden text field. So the IME of the client gets them first.

**Trial.** An extension of Guacamole, which leaves Guacamole itself as it is, put an element that is no text field in its place. The throw-away helper turned the keysyms of the Japanese keys into the scan codes 0x29, 0x70, 0x79 and 0x7B. Without the mouse, by the Owner:

| Did | Result |
|---|---|
| Hankaku/Zenkaku, then waited 5 s | The server's IME goes on and stays on; the client's does not react |
| `nihongo`, Space, Enter | 日本語 |
| Hankaku/Zenkaku, `abc` | IME off, `abc` |
| Hankaku/Zenkaku twice, about 1 s apart | Both take effect |
| Hankaku/Zenkaku twice, fast | **Only one takes effect** |
| Katakana/Hiragana, `ka`; Muhenkan, `ka` | か; カ |

- **The repeats are real.** The browser reports the release of Hankaku/Zenkaku under the other of its two names, so Guacamole takes the key as held and repeats it every 50 ms. The helper dropped more than 1000 repeats in two minutes: a press less than 200 ms after the last release of the same keysym.
- That rule probably drops the fast second press too. If the extension sent one press and one release for each key, there would be no repeats. Not tried.
- With the extension the client's IME cannot be used in Guacamole's window.
- The first form of the extension, with a password field, did not work: the client's IME still reacted. The cause was not found; the second form also takes the focus back from hidden text fields, which it did not need to do in the test.

## The IME did not turn on, cause unknown

Once, in the first session on the second stack, `VK_IME_ON` had no effect: five presses over several minutes, and one of `VK_KANJI`. Windows refused none of them, the input language was Japanese, no key was held. After `k`, `a`, Enter were sent as keys (the `k` was lost) it worked. A script on the first stack had shown the same picture; it was taken for a fault of the script then.

It did not come back: in a new window, after Unicode text, after a new sign-in, with the same steps repeated by hand, or in the first session of a new user profile. Whether scan codes fail in that state too is not known.

## What follows

1. **With a Japanese keyboard at the server, the scan codes of the Japanese keys need no replacing.** They do what the keys say, and 0x29 and 0x79 have effects that `VK_IME_ON` and `VK_IME_OFF` do not have.
2. A replacement is a question only for a server with a US keyboard, where 0x29 types `` ` `` and 0x70 does nothing. Only the helper sees which keyboard Windows has. The proposal comes with the specifications.
3. **`GetKeyState` can read Caps Lock**; `GetKeyboardState` in a thread that lives on must not be used. To be confirmed in the helper.
4. **Characters sent as keys make the server's IME usable from Guacamole**, as ADR-009 expects.
5. **But 0xff25 cannot be counted on to turn it on**: with this Guacamole and a Japanese IME at the client it never arrives. Text by the client's IME works already. With a small extension of Guacamole the Japanese keys arrive, each under a name of its own. The exit criterion stays (Owner, 2026-12-29); what this means for ADR-009 comes with the proposals before the specifications.
6. Kana lock changes what keys type while the IME is on. How the table treats it is settled with the specifications.

## Not shown

- `GetKeyState` in the helper, which runs as LocalSystem, on its input thread; the script ran as the signed-in user.
- `VK_IME_ON` and `VK_IME_OFF` sent by the helper.
- Guacamole with another browser, or without a Japanese IME at the client.
- The extension with a server that has a US keyboard, where the scan code 0x29 types `` ` ``.
- Windows 11, and a real Japanese keyboard at the server: P4 stage 6, on B.
- Programs other than Notepad.

# Measurements for the specifications (P4 stage 1)

Date: 2026-12-29, by the Architect, with scripts and a measuring probe on the second stack; the parts in Edge with the Owner. They decided the mapping of the [specifications](specifications.md) §2. Runs that went wrong (a window that was not in front, two runs at once, the wrong layout in Notepad) were repeated, and only valid ones count.

## A. The virtual keys of the Japanese keys

Sent with `SendInput`; the state of the IME was read after each step. **The results were the same on a Japanese (type 7) and on a US keyboard (type 4).**

| Virtual key | IME off before | IME on before |
|---|---|---|
| `VK_KANJI` (0x19) | on | off. Two presses 30, 60, 100 and 150 ms apart count as two |
| `VK_IME_ON`, `VK_IME_OFF` | set the state | set the state |
| `VK_CONVERT` (0x1C) | on | hiragana stays |
| `VK_NONCONVERT` (0x1D) | nothing | full-width katakana, then half-width |
| 0xF2 | on, hiragana | hiragana |
| 0xF1 | on, katakana | katakana |

The scan code 0x29 switches the IME only with the Japanese keyboard. With the US one and the Japanese layout it does nothing.

## B. Repeats of a held Hankaku/Zenkaku

| Measured | Result |
|---|---|
| The key held, in Edge | After about 0.5 s a new `keydown` every 31 ms (74 ms at most). Its `repeat` flag is false |
| A fast double press by hand | 113 to 228 ms between the presses |
| Guacamole's own repeats, as the server gets them | Period 50 ms; from a release to the next press 0.11 ms, at most 0.64 ms |
| With the third trial of the extension, which sends a press and a release for each `keydown`, on a server with a US keyboard, and `VK_KANJI` | One press and a fast double press are right. A held key toggled 49 times, so its result was chance |

So the server drops a press less than 50 ms after the last release, and the extension drops a `keydown` less than 80 ms after the one before. A key held for longer than 0.5 s then still toggles twice.

## C. A Shift held across a desktop switch

Shift was pressed with `SendInput`, then the session was locked, or a UAC prompt came up. **Windows lets go of Shift itself**: it was still down at the switch, and up about 0.3 s later or on the return. An `a` sent afterwards was lower case. A release sent later changed nothing.

## D. What a key types

- `ToUnicodeEx`, with the flag that leaves the state of the keyboard alone, gave what Notepad then received: for the layouts 0411, 0409, 0407, 040C and 0419, with every state of Shift, AltGr and Caps Lock.
- `GetKeyState(VK_CAPITAL)` followed changes by other processes, in a long-lived thread of a LocalSystem process that reads no messages.

## E. Swapped mouse buttons

With the buttons swapped in Windows, the left button of `SendInput` arrived as the right one, and the right one as the left.

## Not shown

- Whether the state read right after a `SendInput` already shows what it pressed: the first test of stage 4.
- `GetAsyncKeyState` in the helper. It answers 0 without certain rights on the desktop; the helper opens it with all.
- Windows 11, and programs other than Notepad.
