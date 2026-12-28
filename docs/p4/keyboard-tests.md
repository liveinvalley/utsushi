# Keyboard tests before P4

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

- Windows 11, and a server with a Japanese keyboard (B): P4 stage 6.
- The lock screen of a session, as opposed to the sign-in screen.
- `SendInput` from the helper, which runs as LocalSystem; the script ran as the signed-in user.
- Programs other than Notepad.
