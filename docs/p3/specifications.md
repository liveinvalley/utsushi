# P3 specifications

Version 1.2 (2026-12-25). Version 1.1 was approved with P3 stage 1. Stage 3 changed four places of the supervisor's text, with the Owner's approval (§5.5), and moved the new text of `utsushi-os` to its final place.

Version 1.3 (2026-12-25), stage 6: §9, the control message for the places of the outputs, and two groups of properties proposed for it, M-1 to M-4 and N-1 to N-3 (§9.5). Approved by the Owner: the message with pull request #64, the words of §9.5 on 2026-12-25, their formal text on 2026-12-26. The rest is unchanged.

Version 1.4 (2026-12-26), approved by the Owner on 2026-12-26: §10, the formal text for pull request 2 of the work between stages 6 and 7. It adds to approved text in `decode.rs`, `failure.rs`, `section.rs`, `shown.rs`, `reading.rs`, `select.rs` and `os.rs`. The rest is unchanged.

Version 1.5 (2026-12-26), approved by the Owner on 2026-12-26: §11, the stronger text of the supervisor. It adds to approved text in `os.rs`, `follower.rs`, `spawn.rs` and `supervisor.rs`, and changes in `os.rs` what a failed call does to the ghost `World`. The rest is unchanged.

This document maps each verified property of the [P3 instruction](../instructions/p3.md) §4 to its formal text, and says how the text expresses the words. It also gives the reading and the registry (§2), the grammar of selectors and of the configuration file (§3), the binding as a state table (§4), the supervisor for several sessions with the comparison to P2 (§5), and the threads (§6). The formal text is in the code; where this document and the code differ, the code is what gets approved.

## 1. What is fixed by approval

As in the [P1](../p1/specifications.md) §1 and [P2](../p2/specifications.md) §1 specifications: public types and signatures, `requires` and `ensures`, every `open spec fn`, the statements of lemmas, the constants, and every method of a trait. In addition, the contracts of the private functions `start`, `due` and `wait` of the supervisor are fixed, because parts of L-8 are said only there.

Not fixed: bodies, proofs, private fields, `closed spec fn` bodies.

In `utsushi-os`, this text has taken the place of P2's since stage 3: the service in `service/os.rs`, `spawn.rs` and `supervisor.rs`, and the `Injector` in `helper/input.rs`.

## 2. The reading and the registry

### 2.1 One reading

`utsushi-session/src/reading.rs`. Made by `ServiceOs::read_sessions`, in this order:

| Field | From | Notes |
|---|---|---|
| `Reading::console` | `WTSGetActiveConsoleSessionId` | `0xFFFFFFFF` is `None` |
| `SessionInfo::id` | `WTSEnumerateSessionsExW`, `SessionId` | An id that comes twice counts once, the first time |
| `state` | the same, `State` | `WTSActive`, `WTSConnected`, `WTSDisconnected`; all else is `Other` |
| `user` | the same, `pUserName`, `pDomainName` | "If no user is logged on to the session, the string contains NULL": `None`. Folded (§3.1) |
| `protocol` | `WTSQuerySessionInformationW(WTSClientProtocolType)`: 0 console, 2 RDP, else `Unknown` | Asked only for a connected session other than the console's |

- **The `Ex` form** gives state and user name in one call, so the state and the user of a session are from the same moment.
- **The protocol is not asked where the answer is known or not used.** The session that `WTSGetActiveConsoleSessionId` names is the console's by definition. A disconnected session reports the console protocol whatever it was (P0, B). It also makes the console's helper independent of a query that fails: "If Remote Desktop Services is not running, calls to WTSQuerySessionInformation fail".
- **A query that fails** gives `NotRead`. The session stays in the reading and keeps the kind it had.
- **An enumeration that fails** gives no reading: §5.3.

`interactive`: the state is active, connected or disconnected, and the id is neither 0 nor `0xFFFFFFFF`.

### 2.2 The registry

`registry.rs`. One `Entry` for each interactive session that the supervisor admits:

| Field | Meaning |
|---|---|
| `key` | Names the entry; never used again. A binding holds the key, so a new session with an old id is not taken for the old one. |
| `id` | The session id |
| `kind` | `Console` or `Rdp`: recorded while connected, kept while disconnected. `Unknown` until first seen connected. |
| `connected` | Active or connected |
| `active` | Active: a user is signed in |
| `waiting` | For an RDP session that is connected but not active: the time of the reading that first showed it so, without a break since |
| `signin` | `waiting` is at least `SIGNIN_HOLD` = 3 s ago. Computed at each reading, so no timer is needed: `rdp:signin` matches 3 to 4 s after the connection. |
| `user` | As in the reading |
| `since` | The time of the reading that first showed it connected in this way |

- **Order of connecting**: by `since`, then by id. All sessions of the first reading have the same time, so they are ordered by id.
- **The limit is decided once**, by the supervisor (`publish(reading, admitted, now)`); the registry takes the sessions it admits. It admits the sessions that have a slot (§5), but not one that has signed out and has no helper (`admits` in `supervisor.rs`): Windows may still list it, and as a new entry it would be the one connected last and draw the clients of `rdp:active` away from a living session. A session keeps its place while it is in the list; places that become free go to the others in the order of the list.
- **End of an entry**: a reading without its id, or `Registry::signed_out` (`News::SignedOut`: a logoff arrived and the helper has exited, in either order).

## 3. Selectors and the configuration file

### 3.1 Selectors

```
selector  = "console" | "rdp:active" | "rdp:signin" | "rdp:user=" user | "session=" id
user      = [ domain "\" ] name          split at the first "\"; no part empty
id        = decimal digits, 1 to 4294967294
```

No spaces, and lower case for the fixed words. Names are compared after folding with Rust's `str::to_lowercase`, by `Folded::new` for the file and for the reading (§10.5). The verified code compares folded names for equality. An empty `select` list stops the service.

### 3.2 The file

TOML 1.0, UTF-8. At the top level only `[[listener]]`, at least one.

| Key | Type | Default | Refused |
|---|---|---|---|
| `name` | string | required | empty; the same as another listener's |
| `bind` | string, `address:port` | required | not an address and port; the same as another listener's |
| `password_file` | string | required | not readable; no password in it |
| `select` | array of selectors | `["console"]` | empty; a selector that cannot be read |
| `rebind` | `"follow"` or `"on_connect"` | `"follow"` | anything else |
| `monitor` | `"all"`, `"primary"` or an integer ≥ 0 | `"all"` | anything else |
| `max_clients` | integer ≥ 1 | 8 | 0 or negative |
| `trusted_sources` | array of IP addresses | `[]` | not an address |

Any other key stops the service. Each message names the listener (by its name, or by its place in the file if it has none) and the key. It never has a value of the file or the content of a password file. For text that is not TOML it gives the line. `name` is also the desktop name that clients see.

## 4. The binding (`binding.rs`)

`selection` is S-1's choice from the registry as it is now: a session or none.

| `rebind` | Clients | Input | Binding afterwards |
|---|---|---|---|
| `follow` | any | the registry changed | `selection` |
| `follow` | any | a client connects or leaves | unchanged |
| `on_connect` | 0 | the registry changed | none (unchanged) |
| `on_connect` | 0 | a client connects | `selection` |
| `on_connect` | ≥ 1 | a client connects | unchanged |
| `on_connect` | ≥ 1 | the registry changed, the bound entry is still in it | unchanged, also while disconnected |
| `on_connect` | ≥ 1 | the registry changed, the bound entry is gone | none |
| `on_connect` | ≥ 2 | a client leaves | unchanged |
| `on_connect` | 1 | the client leaves | none |

The clients move when the key of the bound entry changes (the result of `registry_changed`), not when only the matching selector does.

## 5. Several helpers (`utsushi-os`, `service/`)

### 5.1 What the supervisor tells which `Follower`

`Follower`, `follower_step` and its proofs are P2's, unchanged. There is one *slot* for each session within the limit: session, `Follower`, helper, wake time.

| What happened | Every slot is told | Then the slot concerned |
|---|---|---|
| A second passed, a start is due, or a start failed | `Console(here)` | `Time` if its wake time has come; `StartFailed` if its start failed |
| `WTS_SESSION_LOGON` / `LOGOFF` of session *s* | `Console(here)` | *s*: `Logon` / `Logoff` |
| Any other notification | `Console(here)` | — |
| Exit of a helper | `Console(here)` | that helper's: `Exited` |
| Fault of a helper | — | that helper's: `Fault` |
| Late report of an earlier helper, or stop | — | — |

`here` is `Some(s)` if the list, read after the event, has session *s*, else `None`. The formal text is `told`, one session at a time.

- **A new session** gets a slot with a new `Follower`, and so its helper at once, if fewer than 16 slots are in use.
- **A slot is dropped** when its session is not in the list and it has no helper. While the terminated helper of a session that is gone has not exited, its slot still counts toward the limit. So there are never more than 16 helpers.

### 5.2 Stop, and ids used up

At stop every helper gets `Shutdown`, and all share one wait of 2 s. If the ids are used up while helpers run, the service stops itself by the same path (`ServiceOs::stop`). P2 needed no such path, because no helper ran then.

### 5.3 A reading that fails

P2's console reading could not fail; `WTSEnumerateSessionsExW` can. Taking a failure for an empty list would end every helper. So:

- the list stays as it was, and no helper is ended because of the failure;
- no start is made (`reading` is `None`); a start that a follower asks for is a failed start;
- the next reading is made within 1 s. A start that is due waits for it (`nothing_overdue`), so the loop does not spin.

This is an exception to the words of L-8, "the one in use is never older than 1 s": it holds from one reading that succeeds to the next. Decided by the Owner's approval of this stage (stage 1 report, decision 1).

### 5.4 Comparison with P2

Applied to a list with one session, the console's. Stage 1 mapped the new state to P2's in `service/several/compare.rs` and **proved** each row with P2's own predicates. That file went away in stage 3 with P2's text; it is in the history (commit `8e34317`).

| Assertion | P2 | P3 | Result | Lemma |
|---|---|---|---|---|
| L-4, at a start | session = the console reading, not `0xFFFFFFFF` | session interactive in the reading | At least as strong (also excludes 0) | `l4_says_what_p2_said` |
| L-5, at a start | no helper that could run | none in this session | Equal, if no helper of another session is left (difference 2) | `l5_says_what_p2_said` |
| L-5, after stop | `all_ended` | the same | Equal | `l5_after_stop_says_what_p2_said` |
| L-8, at a wait | `l8_may_wait` | the same | Equal | `l8_at_a_wait_says_what_p2_said` |
| L-5, L-6, L-8, between two steps | `following` | `following`, one slot or none | At least as strong | `l8_says_what_p2_said` |
| L-8, the back-off | `follower_ok`, `follower_step`, the theorem on sign-outs | the same text, for each session | Equal | — |
| L-1, L-2, L-3, L-6 | | the same text over the new `World` | Equal; P2's body of `spawn` is proved against it unchanged | — |

