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

- **Server:** the same stack, set up with `run.sh windows <folder> jis`. Windows reports type 7, subtype 0 (2 was set) and 12 function keys. With the layout 0411 the scan codes 0x29, 0x70, 0x79, 0x7B, 0x7D and 0x73 have a virtual key, and `@` and `:` sit on keys of their own: a real Japanese layout. With 0409 the codes 0x70, 0x79 and 0x7D have none.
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

## What follows

1. **With a Japanese keyboard at the server, the scan codes of the Japanese keys need no replacing.** They do what the keys say, and 0x29 and 0x79 have effects that `VK_IME_ON` and `VK_IME_OFF` do not have.
2. A replacement is a question only for a server with a US keyboard, where 0x29 types `` ` `` and 0x70 does nothing. Only the helper sees which keyboard Windows has. The proposal comes with the specifications.
3. **`GetKeyState` can read Caps Lock**; `GetKeyboardState` in a thread that lives on must not be used. To be confirmed in the helper.
4. Kana lock changes what keys type while the IME is on. How the table treats it is settled with the specifications.

## Not shown

- `GetKeyState` in the helper, which runs as LocalSystem, on its input thread; the script ran as the signed-in user.
- Guacamole with a Japanese keyboard at the server; the tests with it above were not repeated.
- Windows 11, and a real Japanese keyboard at the server: P4 stage 6, on B.
- Programs other than Notepad.
