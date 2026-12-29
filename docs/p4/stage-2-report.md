# P4 stage 2 report: keyboard

Date: 2026-12-29. Branch: `p4/stage-2-keyboard`. Role: Implementer.

## Status

Exit criterion: `scripts/verify.sh` and the tests pass in the container and in CI. Both pass in the container; CI runs on the pull request.

**No approved text changed.** Of the files of stage 1, the only lines removed are the `unimplemented!()` bodies, the temporary `allow`s, and private fields with the body of a closed `view`. One trait is new (below).

**One question for the Owner**: with AltGr held, `choice` can type a wrong character. See "Open questions".

The service does not use the new mapping yet. Stage 3 puts it in the place of P1's, and stage 4 connects the helper's half with Windows.

## Done

- **K-1, K-2 and K-4 proved for the service's half** (`KeyPath`): 40 items, no proof escape.
- **K-1, K-2 and K-3 proved for the helper's half**: `items_of` does what `items` says, and `button_item_of` what `button_item` says. 13 items with the two lemmas of stage 1.
- **Property tests**, see below.
- **The configuration file** reads `view_only`, `input`, `shared_flag`, `keyboard`, `keysym_toggle_debounce_ms` and `keysym_overrides`. **`load` refuses every value but the default** until stage 3, as `monitor` was refused in P3: otherwise `view_only = true` would let clients operate.
- **[configuration.md](../configuration.md)**: all keys of a listener, the named keys, the forms of an override, and the sample for Japanese. A test reads the sample from that page.
- `keys` is no longer in `proofs-pending-modules`.

## New formal text

`KeyboardRead` in `typing.rs`: the trait by which `items_of` asks for the layout, the state, the key for a character and what a key types. Its methods say that they answer by one `Reading`. The approved `NotedOs::items` promises the result of `items`; its implementation in stage 4 calls `items_of`, so that only these four answers are trusted and not the choice as well.

## How the code is built

- **`KeyPath` keeps two lists of pairs** in a private type, `Pairs`, whose type invariant says that each key comes once. The approved `wf` is open and says nothing of it, so it could not go there.
- Loops are in `verus!` (ADR-018), in private functions.
- **The names** of keysyms and virtual keys are two text files, made from `keysymdef.h` (xorgproto 2024.1, 2110 names) and from the constants of the `windows` crate (246 names).

## Tests

| What | Test |
|---|---|
| K-4, K-2 | `k4_as_the_history_says`: up to 40 events with few keys and pauses around the interval, against a model that keeps every event |
| K-2 | Each rule before the next; the modifiers by keysym and by scan code |
| K-3 | `k3_every_character_of_a_layout_in_every_state`: 64 states of Shift, Ctrl, Alt, Win, Caps Lock and Kana lock; `k3_any_character` for the rest of Unicode |
| Both halves | Text from a client with one layout to a server with another, with and without Caps Lock |
| keysyms.md | The Japanese keys with scan codes, the symbols from Guacamole, 927 repeats of 0xff25 |
| Repeats | 2 s of Guacamole's repeats toggle once; double presses 113 ms apart all count |

**The model keyboard** has the Japanese and the US layout. A German one (AltGr, dead keys) and a few keys of a Russian one (no Latin letters) were added, since the first two show none of that. The model answers the helper and types by the same table, so it cannot show that Windows agrees; that was measured in stage 1.

**Do the tests find mistakes?** 20 mistakes were put into a copy of the code, one at a time. Each made a test fail.

## Readings

1. **"The model types that character" with AltGr held**: on the Japanese and the US layout nothing is on AltGr, so a character is a shortcut there, by the approved `choice`. The test asks that a character is typed as itself where the layout has it on AltGr, and otherwise that it is the right shortcut or nothing. The exception is the open question.
2. **The number of a keysym is written with `0x`.** `5` is an X11 name. Any other decimal number is refused.
3. **A scan code of a modifier in an entry** becomes the virtual key, as one sent by a client does (specifications §2.2). Otherwise it would be a second key for Windows' one.
4. **A message quotes the left side of an entry**, which is a key of the file, and never the right side.

## Open questions (Owner)

**Both were decided on 2026-12-29, after stage 3** ([report](stage-3-report.md), "Review after the merge"). The proposal of 1 was rejected, and its sentence on the Japanese and the US layout is wrong: they type no wrong character, but a character may be lost there ([specifications](specifications.md) §2.7).

1. **AltGr and a character that the layout has without it.** On a German server, `q` that arrives while Ctrl and Alt are held becomes the key Q, and Windows types `@`. The approved `shortcut` says so, and a real German keyboard does the same for Ctrl+Alt+Q. It is wrong when the client means text: `<` is on AltGr of a Czech keyboard, for example, and would arrive as `|`. It needs a server layout with AltGr, so neither the Japanese nor the US layout is concerned.
   Proposal: with Ctrl and Alt held and Win not, if the key types *another* character now, send the character as Unicode. That changes one approved definition. Whether programs take Unicode as text while Ctrl and Alt are down is not known, so stage 4 would test it in CI first. The test `alt_gr_types_another` holds the present behaviour until then.
2. **Is `KeyboardRead` approved** as written?

## For later stages

- Stage 3: `KeyPath::new(l.keysym_overrides, l.debounce)` for each connection; `not_yet` in `config.rs` goes, and with it the note in configuration.md.
- Stage 4: `Found::letter` has to be worked out from two calls of `ToUnicodeEx`.

## Reproduce

```
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
scripts/check-proof-escapes.sh
scripts/check-verus-coverage.sh
scripts/verify.sh
```

## Dependencies

None added.

The commits are unsigned, as before (no GPG key in the container).