*Added* in P3:

- `l8_an_event_elsewhere_changes_nothing` (proved): an event about another session changes neither the back-off nor the mark of a session, and neither starts nor ends a helper that runs there.
- `slot_ok`: a helper whose session is not in the list *was terminated*, not only "is being stopped".
- `step` returns `true` after stop only while a helper is left.

**What P2 said and P3 does not:**

1. *Meant (instruction, stage 1):* a helper is no longer ended when the console leaves its session.
2. While the helper of a session that is gone is ending, another session may already get its helper. P2 waited for the exit, because it allowed one helper in all.
3. A console session that Windows lists in another state than active, connected or disconnected, or does not list, gets no helper. P2 did not look at the list.
4. The exception of §5.3.
5. The restart state ends with the session; P2's went over to the console's next session.

L-7 keeps its text; `read_sessions` takes the `Accepting` that `read_console` took. L-9, L-10 and H-3 are untouched.

### 5.5 Changes of stage 3

The proofs of stage 3 showed that no body could meet the approved text in three places, and that one contract said too little. The Owner approved these changes on 2026-12-25. The [stage 3 report](stage-3-report.md) gives the counterexamples.

| Where | Change | Why |
|---|---|---|
| `over` | *Added* `s.stop_at is Some` | Without it, `step` could not tell a service that has to stop from one that has no helper and waits to start one. The only answer that fitted both was `false`: the service would have ended during a back-off. |
| `following`, `SupervisorView` | A session of the list has a slot, **or** it is in `beyond` and (all 16 slots are in use or the last reading failed). `beyond` is new: the sessions that were over the limit in the last reading that did not fail. | A slot can become free in a turn whose reading fails. No start is allowed then, so the session that was over the limit cannot get the slot in this turn. |
| `start` | *Added*: every process that existed before is unchanged | Not a contradiction; without it, the caller has to prove the same with a second function. |
| `due`, `wait` | If `due` returns `true`, the supervisor's `now` is the time of the world; `wait` requires it | `wait` has to end at the first wake-up. Without a link between the two times, it cannot know that a wake-up is not already past. |

**What the text of stage 3 did not say**: that a slot is kept from one turn to the next. A supervisor that forgot the slots without a helper in each turn, and so each back-off, met it too; only the property tests found it (`service/supervisor/tests.rs`). Since version 1.5 the text says it: `slots_kept`, §11.

## 6. Threads with two helpers

`╎` separates what belongs to one helper. All edges inside a column are those of P2 specifications §5, with the same rules.

```
             SESSION 1                         ╎                 SESSION 2
 helper 1 ══ pipes ══ reader 1, writer 1       ╎      helper 2 ══ pipes ══ reader 2, writer 2
          ── section, mutex ── frame thread 1  ╎               ── section, mutex ── frame thread 2
                  │ hub 1          ▲ queue 1   ╎                        │ hub 2          ▲ queue 2
                  ▼                │ send()    ╎                        ▼                │ send()
 ─────────────────┴────────────────┴───── connection tasks ─────────────┴────────────────┴─────────
                                   ▲ "bound to" (latest value)
                                   │
 supervisor ── publish ──▶ registry and bindings (one lock, held for a computation only)
 watchdog   ── its 1 s timer; reads counters; send(), terminate()
```

| Edge between the two sides | Can it wait? | Why it joins no cycle |
|---|---|---|
| Watchdog, for both helpers | Only on its timer | `send` and `terminate` do not block; the lock on the list of watched helpers is held to read it. |
| Supervisor, for both | On its event queue, with a time-out | It waits for no helper. |
| Supervisor → registry and bindings | On the lock | Held for one computation (S-1 to S-4), with no call to Windows, a pipe or a queue under it. |
| Connection task → its session | On the hub it is bound to | The wait also ends when the binding changes. A move sends `ConnectionClosed` with `send`, which never blocks. |
| Connection task → its old and new session | Never both | It leaves the old hub before it waits on the new one. |

So a helper that hangs with its mutex stops its own frame thread and nobody else's, until the watchdog ends it.

**The edge that remains** is the supervisor's own Windows calls. If `CreateProcessAsUserW` for one session or a `WTS…` call does not return, no other helper is started, ended or followed meanwhile. Pictures, input and the watchdog go on. No page bounds these calls. P2 has the same edge for its one session (assumption A8: none hung); new are the calls of the reading, whose time CI measures (instruction, stage 5).

**Several outputs (stage 6)** put several capture threads into one helper. The heartbeat counter must then stand still if *any* of them does.

## 7. Properties

| Id | Where | How the formal text expresses the words |
|---|---|---|
| S-1 | `select.rs`: `selection`, ensured by `choose_session` | The entry is in the registry and connected; no earlier selector of the list matches any entry; every other entry the selector matches became connected earlier. *Added*: proved that at most one answer satisfies this (`s1_the_selection_is_unique`), and that no `rdp:` selector matches a session that has waited less than 3 s for its sign-in (`s1_a_short_session_is_not_matched`). |
| S-2 | `registry.rs`: `registry_ok`, `applied`, `removed`; `reading.rs`: `interactive` | A session is in the registry exactly if it is interactive in the reading and admitted. `entry_after` says each field from the entry before and the reading. *Added*: keys are never used again; `signed_out` removes that entry only. |
| S-3 | `binding.rs`: `binding_ok`, `after_change`, `after_open`, `after_close` | The table of §4. `binding_ok` is ensured by every call against the registry of that moment. |
| L-4, L-5, L-8 | `service/os.rs`, `spawn.rs`, `supervisor.rs` | §5; from one turn to the next: §11 |
| H-1 | `helper/input.rs` | An item is down exactly while something holds it or its release is still to be tried again (`Injector::ok`). So a refused release cannot be forgotten, and one that Windows took cannot be sent again (`releases_ok`). `retry` sends only releases of refused items. A message tries them first, before its own inputs (`retried_first`). `refusals` replaces `all_taken`, so that the text can speak of one call: if Windows refuses nothing in it, nothing is left to try. *Stronger than P2*: what ends lets go of everything also if Windows refuses, and `end` needs no premise about earlier refusals. P2's theorem across helpers is proved for the new text. |
| H-2, each output | `helper/capture.rs` | P2's text, unchanged |
| H-2, the frame | `helper/outputs.rs` | `arranged`: every place lies inside the frame, in mathematical integers, and the frame is no larger than needed. `Composed::draw`: every pixel that the picture renews is in the damage at its turned place. `composed_ok`: a pixel that no output covers is black. *Added*: the pixels drawn are those of the picture, nothing else changes, and nothing else is damage. |
| C-4 | `utsushi-ipc`, `control/stream.rs` | §10.1 |
| D-4 | `utsushi-rfb`, `guess.rs` | §10.2 |
| S-4 | `listeners.rs` | §10.3 |
| L-10, the result | `service/section.rs` | §10.4 |

**Tool: Verus for all of them**, also for the arithmetic of rotation, where the instruction left Kani open. A trial body of `turn` was proved without help, for every size and rectangle; Kani would need bounds.

## 8. Readings

Continues the numbers of P2 specifications §7.2.

27. **"Became connected last"** (S-1, S-2): a session that goes from the console to RDP, or back, without being seen disconnected becomes connected anew. The words of S-2 said that a session that stays connected keeps its time. Taken literally, a user who takes over the console session by RDP would count as connected since the console logon, and `rdp:active` could prefer an older RDP connection.
28. **`rdp:user` with several sessions** of that user: the one connected last, as for `rdp:active`.
29. **`on_connect` with no match**: the clients see the placeholder until the last one leaves, also if a session appears meanwhile. S-3 allows no change but to none.
30. **An entry that ended by a logoff** does not come back while the mark of the sign-out lasts, at most 30 s, even if Windows still lists the session (`admits`). If the session is still there afterwards, it gets a helper and a new entry.
31. **"Black"** (H-2): all four bytes 0.
32. **A rotated output's rectangles** are in the coordinates of the surface, and 90° turns clockwise. No page says either; both are as in Microsoft's sample (assumption A10).
33. **A surface whose size is not that of its output** (a mode change under way) is not drawn; the outputs are read again.
34. **Outputs that do not fit** in 16384 × 16384, the limit of the section: `arrange` returns `None`. The helper then captures the primary output only and logs it (stage 6). Five 4K monitors in a row are too wide.
35. **A state that is neither active nor connected** never counts as waiting for a sign-in. That the session of a reconnect is listed as connected, without a user, is a guess; check 12 of stage 7 shows it.

## 9. The places of the outputs (stage 6)

The control message that P3 instruction §3.7 asks for. The formal text is in `utsushi-ipc/src/control/mod.rs`; P2 specifications §2.2 has the byte tables.

### 9.1 The messages

| Message | Change |
|---|---|
| `Arranged` (helper → service, type 3) | Takes the place of `Resized`. The size of the frame, and the place of each output in it, the primary output first. `arrangement` is the helper's own count of these messages. |
| `Section` (service → helper, type 1) | *Added* `arrangement`: the `Arranged` that the section was made for |
| `CODEC_VERSION` | 3. A helper with another version is ended, as before. Service and helper are installed together. |

**One generation, one arrangement:**

1. The helper sends `Arranged` before its first picture and whenever the size or the list of the outputs changes, also if the size of the box stays the same, or if only another output became the primary. From then on it publishes nothing until it has the section for it.
2. The service makes a new section with a new generation for every `Arranged`. It keeps the places together with that section, and cuts the frame of a section only by them.
3. The helper publishes into a section only if its `arrangement` is that of the last `Arranged` it sent. It closes any other.

**Why `Section` has to say it.** Two monitors change places twice in quick succession, and the box keeps its size:

| | Helper | Service |
|---|---|---|
| 1 | sends `Arranged` 1 | |
| 2 | the monitors change places: sends `Arranged` 2 | makes generation 1 from `Arranged` 1, sends `Section` 1 |
| 3 | receives `Section` 1; its size fits. Publishes the picture of arrangement 2 into it | cuts it by the places of arrangement 1: until section 2 is there, each listener shows the wrong monitor |

The size told such sections apart until now; here it does not. Counting the sections does not either, because a newer `Section` replaces one that is still in the slot.

**The section's layout stays** (`LAYOUT_VERSION` 1): the places are not in it, so the service still reads no geometry from shared memory (design §8.1 rule 2).

**What the codec refuses** (`arranged_valid`). A message that breaks one of these is `Invalid`, and the service ends the helper:

- a width or height outside 1..=16384;
- no output, or more than `MAX_OUTPUTS` = 16;
- an output that is empty or not inside the frame.

So the service can cut by any place it has received without a further check. Not refused: outputs that overlap, and a frame larger than its outputs need. Neither can harm the service. `arranged` (H-2) says that the helper's frame is no larger than needed.

**C-1 to C-3** keep their words and their `ensures`. They are proved for the new messages. Rules 1 to 3 become properties of their own, M-1 to M-4 (§9.5): each side's rule is proved over the code that keeps it, and a lemma joins the two sides.

### 9.2 Readings

Continues §8.

36. **What a number means**: 0 is the primary output. The others follow from 1, from left to right by their left edge, and from top to bottom where the left edges are equal. So another primary output changes the numbers, and with three or more outputs a removed one moves those after it. The helper logs the numbers and the places at every arrangement.
37. **A number is the index in the list** of `Arranged`; the message has no field for it. When only the primary output is sent (readings 34 and 38), it is still number 0.
38. **At most 16 outputs.** With more, the helper does as in reading 34: the primary output only, and a line in the log. One capture thread runs for each output, so there has to be some limit.
39. **The primary output** is the one whose top left corner is the origin of the virtual desktop; if none is, the first that DXGI lists. This is P1's rule. It is the first in the message, which has no field for it either. There is always one, so `monitor = "primary"` always shows something.
40. **A listener whose number no output has** shows the placeholder, and input to it is dropped, as for a listener bound to no session (instruction §3.3). What the connection holds in the session is released at the change. The binding stays, and the connection still counts, so that capture goes on and the output is shown when an arrangement has the number again. The log says so once for each connection and time, without the value of `monitor`.
41. **No output at all** (an RDP session without a client) is not an arrangement: the helper sends nothing and the last picture stays (instruction §3.4).
42. **Rotation is not in the message.** The places are upright, and only the helper turns pictures.
43. **A pointer event during a change** can be computed from the old places and carried out by the new ones, for as long as the new section takes. A change of resolution has the same gap today.

### 9.3 The alternatives

| Question | Proposed | Instead | Why not |
|---|---|---|---|
| What a number means | 0 is the primary, then by position | the order in which DXGI lists the outputs | "EnumOutputs first returns the output on which the desktop primary is displayed […] then returns other outputs" ([EnumOutputs](https://learn.microsoft.com/en-us/windows/win32/api/dxgi/nf-dxgi-idxgiadapter-enumoutputs)). So 0 is the primary there too, but no page gives the order of the others. |
| | | position alone | A monitor added on the left of the primary would move every number, 0 too. |
| A number that no output has | placeholder | the primary output | The listener would show a screen that its configuration does not name. |
| | | refuse at the start | The outputs are not known then, and they change. |
| Number of outputs | 16 | 64 | Nothing in the format prevents it: `Arranged` would have at most 1036 bytes. For RDP it cannot be needed: "the maximum allowed is 16" ([TS_UD_CS_MONITOR](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-rdpbcgr/a8029f8e-01e1-4f19-af67-bcad5bdef624)). For a console session, no page read gives a limit. |
| Rules 1 to 3 | proved, each side by itself, and joined by a lemma (§9.5) | tests only | The rules matter when two changes fall together, which a test meets only if somebody has thought of that order. |
| | | a model of both processes beside the code | Nothing ties a model to the code that runs (ADR-019). Here only the joining lemma is a model, over the contracts of the code. |
| The message | `Arranged` in the place of `Resized` | `Resized` stays, and a second message has the places | Between the two, the service would have a size without places. |

### 9.4 Added to `helper/outputs.rs`

The approved text gives no way to read the size and the places out of an `Arrangement`, so the helper could not fill the message. Added: `Arrangement::size`, `Arrangement::at` and `Composed::arrangement`. Each returns the field of the view of the same name. The approved text there does not change.

### 9.5 Properties of stage 6

**The words were approved by the Owner on 2026-12-25**, after an adversarial review that changed N-1 to N-3. The formal text is in the code named below; it was approved on 2026-12-26, before the proofs (ADR-015), and is proved. Tool: Verus, since both groups are about sequences of operations on state (design §14.3).

#### One generation, one arrangement

| Id | Side | Property |
|---|---|---|
| M-1 | Helper | A picture is published into a section only if the section's `arrangement` is that of the last `Arranged` sent, and the picture was drawn by the places of that `Arranged`. After an `Arranged` is sent, nothing is published until such a section is there. No two `Arranged` of one helper have the same number. |
| M-2 | Service | The places kept with a section are those of the `Arranged` it was made for, and `Section` names that `Arranged`. The frame shown and the places shown belong to the same section after every event; they change only together. |
| M-3 | Service | The part of the frame that a listener shows is the whole frame, or the place of the output that its `monitor` names; if there is no such output, there is no part. A part is not empty and lies inside the frame. A pointer position inside the part is moved by the part's corner; one beyond it goes to the part's edge. The result lies inside the part, and nothing overflows. |
| M-4 | Both | From M-1, M-2 and the order of the messages: whatever changes of the outputs fall together, a frame that the service shows from a section was drawn by the places it is cut by. |

- **M-4 is a lemma** over a history of messages. It takes from the pipe that messages arrive in order and unchanged (C-3), and that `Section` may be replaced in its slot by a newer one. It does not take that every `Section` arrives.
- **M-1 needs numbers that do not repeat.** A count that wraps would name an old section again. When the numbers are used up, the helper ends, as the service does when its helper ids are (P2 specifications §7.2, reading 26).
- **A helper that lies** breaks M-4, and nothing else: the service cuts by places that the codec has checked, so M-3 holds for any helper that sends valid messages.

#### Nothing captured is lost before it is published

This is the gap between H-2, which ends with the damage of the frame, and I-4, which begins with what the writer is given. "The service has a pixel" means: the last successful publish into the present section wrote its present value.

| Id | Property |
|---|---|
| N-1 | After every call, each pixel of the helper's frame that the service does not have is in the damage to be published, or everything is to be published. A new arrangement, and with it a new section, makes it everything. A request for everything makes it the place of every output: between them the frame is black since the first publish. |
| N-2 | What is given out for a publish is the present frame with all of that damage, but for the outputs of N-3. It **is** given out whenever the section is that of the last `Arranged`, there is such damage, and the arrangement has been published before or is ready. An arrangement is ready when every output has a picture that is not held, or when at least one has and 1 s has passed since the first arrangement that has not been published. The damage is dropped only when the publish is reported as done; after one that failed it is still there. So with the writer's contract, the section equals the frame after each publish, but for that damage which N-3 keeps back. |
| N-3 | A black first picture holds back its own output, and no other. While it does, no damage of that output is given out, by no call; it stays in the damage to be published. The hold ends with the next picture of that output, or with the first call at least 1 s after it began; a second black picture does not prolong it, nor does a new arrangement. The first publish of an arrangement has the whole frame, so an output that is held then is black in it: there is no earlier picture of it at that place. |

- **What does not fit is refused**, by a check when it runs, and not by a `requires`: the callers are outside Verus, and the pictures of GDI do not come from the capture that H-2 covers, so nobody would notice a broken `requires`. A picture is refused exactly if it is not `picture_ok`, is not of the size of the output's place, or is a change of an output that has no whole picture. What is refused is lost, so from then on changes of that output are refused until a whole picture comes. The caller then reads the outputs again and starts a new duplication.
- **Time** is a number of milliseconds that the caller passes, as in `service/os.rs`. The hold ends at a call, so real time stays outside.

#### Where the code goes

| Code | Before | Place |
|---|---|---|
| What the helper may publish, and into which section (M-1) | `Publisher`, `utsushi-helper/src/process/publish.rs` | `utsushi-os/src/helper/`, beside `outputs.rs` |
| What is not published yet, and the hold (N-1 to N-3) | `Pending`, `utsushi-helper/src/pending.rs` | the same place, over `Composed` |
| Which section is shown, with which places (M-2) | `SectionSource`, `utsushi/src/helper/source.rs` | `utsushi-os/src/service/` |
| The part of a listener, and the pointer in it (M-3) | `utsushi/src/net/part.rs` | the same place as M-2 |

It is the code that runs, as ADR-019 asks. No proof escape is added.

M-1 and N-1 to N-3 are one type, since both are about the number of the arrangement. The type of `monitor` moves to `utsushi-os` with M-3, because that crate cannot use `utsushi`.

**The formal text** (approved, and proved without a change):

| Id | File in `utsushi-os/src` | Text |
|---|---|---|
| M-1 | `helper/pending.rs` | `Pending::arrange` (a new number each time, frame by these places), `due` (first two lines), `shown_at` (the places stay) |
| M-2 | `service/shown.rs` | `sections_ok`, and the `ensures` of `Sections::arranged`, `signal` and `ended` |
| M-3 | `service/monitor.rs` | `named`, `moved`, and the `ensures` of `part` and `on_frame` |
| M-4 | `arranged.rs` | `Step`, `allowed`, `after`, `lemma_cut_as_drawn` |
| N-1 | `helper/pending.rs` | `pending_ok`, with `nothing_lost` and `written`; `accepted` for what is refused |
| N-2 | `helper/pending.rs` | `due`, `ready`, `given`, and the `ensures` of `take` and `published` |
| N-3 | `helper/pending.rs` | `held`, `held_since`, `carries`, and `given` |

How it expresses the words:

- **The section's pixels** are a record for the proofs (`PendingView::has`). `published` sets it to what the writer writes by its contract. That the writer ran is the caller's word.
- **A picture that comes between `take` and `published`** is not taken for published: only the damage that `take` gave out is dropped, and `written` uses the frame as it was then.
- **More than 256 rectangles** of one output become its whole place, so that the list stays short while nothing can be published. N-1 allows damage that is too large, never too small.
- **Whether a picture is black** is decided inside (`black`). The caller only says that it is the first one of a duplication.
- The contracts of private functions are not part of the approval.

**What stays outside, and is tested:**

- the calls between these parts: that the writer is given what N-2 gives out, under the mutex; that a publish is reported as done only if the writer ran; that every `Arranged` and `Section` goes through the code of M-1 and M-2;
- the hub: that it takes the frame and the places of one event under one lock, and each connection its part and its frame in one step;
- that the reader and the creation of a section (`source.rs`, in `utsushi`) keep the contracts of `ArrangedSection` and `MakeSection`: that crate is not checked by Verus, as with the traits of ADR-019;
- which index an output gets, and that the heartbeat stands still if any capture thread does (§6);
- that the helper maps pointer positions by the new places only from the first publish of an arrangement on. Until then the client sees the frame before. What is under way at that moment is reading 43.

**If the proofs hold up stage 6**, M and N may follow it, with the Owner's approval. The structure above is made in stage 6 in any case, so that no code is written twice.

## 10. Before the hardware tests (pull request 2)

**Approved by the Owner on 2026-12-26.** The formal text for the work of the [instruction](../instructions/p3.md), "Between stages 6 and 7", pull request 2. Five of its seven items change code that runs; they are §10.1 to §10.5. §10.6 changes comments only. The seventh, the stronger text of the supervisor, changes no code that runs and follows separately.

Verus proves §10.1 to §10.4, without a proof escape. §10.5 has no proof but a test. The [report](stage-6b-report.md) says how the callers in `utsushi` use them.

Verus does not check `utsushi`, so a `requires` that a caller there has to keep is only a comment. The new types therefore ask nothing of their callers but `wf`, and every value has that: the fields are private, `new` establishes it, and every method keeps it. What does not fit changes nothing, and the result says so. `lemma_wf` of `Incoming` and of `Listeners` states that `wf` gives `incoming_ok` and `listeners_ok`.

### 10.1 C-4: reading the control pipe

*After each read, the bytes taken from the pipe are exactly the encodings of the messages handed over, in order. What is kept is less than one message, and never a complete one. So the buffer never holds more than one message and one read.*

New file `utsushi-ipc/src/control/stream.rs`. `run_reader` keeps the loop: it reads at most `MAX_PIPE_READ` bytes, calls `receive`, and ends when that says so.

```rust
/// The most bytes that the thread asks of the pipe at once.
pub const MAX_PIPE_READ: usize = 65536;

/// The messages of one direction.
pub trait PipeMessage: Sized {
    spec fn encoding(self) -> Seq<u8>;

    spec fn valid(self) -> bool;

    /// Every message has a header.
    proof fn not_empty(self)
        ensures
            self.encoding().len() >= FRAME_HEADER,
    ;

    /// C-2, and C-3 as far as it is needed here.
    fn decode(buf: &[u8]) -> (r: Decoded<Self>)
        ensures
            match r {
                Decoded::Message(m, n) => {
                    &&& 1 <= n <= buf.len()
                    &&& buf@.subrange(0, n as int) == m.encoding()
                    &&& m.valid()
                },
                Decoded::NeedMore(k) => buf.len() < k <= MAX_CONTROL_MESSAGE,
                Decoded::Invalid(_) => true,
            },
            // Only if no complete message is there.
            !(r is Message) ==> forall|m: Self|
                m.valid() && (#[trigger] m.encoding()).len() <= buf.len() ==> buf@.subrange(
                    0,
                    m.encoding().len() as int,
                ) != m.encoding(),
            // Refused only if no message begins with these bytes.
            r is Invalid ==> forall|m: Self|
                m.valid() && buf.len() <= (#[trigger] m.encoding()).len() ==> m.encoding().subrange(
                    0,
                    buf.len() as int,
                ) != buf@,
    ;
}

/// Where the messages go.
pub trait Deliver<M> {
    /// Every message handed over so far, the refused one too.
    spec fn delivered(&self) -> Seq<M>;

    /// No message was refused.
    spec fn open(&self) -> bool;

    /// Must not wait. `false`: there is no room, and the message is refused.
    fn deliver(&mut self, message: M) -> (r: bool)
        ensures
            final(self).delivered() == old(self).delivered().push(message),
            final(self).open() == (old(self).open() && r),
    ;
}

/// Why nothing more is taken from the pipe.
pub enum Stop {
    /// The bytes after the last message are not a message.
    Invalid(InvalidReason),
    /// The last message was refused.
    Refused,
}

/// A complete message is at the start of `bytes`.
pub open spec fn starts_with_message<M: PipeMessage>(bytes: Seq<u8>) -> bool {
    exists|m: M|
        m.valid() && (#[trigger] m.encoding()).len() <= bytes.len() && bytes.subrange(
            0,
            m.encoding().len() as int,
        ) == m.encoding()
}

/// `bytes` are the first bytes of a message, and not all of it.
pub open spec fn begins_message<M: PipeMessage>(bytes: Seq<u8>) -> bool {
    exists|m: M|
        m.valid() && bytes.len() <= (#[trigger] m.encoding()).len() && m.encoding().subrange(
            0,
            bytes.len() as int,
        ) == bytes
}

/// The encodings of `messages`, one after another.
pub open spec fn encodings<M: PipeMessage>(messages: Seq<M>) -> Seq<u8>
    decreases messages.len(),
{
    if messages.len() == 0 {
        Seq::empty()
    } else {
        encodings(messages.drop_last()) + messages.last().encoding()
    }
}

pub struct IncomingView<M> {
    /// Every byte read so far.
    pub read: Seq<u8>,
    /// Every message handed over so far.
    pub messages: Seq<M>,
    /// The bytes kept.
    pub buffer: Seq<u8>,
    pub stopped: Option<Stop>,
}

/// C-4, after every read.
pub open spec fn incoming_ok<M: PipeMessage>(s: IncomingView<M>) -> bool {
    // The bytes taken are exactly the messages handed over, in order.
    &&& s.read == encodings(s.messages) + s.buffer
    &&& forall|i: int| 0 <= i < s.messages.len() ==> (#[trigger] s.messages[i]).valid()
    // What is kept is less than one message, and none that is complete is kept.
    // So during a read there is never more than one message and that read.
    &&& s.stopped is None ==> s.buffer.len() < MAX_CONTROL_MESSAGE && !starts_with_message::<M>(s.buffer)
    &&& s.stopped matches Some(Stop::Invalid(_)) ==> !starts_with_message::<M>(s.buffer)
        && !begins_message::<M>(s.buffer)
}

impl<M: PipeMessage> Incoming<M> {
    pub fn new() -> (r: Self)
        ensures
            r.wf(),
            r@.read == Seq::<u8>::empty(),
            r@.messages == Seq::<M>::empty(),
            r@.stopped is None,

    /// Takes one read, and hands over every message that is complete now. Once
    /// it has stopped it takes nothing more.
    pub fn receive<D: Deliver<M>>(&mut self, data: &[u8], to: &mut D) -> (r: Option<Stop>)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            r == final(self)@.stopped,
            old(self)@.stopped is Some ==> final(self)@ == old(self)@ && final(to).delivered() == old(
                to,
            ).delivered() && final(to).open() == old(to).open(),
            old(self)@.stopped is None ==> {
                &&& final(self)@.read == old(self)@.read + data@
                &&& exists|new: Seq<M>|
                    final(self)@.messages == old(self)@.messages + new && #[trigger] (old(to).delivered()
                        + new) == final(to).delivered()
                &&& old(to).open() ==> (r == Some(Stop::Refused) <==> !final(to).open())
            },

    /// No byte of an unfinished message is kept. When the pipe has closed: it
    /// did not close in the middle of a message.
    pub fn at_a_boundary(&self) -> (r: bool)
        ensures
            r == (self@.buffer.len() == 0),
}
```

`HelperMessage` and `ServiceMessage` implement `PipeMessage` with their present encodings, validity and decoders.

**Added to approved text** (`control/decode.rs`). C-1 to C-3 as they are allow a decoder to answer `Invalid` for the first half of a good message, which would end a healthy helper. The code does not do this. `decode_helper_message` gets, and `decode_service_message` likewise:

```rust
// *Added* for C-4: refused only if no message within the limits begins
// with these bytes.
r is Invalid ==> forall|m: HelperMessage|
    helper_valid(m) && buf.len() <= (#[trigger] helper_encoding(m)).len() ==> helper_encoding(
        m,
    ).subrange(0, buf.len() as int) != buf@,
```

- **Stronger than P-6**: a complete message is never kept. Without this, a reader that hands over nothing until the buffer is full would pass. The messages are also handed over inside the verified code, so their order is part of the text.
- **Not said**: that `receive` stops at the first byte that shows an invalid message. It could wait for more, but for less than one message. C-2 says it of the decoder for an undefined type and a length over the limit.
- **Outside**: that the bytes given to `receive` are those that the pipe gave, and that the loop goes on. It need not end, so it cannot be verified (as with `Supervisor::step`).

### 10.2 D-4: one guess for each delay

*However many connections a source opens, at most one of them at a time may be sent a challenge and be answered. When it may, each failure of the source that still counts lies back at least the delay for all of them together.*

New file `utsushi-rfb/src/guess.rs`. `Guesses` takes the place of the tracker and the gates in `net/server.rs`. A connection sends the challenge only while it has a `Turn`.

```rust
/// The right to send one challenge. It cannot be copied, and every way to end it
/// consumes it.
pub struct Turn {
    source: Source,
}

/// What [`Guesses::enter`] answers.
pub enum Entered {
    /// The challenge may be sent now.
    Turn(Turn),
    /// Not before this time.
    NotBefore(u64),
    /// Another connection of the source has the turn.
    Busy,
}

/// One call, for D-4.
pub enum Call {
    /// `turn`: the answer was [`Entered::Turn`].
    Enter { source: Source, now: u64, turn: bool },
    Failed { source: Source, now: u64 },
    Succeeded { source: Source },
    Left { source: Source },
}

pub struct GuessesView {
    /// The failure times of each source, empty for one without.
    pub times: spec_fn(Source) -> Seq<u64>,
    pub trusted: spec_fn(Source) -> bool,
    /// The sources with a turn. A trusted source needs none.
    pub open: spec_fn(Source) -> bool,
    /// How many sources the tracker holds (D-3).
    pub sources: nat,
}

/// Another source keeps its failures, or is forgotten because the tracker was
/// full.
pub open spec fn kept_or_forgotten(a: GuessesView, b: GuessesView, x: Source) -> bool {
    (b.times)(x) == (a.times)(x) || ((b.times)(x) == Seq::<u64>::empty() && a.sources
        == MAX_SOURCES)
}

/// What each call does.
pub open spec fn guess_step(a: GuessesView, call: Call, b: GuessesView) -> bool {
    &&& forall|x: Source| #[trigger] (b.trusted)(x) == (a.trusted)(x)
    &&& match call {
        Call::Enter { source, now, turn } => {
            &&& forall|x: Source| #[trigger] (b.times)(x) == (a.times)(x)
            &&& turn && !(a.trusted)(source) ==> {
                &&& !(a.open)(source)
                // At the end of the clock nothing can be later.
                &&& not_before_spec((a.times)(source), now) <= now || now == u64::MAX
            }
            &&& forall|x: Source| #[trigger] (b.open)(x) == ((a.open)(x) || (x == source && turn
                && !(a.trusted)(source)))
        },
        Call::Failed { source, now } => {
            &&& forall|x: Source| #[trigger] (b.open)(x) == ((a.open)(x) && x != source)
            &&& !(a.trusted)(source) ==> failure_added((a.times)(source), now, (b.times)(source))
            &&& forall|x: Source| x != source ==> #[trigger] kept_or_forgotten(a, b, x)
        },
        Call::Succeeded { source } => {
            &&& forall|x: Source| #[trigger] (b.open)(x) == ((a.open)(x) && x != source)
            &&& (b.times)(source) == Seq::<u64>::empty()
            &&& forall|x: Source| x != source ==> #[trigger] (b.times)(x) == (a.times)(x)
        },
        Call::Left { source } => {
            &&& forall|x: Source| #[trigger] (b.open)(x) == ((a.open)(x) && x != source)
            &&& forall|x: Source| #[trigger] (b.times)(x) == (a.times)(x)
        },
    }
}

impl Guesses {
    #[verus_spec(r =>
        ensures
            r.wf(),
            forall|s: Source| #[trigger] (r@.times)(s) == Seq::<u64>::empty(),
            forall|s: Source| !#[trigger] (r@.open)(s),
            forall|s: Source| #[trigger] (r@.trusted)(s) <==> trusted@.contains(s),
    )]
    pub fn new(trusted: Vec<Source>) -> Self;

    /// A connection of `source` asks for the challenge. A trusted source gets a
    /// turn each time.
    #[verus_spec(r =>
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            guess_step(old(self)@, Call::Enter { source, now, turn: r is Turn }, final(self)@),
            match r {
                Entered::Turn(turn) => turn.source() == source,
                Entered::NotBefore(t) => {
                    &&& !(old(self)@.trusted)(source) && !(old(self)@.open)(source)
                    &&& now < t
                    &&& t == if not_before_spec((old(self)@.times)(source), now) <= u64::MAX {
                        not_before_spec((old(self)@.times)(source), now)
                    } else {
                        u64::MAX as int
                    }
                },
                Entered::Busy => !(old(self)@.trusted)(source) && (old(self)@.open)(source),
            },
    )]
    pub fn enter(&mut self, source: Source, now: u64) -> Entered;

    /// The client's response was read, and it was wrong.
    #[verus_spec(
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            // D-3
            final(self)@.sources <= MAX_SOURCES,
            guess_step(old(self)@, Call::Failed { source: turn.source(), now }, final(self)@),
    )]
    pub fn failed(&mut self, turn: Turn, now: u64);

    /// The client has authenticated.
    #[verus_spec(
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            guess_step(old(self)@, Call::Succeeded { source: turn.source() }, final(self)@),
    )]
    pub fn succeeded(&mut self, turn: Turn);

    /// The connection ended before its response was read: no guess was made.
    #[verus_spec(
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            guess_step(old(self)@, Call::Left { source: turn.source() }, final(self)@),
    )]
    pub fn left(&mut self, turn: Turn);
}
```

The two theorems, over any sequence of calls:

```rust
/// `states[i]` is the state before `calls[i]`.
pub open spec fn guess_run(states: Seq<GuessesView>, calls: Seq<Call>) -> bool {
    &&& states.len() == calls.len() + 1
    &&& forall|i: int| 0 <= i < calls.len() ==> #[trigger] guess_step(states[i], calls[i], states[i + 1])
}

pub open spec fn takes_turn(call: Call, s: Source) -> bool {
    call matches Call::Enter { source, turn, .. } && source == s && turn
}

/// The guess of `s` has ended.
pub open spec fn ends_turn(call: Call, s: Source) -> bool {
    match call {
        Call::Enter { .. } => false,
        Call::Failed { source, .. } => source == s,
        Call::Succeeded { source } => source == s,
        Call::Left { source } => source == s,
    }
}

/// D-4, one at a time: between two turns of a source, the first has ended.
pub proof fn d4_one_turn_at_a_time(
    states: Seq<GuessesView>,
    calls: Seq<Call>,
    s: Source,
    i: int,
    k: int,
)
    requires
        guess_run(states, calls),
        !(states[0].trusted)(s),
        0 <= i < k < calls.len(),
        takes_turn(calls[i], s),
        takes_turn(calls[k], s),
    ensures
        exists|j: int| i < j < k && ends_turn(#[trigger] calls[j], s),

/// `call` records a failure of `s` that counts at `now`.
pub open spec fn counts(call: Call, s: Source, now: u64) -> bool {
    call matches Call::Failed { source, now: t } && source == s && in_window(t, now)
}

/// How many of the calls from `i` to before `k` record a failure of `s` that
/// counts at `now`.
pub open spec fn failed_guesses(calls: Seq<Call>, s: Source, i: int, k: int, now: u64) -> nat
    decreases k - i,
{
    if k <= i {
        0
    } else {
        failed_guesses(calls, s, i, k - 1, now) + if counts(calls[k - 1], s, now) {
            1nat
        } else {
            0nat
        }
    }
}

/// From call `i` to before `k`, the failures of `s` that count at `now` were not
/// forgotten: neither by a success of its own, nor because the tracker was full.
pub open spec fn remembered(
    states: Seq<GuessesView>,
    calls: Seq<Call>,
    s: Source,
    i: int,
    k: int,
    now: u64,
) -> bool {
    forall|m: int|
        i < m <= k && failed_guesses(calls, s, i, m, now) > 0 ==> (#[trigger] states[m].times)(
            s,
        ).len() > 0
}

/// D-4, the delay: when a source gets a turn, at `now`, each failure of it since
/// call `i` that still counts lies back at least the delay for all of them
/// together.
pub proof fn d4_one_guess_for_each_delay(
    states: Seq<GuessesView>,
    calls: Seq<Call>,
    s: Source,
    i: int,
    j: int,
    k: int,
)
    requires
        guess_run(states, calls),
        !(states[0].trusted)(s),
        0 <= i <= j < k < calls.len(),
        takes_turn(calls[k], s),
        calls[k]->Enter_now < u64::MAX,
        counts(calls[j], s, calls[k]->Enter_now),
        remembered(states, calls, s, i, k, calls[k]->Enter_now),
    ensures
        calls[k]->Enter_now >= calls[j]->Failed_now + delay_ms(
            failed_guesses(calls, s, i, k, calls[k]->Enter_now),
        ),
```

**Added to approved text** (`failure.rs`). The contract of `record_failure` is too weak for D-4. A tracker that keeps only the newest failure of each source meets D-1 to D-3 as they are, and its delay never grows beyond 1 s. The code does not do this; only the text allows it. Nothing is removed or changed.

```rust
/// `new` is `old` with a failure at `now`. The count stops at the most times
/// that are kept, where the delay has long been the longest.
pub open spec fn failure_added(old: Seq<u64>, now: u64, new: Seq<u64>) -> bool {
    &&& latest(new) >= now
    &&& latest(new) >= latest(old)
    &&& forall|later: u64| #[trigger] count_in_window(new, later) >= count_in_window(old, later)
    &&& forall|later: u64|
        in_window(now, later) ==> #[trigger] count_in_window(new, later) >= if count_in_window(
            old,
            later,
        ) < MAX_FAILURES_PER_SOURCE {
            count_in_window(old, later) + 1
        } else {
            MAX_FAILURES_PER_SOURCE as nat
        }
}

// record_failure, added to `ensures`:
// *Added* for D-4: the failure has its own time, and one more
// counts than before.
!old(self).is_trusted(s) ==> failure_added(old(self).times(s), now, final(self).times(s)),
// *Added* for D-4: another source keeps its failures, or is
// forgotten because the tracker was full.
forall|x: Source| #![trigger final(self).times(x)]
    x != s ==> final(self).times(x) == old(self).times(x) || (final(self).times(x)
        == Seq::<u64>::empty() && old(self).source_count() == MAX_SOURCES),

// record_success, added to `ensures`:
// *Added* for D-4.
forall|x: Source| #![trigger final(self).times(x)]
    x != s ==> final(self).times(x) == old(self).times(x),

/// Whether `s` is never recorded.
#[verus_spec(r => ensures r == self.is_trusted(s))]
pub fn trusts(&self, s: Source) -> bool;
```

- **For one listener.** Each listener has its own `Guesses`, as it has its own tracker now. A source has one guess for each delay at each listener. One table for all would let a success at one listener clear the failures at another with a different password.
- **"Remembered"**: a source is forgotten by a success of its own, or when 4096 other sources have failed later (D-3). Somebody with that many addresses has as many guesses without it.
- **A connection that leaves without an answer** has made no guess, and is not delayed.
- **The order stays.** The gates of `net/server.rs` stay too, but only for the order: connections of one source wait in turn, as now, and only the first of them calls `enter`. Without them, all would try at once, and somebody behind the same address could keep a user waiting. D-4 does not depend on them.
- **Outside, and tested**: that `net/handshake.rs` sends no challenge without a `Turn`, calls `failed` when the handshake reports a failed authentication (H-4) and before it answers, and reads the clock under the lock of `Guesses`.

### 10.3 S-4: the registry and the bindings as one value

*The registry and the bindings of all listeners change only together: after every call, S-2 holds for the registry and S-3 for every binding against this registry. The listeners whose clients move are named, each once.*

New file `utsushi-session/src/listeners.rs`. `Listeners` takes the place of `registry` and `bindings` in `State` of `sessions/bindings.rs`. S-1 to S-3 do not change.

```rust
/// A listener whose clients move: its binding went from one entry of the
/// registry to another, or to or from none.
pub struct Moved {
    /// The place of the listener.
    pub listener: usize,
    pub from: Option<Selected>,
    pub to: Option<Selected>,
}

pub struct ListenersView {
    pub registry: RegistryView,
    pub bindings: Seq<BindingView>,
}

/// S-4: the registry holds S-2, and every binding holds S-3 against this
/// registry, not an earlier one.
pub open spec fn listeners_ok(l: ListenersView) -> bool {
    &&& registry_ok(l.registry)
    &&& forall|i: int| 0 <= i < l.bindings.len() ==> binding_ok(#[trigger] l.bindings[i], l.registry)
}

/// The clients of listener `i` move.
pub open spec fn moves(a: Seq<BindingView>, b: Seq<BindingView>, i: int) -> bool {
    key_of(a[i].bound) != key_of(b[i].bound)
}

pub open spec fn moved_of(a: Seq<BindingView>, b: Seq<BindingView>, i: int) -> Moved {
    Moved { listener: i as usize, from: a[i].bound, to: b[i].bound }
}

/// `moved` names exactly the listeners whose clients move, each once.
pub open spec fn all_moved(a: Seq<BindingView>, b: Seq<BindingView>, moved: Seq<Moved>) -> bool {
    &&& forall|k: int|
        0 <= k < moved.len() ==> {
            let i = (#[trigger] moved[k]).listener as int;
            &&& i < a.len()
            &&& moves(a, b, i)
            &&& moved[k] == moved_of(a, b, i)
        }
    &&& forall|i: int|
        0 <= i < a.len() && #[trigger] moves(a, b, i) ==> exists|k: int|
            0 <= k < moved.len() && (#[trigger] moved[k]).listener == i
    &&& forall|j: int, k: int|
        0 <= j < k < moved.len() ==> (#[trigger] moved[j]).listener != (#[trigger] moved[k]).listener
}

/// The registry went from that of `a` to that of `b`: every binding is as S-3
/// asks after a change, and nothing else of it changed.
pub open spec fn all_told(a: ListenersView, b: ListenersView) -> bool {
    &&& b.bindings.len() == a.bindings.len()
    &&& forall|i: int|
        0 <= i < a.bindings.len() ==> after_change(
            a.bindings[i],
            b.registry,
            #[trigger] b.bindings[i],
        )
}

/// Only the binding of listener `i` changed, to `after`.
pub open spec fn only(a: ListenersView, i: int, after: BindingView, b: ListenersView) -> bool {
    b == (ListenersView { bindings: a.bindings.update(i, after), ..a })
}

/// The sessions that get an entry by a reading: interactive, admitted, and
/// without an entry so far.
pub open spec fn arrives(r: RegistryView, reading: Reading, admitted: Seq<u32>, s: u32) -> bool {
    interactive(listed(reading.sessions@), s) && admitted.contains(s) && !has_id(r, s)
}

impl Listeners {
    /// One binding for each listener, in this order.
    #[verus_spec(r =>
        ensures
            r.wf(),
            r@.registry == (RegistryView { entries: Seq::empty(), console: None, next_key: 0 }),
            r@.bindings.len() == listeners@.len(),
            forall|i: int| 0 <= i < listeners@.len() ==> {
                let b = #[trigger] r@.bindings[i];
                b.select == listeners@[i].0@ && b.rebind == listeners@[i].1 && b.clients == 0
            },
    )]
    pub fn new(listeners: Vec<(Vec<Selector>, Rebind)>) -> Self;

    #[verus_spec(r => ensures r@ == self@.registry)]
    pub fn registry(&self) -> &Registry;

    /// The session that the clients of a listener see.
    #[verus_spec(r =>
        ensures
            r == if listener < self@.bindings.len() {
                self@.bindings[listener as int].bound
            } else {
                None
            },
    )]
    pub fn bound(&self, listener: usize) -> Option<Selected>;

    /// The sessions that [`Self::apply`] will give an entry, so that what
    /// belongs to an entry can be made before it is there.
    pub fn arrivals(&self, reading: &Reading, admitted: &Vec<u32>) -> (r: Vec<u32>)
        requires
            self.wf(),
        ensures
            r@.no_duplicates(),
            forall|s: u32| #[trigger] r@.contains(s) <==> arrives(self@.registry, *reading, admitted@, s),

    /// Applies a reading made at `now`, and tells every binding. `None`: nothing
    /// changed, because the keys are used up or `admitted` is longer than the
    /// supervisor ever makes it; the service stops.
    #[verus_spec(r =>
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            r is None ==> admitted@.len() > MAX_HELPERS || old(self)@.registry.next_key > u64::MAX
                - MAX_HELPERS,
            r is None ==> final(self)@ == old(self)@,
            r matches Some(moved) ==> {
                &&& applied(old(self)@.registry, *reading, admitted@, now, final(self)@.registry)
                &&& all_told(old(self)@, final(self)@)
                &&& all_moved(old(self)@.bindings, final(self)@.bindings, moved@)
            },
    )]
    pub fn apply(
        &mut self,
        reading: &Reading,
        admitted: &Vec<u32>,
        now: u64,
    ) -> Option<Vec<Moved>>;

    /// Session `id` has signed out, and its helper has exited: its entry ends.
    #[verus_spec(r =>
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            removed(old(self)@.registry, id, final(self)@.registry),
            all_told(old(self)@, final(self)@),
            all_moved(old(self)@.bindings, final(self)@.bindings, r@),
    )]
    pub fn signed_out(&mut self, id: u32) -> Vec<Moved>;

    /// A client of a listener has connected. `false`: there is no such
    /// listener, or its count is full, and nothing changed.
    #[verus_spec(r =>
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            r <==> listener < old(self)@.bindings.len() && old(self)@.bindings[listener as int].clients
                < usize::MAX,
            !r ==> final(self)@ == old(self)@,
            r ==> {
                let after = final(self)@.bindings[listener as int];
                &&& only(old(self)@, listener as int, after, final(self)@)
                &&& after_open(old(self)@.bindings[listener as int], old(self)@.registry, after)
            },
    )]
    pub fn opened(&mut self, listener: usize) -> bool;

    /// A client of a listener has left. `false`: it had none, and nothing
    /// changed.
    #[verus_spec(r =>
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            r <==> listener < old(self)@.bindings.len() && old(self)@.bindings[listener as int].clients
                > 0,
            !r ==> final(self)@ == old(self)@,
            r ==> {
                let after = final(self)@.bindings[listener as int];
                &&& only(old(self)@, listener as int, after, final(self)@)
                &&& after_close(old(self)@.bindings[listener as int], after)
            },
    )]
    pub fn closed(&mut self, listener: usize) -> bool;
}
```

- **The first rule of the comment in `bindings.rs`** (the registry changes only in `install`) is no longer needed: `apply` changes the registry itself, under the lock. Today a copy is changed outside the lock and put back.
- **`arrivals`** is there because the thread of a new session's frame hub is started before the lock is taken. The service starts them for these sessions, then calls `apply`.
- **The second rule** (a binding counts exactly the connections) keeps no `requires` any more: a client too many or too few cannot break S-3. That each connection is counted once stays with `Counted` in `net/server.rs`, which does it by its `Drop`.

### 10.4 L-10: why nothing was collected

*The result tells an abandoned mutex from a failed wait.*

`utsushi-os/src/service/section.rs`, and `shown.rs`, approved with stage 6, through which it reaches the service:

```diff
--- a/crates/utsushi-os/src/service/section.rs
+++ b/crates/utsushi-os/src/service/section.rs
@@ -161,6 +161,16 @@ pub trait SectionMutex {
 } // verus!
 
-/// One collection under the mutex. `None`: the mutex was abandoned or the wait
-/// failed. Then nothing was read, and the frame is as before (L-10).
+/// Why nothing was collected.
+#[verus_verify]
+#[derive(Clone, Copy, Debug, PartialEq, Eq)]
+pub enum NotCollected {
+    /// The thread of the helper that owned the mutex has ended.
+    Abandoned,
+    /// The wait failed. It says nothing about the helper, which may live.
+    WaitFailed,
+}
+
+/// One collection under the mutex. `Err`: nothing was read, and the frame is as
+/// before (L-10).
 #[verus_spec(r =>
     requires
@@ -178,19 +188,23 @@ pub trait SectionMutex {
             match r {
                 // Every access lies between the wait and the release.
-                Some(_) => final(mutex).calls() == calls.push(
+                Ok(_) => final(mutex).calls() == calls.push(
                     LockCall::Wait { result: Wait::Owned, at: before.len() },
                 ).push(LockCall::Release { at: after.len() }),
-                None => {
+                Err(why) => {
                     &&& after == before
                     &&& final(reader).frame_view() == old(reader).frame_view()
-                    &&& final(mutex).calls() == calls.push(
-                        LockCall::Wait { result: Wait::Abandoned, at: before.len() },
-                    ).push(LockCall::Release { at: before.len() }) || final(mutex).calls()
-                        == calls.push(LockCall::Wait { result: Wait::Failed, at: before.len() })
+                    &&& final(mutex).calls() == match why {
+                        NotCollected::Abandoned => calls.push(
+                            LockCall::Wait { result: Wait::Abandoned, at: before.len() },
+                        ).push(LockCall::Release { at: before.len() }),
+                        NotCollected::WaitFailed => calls.push(
+                            LockCall::Wait { result: Wait::Failed, at: before.len() },
+                        ),
+                    }
                 },
             }
         }),
-        // *Added*: `Some` is a whole collection (I-4, step 3).
-        r is Some && old(section).exact() && in_sync(
+        // *Added*: `Ok` is a whole collection (I-4, step 3).
+        r is Ok && old(section).exact() && in_sync(
             old(reader).layout_spec().size_spec(),
             old(reader).frame_view(),
@@ -206,16 +220,16 @@ pub fn collect_locked<L: SectionMutex, M: SectionMemory>(
     section: &mut M,
     reader: &mut SectionReader,
-) -> Option<Collection> {
+) -> Result<Collection, NotCollected> {
     match mutex.wait(section) {
         Wait::Owned => {
             let c = reader.collect(section);
             mutex.release(section);
-            Some(c)
+            Ok(c)
         }
         Wait::Abandoned => {
             mutex.release(section);
-            None
+            Err(NotCollected::Abandoned)
         }
-        Wait::Failed => None,
+        Wait::Failed => Err(NotCollected::WaitFailed),
     }
 }
```

```diff
--- a/crates/utsushi-os/src/service/shown.rs
+++ b/crates/utsushi-os/src/service/shown.rs
@@ -2,4 +2,5 @@
 //! is cut.
 
+use super::section::NotCollected;
 use utsushi_fb::rect::*;
 use utsushi_ipc::reader::{CollectedDamage, Collection};
@@ -14,7 +15,6 @@ pub trait ArrangedSection {
     spec fn made_for(&self) -> (u32, FrameSize);
 
-    /// Collects under the mutex (L-10). `None`: the mutex was abandoned or the
-    /// wait failed.
-    fn collect(&mut self) -> (r: Option<Collection>)
+    /// Collects under the mutex (L-10).
+    fn collect(&mut self) -> (r: Result<Collection, NotCollected>)
         ensures
             final(self).made_for() == old(self).made_for(),
@@ -77,6 +77,6 @@ pub enum Signal {
     /// These have.
     Rects(Vec<Rect>),
-    /// The section could not be collected from.
-    Lost,
+    /// The section could not be collected from, for this reason (L-10).
+    Lost(NotCollected),
 }
 
@@ -273,5 +273,5 @@ impl<S: ArrangedSection> Sections<S> {
                     Signal::Full | Signal::Rects(_) => after == before && before.next is None
                         && before.shown is Some,
-                    Signal::Lost => after.next is None && after.shown == detached(before.shown),
+                    Signal::Lost(_) => after.next is None && after.shown == detached(before.shown),
                 }
             }),
```

M-2 does not change. **Both cases still end the helper** with `Fault::NoSection`; only the line in the log tells them apart. An abandoned mutex means that the thread that owned it has ended, not that the process has.

### 10.5 Folded names

No property. A name of a user or a domain gets a type of its own, `Folded`, with private contents. `Folded::new` is the only function that makes one from a text, so the configuration (`Selector::RdpUser`) and the reading of the session list (`User`) both have to use it. It replaces `fold_name`.

```rust
/// A name in the form in which names are compared, without regard to case. Only
/// [`Folded::new`] makes one from a text (`fold.rs`), so the configuration and
/// the reading of the session list cannot fold differently, or not at all.
pub struct Folded {
    /* private to the crate */ chars: Vec<char>,
}

impl View for Folded { type V = Seq<char>; /* closed */ }

// fold.rs, not verified
impl Folded {
    /// `str::to_lowercase`.
    pub fn new(name: &str) -> Self;

    pub fn is_empty(&self) -> bool;
}
```

In `User`, `Selector::RdpUser` and `user_matches`, `Vec<char>` becomes `Folded`. The bodies of the `open spec fn`s stay word for word.

Verus does not know `str::to_lowercase`. `Folded::new` therefore stands in a file of its own, `utsushi-session/src/fold.rs`, with an entry in `verus-coverage-allowlist.txt`. That is no proof escape: no proof uses anything about it. The comparison stays that of `str::to_lowercase`: `ß` and `SS`, for example, differ. A test covers every character there is: folding twice changes nothing, ASCII is folded as expected, and only `Σ` is folded according to the characters around it.

### 10.6 What `Exited` says (comments of `service/os.rs`)

The instruction asks for "everything the helper sent has been read". That is not always so, also apart from the 5 s: the reader stops at a message that is invalid, or that finds its queue full, and leaves the rest. What the service relies on is that nothing of the helper is read *after* its exit was reported, and that its `Hello`, the first message, has been read if it came. The comments now say:

```rust
/// Helper `id`'s process has exited. The thread that reads its pipe has ended
/// before this comes, so nothing that the helper sent is read afterwards. It
/// has read everything, unless it stopped at a message that was invalid or found
/// its queue full, or a read failed.
///
/// The one exception: a reader that has not ended 5 s after the exit is not
/// waited for any longer (another process has a handle to the pipe). It may then
/// still read. This is logged as an error.
Event::Exited { id: u64, code: u32 }

/// Helper `id` has exited: input for its session goes nowhere until the next
/// one. What has been read of it is as [`Event::Exited`] says.
News::Exited { id: u64, session: u32, code: u32 }
```

If the exception hides a `Hello`, the next helper gets the `ReleaseAll` that this one had carried out (`helper/sink.rs`): some releases are sent twice.

## 11. The supervisor keeps its slots (stronger text)

**Approved by the Owner on 2026-12-26.** The formal text for the last row of the work in the [instruction](../instructions/p3.md), "Between stages 6 and 7", pull request 2: *a slot is kept as long as its session is in the list*. The Owner asked for a second point on 2026-12-26: *no start is said to have failed that was not tried*. No code that runs changes.

The whole crate is proved against this text: 516 items, without a proof escape, also at 40 % of the default resource limit.

### 11.1 In words

1. *In one turn of the supervisor, a session that is in the list all the time keeps its slot. Its restart state afterwards is the one before, changed only by what its follower was told of what happened.*
2. *A start that waits is not made before its time.*
3. *A follower is told of no more failed starts than calls to Windows failed in that turn.*

"All the time" means: in the list in use before the turn, and in every reading that the turn made. A reading that failed leaves the list as it was. It counts as a failed call, since no start is allowed after it (§5.3). A session that is signing out is an exception to 3: no start is allowed in it, so none needs to have been tried.

### 11.2 What it excludes

| A supervisor that | Until now | With this text |
|---|---|---|
| forgets each slot without a helper, and so each back-off (§5.5) | passes | Fails: no run leads from the old state to a new one |
| says that a start failed without having tried it | passes | Fails: `failures`, unless a call failed in that turn |
| starts a helper before its back-off has passed | passes: `follower_step` does not forbid it | Fails: `on_time` |
| tells a follower of a logoff that did not happen, which undoes the back-off of the last 3 s | passes | Fails: the inputs have to be the reports of the event |
| does not pass on a logoff or a fault | passes | Fails, for the same reason |

The first three were checked by proof, for a session that waits for its start:

- If no event was reported and less than 60 s passed, a delay of 8 s cannot be the first delay of 1 s afterwards.
- If no event was reported and no call failed, the session gets its helper or waits as before, with the same delay. With one failed call this cannot be proved, as it should be.
- No run, whatever was reported, leads to a helper that runs before the start was due.

### 11.3 The text

**`World` and the calls** (`service/os.rs`). The new fields are ghost: they exist only in the proofs. `readings` and `events` let the text speak of all that a turn read and received; `sessions` and `reading` do not, since a turn can read more than once. `refused` grows only when a call fails, so the supervisor cannot make it grow. *Changed*: a call of a start that fails left `World` as it was, and now adds one to `refused`.

```diff
@@ -148,6 +148,13 @@ pub struct World {
     pub failed: bool,
     /// What the last reading that did not fail gave.
     pub sessions: Seq<Listed>,
+    /// Every reading so far that did not fail, oldest first.
+    pub readings: Seq<Seq<Listed>>,
+    /// Every event received so far, oldest first.
+    pub events: Seq<Event>,
+    /// How many calls have failed so far that a start needs: those of
+    /// `spawn`, and the reading of the session list.
+    pub refused: nat,
     /// Until when the last wait was to last.
     pub waited_until: Millis,
     /// [`Event::Stop`] has arrived, or the service has decided to stop.
@@ -236,6 +243,10 @@ pub open spec fn received(w: World, event: Option<Event>, until: Millis) -> Worl
     World {
         reading: None,
         waited_until: until,
+        events: match event {
+            Some(e) => w.events.push(e),
+            None => w.events,
+        },
         stopping: w.stopping || event == Some(Event::Stop),
         processes: match event {
             Some(Event::Exited { id, .. }) => w.processes.insert(
@@ -265,6 +276,11 @@ pub open spec fn job_closed(w: World, job: int) -> World {
     }
 }
 
+/// `w` after a call failed that a start needs.
+pub open spec fn refusal(w: World) -> World {
+    World { refused: w.refused + 1, ..w }
+}
+
 /// The new handle `h`, not inheritable.
 pub open spec fn handle_created(before: World, after: World, h: int) -> bool {
     &&& !before.handles.dom().contains(h)
@@ -344,12 +360,14 @@ pub trait ServiceOs: Sized {
                     last_reading: Some(old(self).world().now),
                     failed: false,
                     sessions: listed(reading.sessions@),
+                    readings: old(self).world().readings.push(listed(reading.sessions@)),
                     ..old(self).world()
                 }),
                 Err(_) => final(self).world() == (World {
                     reading: None,
                     last_reading: Some(old(self).world().now),
                     failed: true,
+                    refused: old(self).world().refused + 1,
                     ..old(self).world()
                 }),
             },
@@ -375,7 +393,7 @@ pub trait ServiceOs: Sized {
         ensures
             match r {
                 Ok(h) => handle_created(old(self).world(), final(self).world(), Self::handle_id(&h)),
-                Err(_) => final(self).world() == old(self).world(),
+                Err(_) => final(self).world() == refusal(old(self).world()),
             },
     ;
 
@@ -384,7 +402,7 @@ pub trait ServiceOs: Sized {
         ensures
             match r {
                 Ok(h) => handle_created(old(self).world(), final(self).world(), Self::handle_id(&h)),
-                Err(_) => final(self).world() == old(self).world(),
+                Err(_) => final(self).world() == refusal(old(self).world()),
             },
     ;
 
@@ -402,7 +420,7 @@ pub trait ServiceOs: Sized {
                         ..before
                     })
                 },
-                Err(_) => final(self).world() == old(self).world(),
+                Err(_) => final(self).world() == refusal(old(self).world()),
             },
     ;
 
@@ -419,7 +437,7 @@ pub trait ServiceOs: Sized {
                     handles: old(self).world().handles.insert(Self::handle_id(handle), inheritable),
                     ..old(self).world()
                 }),
-                Err(_) => final(self).world() == old(self).world(),
+                Err(_) => final(self).world() == refusal(old(self).world()),
             },
     ;
 
@@ -438,8 +456,11 @@ pub trait ServiceOs: Sized {
     /// `TokenSessionId`.
     fn session_token(&mut self, session: u32) -> (r: Result<Self::Token, OsError>)
         ensures
-            final(self).world() == old(self).world(),
-            r matches Ok(t) ==> Self::token_session(&t) == session,
+            match r {
+                Ok(t) => final(self).world() == old(self).world() && Self::token_session(&t)
+                    == session,
+                Err(_) => final(self).world() == refusal(old(self).world()),
+            },
     ;
 
     /// `CreateJobObjectW` and `SetInformationJobObject` with
@@ -457,7 +478,7 @@ pub trait ServiceOs: Sized {
                         ..old(self).world()
                     })
                 },
-                Err(_) => final(self).world() == old(self).world(),
+                Err(_) => final(self).world() == refusal(old(self).world()),
             },
     ;
 
@@ -506,7 +527,7 @@ pub trait ServiceOs: Sized {
                         ..old(self).world()
                     })
                 },
-                Err(_) => final(self).world() == old(self).world(),
+                Err(_) => final(self).world() == refusal(old(self).world()),
             },
     ;
 
@@ -535,7 +556,7 @@ pub trait ServiceOs: Sized {
                         ..w
                     })
                 },
-                Err(_) => final(self).world() == old(self).world(),
+                Err(_) => final(self).world() == refusal(old(self).world()),
             },
     ;
 
@@ -554,7 +575,11 @@ pub trait ServiceOs: Sized {
             old(self).world().processes.dom().contains(Self::process_id(process)),
             !old(self).world().processes[Self::process_id(process)].resumed,
         ensures
-            final(self).world() == old(self).world(),
+            final(self).world() == if r is Ok {
+                old(self).world()
+            } else {
+                refusal(old(self).world())
+            },
     ;
 
     /// `ResumeThread`. "If the function fails, the return value is (DWORD) -1."
@@ -573,7 +598,7 @@ pub trait ServiceOs: Sized {
                         ..w
                     })
                 },
-                Err(_) => final(self).world() == old(self).world(),
+                Err(_) => final(self).world() == refusal(old(self).world()),
             },
     ;
 
```

**Added to `spawn`** (`service/spawn.rs`): it fails only if a call failed.

```diff
@@ -73,6 +73,8 @@ pub open spec fn start_undone(before: World, after: World, id: u64) -> bool {
             Err(_) => {
                 &&& start_undone(old(os).world(), final(os).world(), id)
                 &&& l5_no_helper_in(final(os).world(), session)
+                // Not without a call that failed.
+                &&& old(os).world().refused < final(os).world().refused
             },
         },
         // Nothing else changes but the handles.
@@ -80,8 +82,10 @@ pub open spec fn start_undone(before: World, after: World, id: u64) -> bool {
             processes: final(os).world().processes,
             jobs: final(os).world().jobs,
             handles: final(os).world().handles,
+            refused: final(os).world().refused,
             ..old(os).world()
         }),
+        old(os).world().refused <= final(os).world().refused,
 )]
 pub fn spawn<O: ServiceOs>(os: &mut O, id: u64, session: u32) -> Result<Helper<O>, OsError> {
     let mutex = match os.create_mutex() {
```

**Added to `Follower::handle`** (`service/follower.rs`, text of P2). Nothing is removed or changed.

```diff
@@ -345,6 +345,13 @@ pub open spec fn follower_step(
         == a.provisional
 }
 
+/// L-8: a pending start is not made before its time, whatever the input, unless
+/// the console goes to another session.
+pub open spec fn on_time(a: FollowerView, now: Millis, b: FollowerView) -> bool {
+    a.state matches State::Waiting { until } ==> b.state is Running && b.console == a.console
+        ==> until <= now
+}
+
 /// L-8, "a sign-out exit is not counted", whichever of the exits and the
 /// notification comes first: over any run of inputs that ends with a sign-out,
 /// in which every exit came at most 3 s before the end, the delay does not
@@ -477,6 +484,7 @@ impl Follower {
         ensures
             follower_ok(final(self)@, now),
             follower_step(old(self)@, now, input, final(self)@, r@),
+            on_time(old(self)@, now, final(self)@),
     )]
     pub fn handle(&mut self, now: Millis, input: Input) -> Vec<Action> {
         proof! { lemma_recent(self@, now);
```

**New in `service/supervisor.rs`**:

```rust
/// What a follower was told from one moment to a later one. `states[i]` is the
/// state before `inputs[i]`, which it was told at `times[i]`.
pub struct Run {
    pub states: Seq<FollowerView>,
    pub times: Seq<Millis>,
    pub inputs: Seq<Input>,
    pub actions: Seq<Seq<Action>>,
}

/// The input says that something happened in the session or to its helper. The
/// others come from the session list, the clock and the supervisor's own starts.
pub open spec fn is_report(input: Input) -> bool {
    input is Logon || input is Logoff || input is Exited || input is Fault
}

/// Input `i` had the effect that [`Follower::handle`] ensures.
pub open spec fn handled(r: Run, i: int) -> bool {
    &&& follower_ok(r.states[i + 1], r.times[i])
    &&& follower_step(r.states[i], r.times[i], r.inputs[i], r.states[i + 1], r.actions[i])
    &&& on_time(r.states[i], r.times[i], r.states[i + 1])
}

/// How many of the first `n` inputs said that a start had failed, while the
/// session was not signing out. In one that is, no start is allowed.
pub open spec fn failures(r: Run, n: int) -> int
    decreases n,
{
    if n <= 0 {
        0
    } else {
        failures(r, n - 1) + if r.inputs[n - 1] is StartFailed && !marked(
            r.states[n - 1],
            r.times[n - 1],
        ) {
            1int
        } else {
            0
        }
    }
}

/// `r` is a run of the follower of `session`, between `from` and `to`, while the
/// list has the session. It was told of the events `reports`, and of no other,
/// and of `refused` failed starts at most.
pub open spec fn run_of(
    r: Run,
    session: u32,
    from: Millis,
    to: Millis,
    reports: Seq<Input>,
    refused: int,
) -> bool {
    &&& r.states.len() == r.inputs.len() + 1
    &&& r.times.len() == r.inputs.len()
    &&& r.actions.len() == r.inputs.len()
    &&& from <= to
    &&& forall|i: int| 0 <= i < r.times.len() ==> from <= #[trigger] r.times[i] <= to
    &&& forall|i: int, j: int|
        0 <= i < j < r.times.len() ==> #[trigger] r.times[i] <= #[trigger] r.times[j]
    &&& forall|i: int| 0 <= i < r.inputs.len() ==> #[trigger] handled(r, i)
    &&& forall|i: int|
        0 <= i < r.inputs.len() ==> (#[trigger] r.inputs[i] matches Input::Console(c) ==> c == Some(
            session,
        ))
    &&& r.inputs.filter(|i: Input| is_report(i)) == reports
    &&& failures(r, r.inputs.len() as int) <= refused
}

/// The follower of `session` came from `a` to `b` by such a run.
pub open spec fn reached(
    session: u32,
    a: FollowerView,
    from: Millis,
    b: FollowerView,
    to: Millis,
    reports: Seq<Input>,
    refused: int,
) -> bool {
    exists|r: Run| #[trigger]
        run_of(r, session, from, to, reports, refused) && r.states[0] == a && r.states.last() == b
}

/// Helper `id` ran in `session`.
pub open spec fn ran_in(w: World, id: u64, session: u32) -> bool {
    &&& w.processes.dom().contains(id)
    &&& w.processes[id].session == session
    &&& w.processes[id].resumed
}

/// What the follower of `session` is told of an event beside the list: a logon
/// or logoff of the session, the exit of its helper, and a fault of its helper
/// unless that has exited before. `w` is the world after the event.
pub open spec fn reports(w: World, event: Event, session: u32) -> Seq<Input> {
    match event {
        Event::Session { kind, session: named } => if named != session {
            seq![]
        } else if kind == WTS_SESSION_LOGON {
            seq![Input::Logon(session)]
        } else if kind == WTS_SESSION_LOGOFF {
            seq![Input::Logoff(session)]
        } else {
            seq![]
        },
        Event::Exited { id, .. } => if ran_in(w, id, session) {
            seq![Input::Exited]
        } else {
            seq![]
        },
        Event::Fault { id, fault } => if ran_in(w, id, session) && !w.processes[id].exited {
            seq![Input::Fault(fault)]
        } else {
            seq![]
        },
        Event::Stop => seq![],
    }
}

/// From `v` to `w`, the session was in the list all the time: in the one in use
/// at `v`, and in every reading since.
pub open spec fn stays(v: World, w: World, session: u32) -> bool {
    &&& interactive(v.sessions, session)
    &&& forall|k: int|
        v.readings.len() <= k < w.readings.len() ==> interactive(#[trigger] w.readings[k], session)
}

/// L-8: one turn, from `a` to `b`, received one event at most. Every session
/// that was in the list all the time still has its slot, and its restart state
/// is the one it had, changed only by what the follower was told since: of the
/// event, if that was about it, and of nothing else that happened. It was told
/// of no more failed starts than calls failed in this turn.
pub open spec fn slots_kept(a: SupervisorView, v: World, b: SupervisorView, w: World) -> bool {
    &&& w.events == v.events || w.events == v.events.push(w.events.last())
    &&& forall|i: int|
        0 <= i < a.slots.len() && stays(v, w, (#[trigger] a.slots[i]).session) ==> exists|j: int|
            0 <= j < b.slots.len() && (#[trigger] b.slots[j]).session == a.slots[i].session
                && reached(
                a.slots[i].session,
                a.slots[i].follower,
                v.now,
                b.slots[j].follower,
                w.now,
                if w.events == v.events {
                    seq![]
                } else {
                    reports(w, w.events.last(), a.slots[i].session)
                },
                w.refused - v.refused,
            )
}
```

**Added to `Supervisor::step`**:

```diff
             !r ==> all_ended(final(os).world()),
+            following(old(self).view(), old(os).world()) && following(
+                final(self).view(),
+                final(os).world(),
+            ) ==> slots_kept(
+                old(self).view(),
+                old(os).world(),
+                final(self).view(),
+                final(os).world(),
+            ),
```

The private functions `start` and `due` ensure their part of this too.

**Two theorems**, so that the text also says something about more than one turn:

```rust
/// L-8, the back-off: in any run, however many turns it takes, a helper that is
/// to start at `until` does not start before.
pub proof fn l8_no_start_before_its_time(
    r: Run,
    session: u32,
    from: Millis,
    to: Millis,
    reports: Seq<Input>,
    refused: int,
    k: int,
    j: int,
)
    requires
        run_of(r, session, from, to, reports, refused),
        0 <= k < j < r.states.len(),
        r.states[k].state is Waiting,
        r.states[k].console == Some(session),
        r.states[j].state is Running,
    ensures
        r.states[k].state matches State::Waiting { until } && until <= r.times[j - 1],
    decreases j - k,
;

/// Two runs, one after the other, are one. So [`slots_kept`] holds over any
/// number of turns.
pub proof fn l8_runs_join(
    session: u32,
    a: FollowerView,
    t0: Millis,
    b: FollowerView,
    t1: Millis,
    c: FollowerView,
    t2: Millis,
    first: Seq<Input>,
    second: Seq<Input>,
    m: int,
    n: int,
)
    requires
        reached(session, a, t0, b, t1, first, m),
        reached(session, b, t1, c, t2, second, n),
    ensures
        reached(session, a, t0, c, t2, first + second, m + n),
;
```

### 11.4 What it still does not say

- **Which session a failed call belongs to.** If a start really failed in one session, the text allows another session to be told of a failed start in the same turn. Most calls of a start do not know the session, so `World` cannot tell them apart.
- **A slot that is new in this turn.** The text does not say what its follower was told in that turn. From the next turn on, everything above holds for it.
- **A session that leaves the list**, even for one reading. Its restart state may end then. That is meant (§5.1).

## 12. Large rectangles (F-9, `utsushi-fb/src/strips.rs`)

Approved by the Owner on 2026-12-26 in words, before the code was written (instruction §4.6). Proved with Verus; no assumption and no proof escape is used.

### 12.1 Why

Check 9 of stage 7 on platform A: with a monitor of 1920 × 1080 beside one of 3840 × 2160, utsushi sent the frame as one Raw rectangle of 49,766,400 bytes. The TigerVNC viewer closed the connection: "requested size of 49766400 bytes exceeds maximum of 33554432 bytes". RFC 6143 and the community specification state no limit for Raw. The choice of 2 MiB is explained in [design](../design.md) §11.

### 12.2 The text

`strips` is what a connection calls on its damage before it writes the update.

```rust
pub open spec fn sizes_of_rfb(size: FrameSize, bytes_per_pixel: u32) -> bool {
    &&& size.width <= 65_535
    &&& size.height <= 65_535
    &&& (bytes_per_pixel == 1 || bytes_per_pixel == 2 || bytes_per_pixel == 4)
}

pub fn strips(rects: &[Rect], size: FrameSize, bytes_per_pixel: u32) -> (r: Vec<Rect>)
    requires
        sizes_of_rfb(size, bytes_per_pixel),
        forall|i: int| 0 <= i < rects@.len() ==> inside_frame(#[trigger] rects@[i], size),
    ensures
        r@.len() <= MAX_STRIPS,
        forall|i: int|
            0 <= i < r@.len() ==> !empty(#[trigger] r@[i]) && inside_frame(r@[i], size)
                && pixel_bytes(r@[i], bytes_per_pixel) <= MAX_STRIP_BYTES,
        forall|px: int, py: int| covered(rects@, px, py) ==> #[trigger] covered(r@, px, py),
        strips_needed(rects@, bytes_per_pixel) <= MAX_STRIPS ==> forall|px: int, py: int| #[trigger]
            covered(r@, px, py) ==> covered(rects@, px, py),
```

The lemma `strips_partition` says that the strips of one rectangle cover exactly its pixels and that no two of them overlap. The definitions (`pixel_bytes`, `strip_rows`, `strip_count`, `strip`, `strips_needed`) are in the file.

### 12.3 What it does not say

- **The caller.** The crate `utsushi` is not checked with Verus. That the damage lies inside the frame, and that the frame has sides of at most 65,535 (the hub cuts it to `MAX_FRAME_DIMENSION`), is checked by reading. The test `a_large_frame_comes_in_strips` runs the whole path.
- **That a rectangle within the limit stays as it is.** Unit tests check it.
- **Memory.** An update is still built as a whole before it is sent.

### 12.4 Evidence with the real viewer

TigerVNC viewer 1.15.0 on Linux, connected to the hub with a synthetic frame of 5760 × 2160: with the strips it shows the picture and stays connected; without them it ends with the message of check 9, with the same number of bytes. This was done once by hand and is not in CI.
