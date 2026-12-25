# P3 specifications

Version 1.2 (2026-12-25). Version 1.1 was approved with P3 stage 1. Stage 3 changed four places of the supervisor's text, with the Owner's approval (§5.5), and moved the new text of `utsushi-os` to its final place.

Version 1.3 (2026-12-25), stage 6: §9, the control message for the places of the outputs. For approval by the Owner. The rest is unchanged.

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

No spaces, and lower case for the fixed words. Names are compared after folding with Rust's `str::to_lowercase`, one function for the file and for the reading. The verified code compares folded names for equality. An empty `select` list stops the service.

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

**What the text does not say**: that a slot is kept from one turn to the next. A supervisor that forgot the slots without a helper in each turn, and so each back-off, would meet it too. The property tests check this (`service/supervisor/tests.rs`).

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
| Supervisor → registry and bindings | On the lock | Held for one computation (S-1 to S-3), with no call to Windows, a pipe or a queue under it. |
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
| L-4, L-5, L-8 | `service/os.rs`, `spawn.rs`, `supervisor.rs` | §5 |
| H-1 | `helper/input.rs` | An item is down exactly while something holds it or its release is still to be tried again (`Injector::ok`). So a refused release cannot be forgotten, and one that Windows took cannot be sent again (`releases_ok`). `retry` sends only releases of refused items. A message tries them first, before its own inputs (`retried_first`). `refusals` replaces `all_taken`, so that the text can speak of one call: if Windows refuses nothing in it, nothing is left to try. *Stronger than P2*: what ends lets go of everything also if Windows refuses, and `end` needs no premise about earlier refusals. P2's theorem across helpers is proved for the new text. |
| H-2, each output | `helper/capture.rs` | P2's text, unchanged |
| H-2, the frame | `helper/outputs.rs` | `arranged`: every place lies inside the frame, in mathematical integers, and the frame is no larger than needed. `Composed::draw`: every pixel that the picture renews is in the damage at its turned place. `composed_ok`: a pixel that no output covers is black. *Added*: the pixels drawn are those of the picture, nothing else changes, and nothing else is damage. |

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
| `Arranged` (helper → service, type 3) | Takes the place of `Resized`. The size of the frame, the place of each output in it, and which one is the primary. `arrangement` is the helper's own count of these messages. |
| `Section` (service → helper, type 1) | *Added* `arrangement`: the `Arranged` that the section was made for |
| `CODEC_VERSION` | 3. A helper with another version is ended, as before. Service and helper are installed together. |

**One generation, one arrangement:**

1. The helper sends `Arranged` before its first picture and whenever the size or any place changes, also if the size of the box stays the same. From then on it publishes nothing until it has the section for it.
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
- an output that is empty or not inside the frame;
- a primary that is not in the list;
- numbers that do not rise from one output to the next.

So the service can cut by any place it has received without a further check. Not refused: outputs that overlap, and a frame larger than its outputs need. Neither can harm the service. `arranged` (H-2) says that the helper's frame is no larger than needed.

**C-1 to C-3** keep their words and their `ensures`. They are proved for the new messages. Rules 1 to 3 are not formal text: they join two processes and code outside Verus. Stage 6 tests them.

### 9.2 Readings

Continues §8.

36. **What a number means**: the outputs are numbered from 0, from left to right by their left edge, and from top to bottom where the left edges are equal. The number does not depend on which output is the primary.
37. **A number is part of the message**, and not the index in the list. When only the primary output is sent (readings 34 and 38), it keeps its number. Otherwise `monitor = 0` would then show another monitor than before.
38. **At most 16 outputs.** With more, the helper does as in reading 34: the primary output only, and a line in the log. One capture thread runs for each output, so there has to be some limit.
39. **The primary output** is the one whose top left corner is the origin of the virtual desktop; if none is, the first in the list. This is P1's rule. There is always one, so `monitor = "primary"` always shows something.
40. **A listener whose number no output has** shows the placeholder, and input to it is dropped, as for a listener bound to no session (instruction §3.3). The binding stays. The output is shown when an arrangement has the number again. The log names the listener, once for each time.
41. **No output at all** (an RDP session without a client) is not an arrangement: the helper sends nothing and the last picture stays (instruction §3.4).
42. **Rotation is not in the message.** The places are upright, and only the helper turns pictures.
43. **A pointer event during a change** can be computed from the old places and carried out by the new ones, for as long as the new section takes. A change of resolution has the same gap today.

### 9.3 The alternatives

| Question | Proposed | Instead | Why not |
|---|---|---|---|
| What a number means | position | the order in which DXGI lists the outputs | "EnumOutputs first returns the output on which the desktop primary is displayed […] then returns other outputs" ([EnumOutputs](https://learn.microsoft.com/en-us/windows/win32/api/dxgi/nf-dxgi-idxgiadapter-enumoutputs)). So 0 would always be the primary, which has a name already, and no page gives the order of the others. The price of position: a monitor added on the left moves the numbers. |
| A number that no output has | placeholder | the primary output | The listener would show a screen that its configuration does not name. |
| | | refuse at the start | The outputs are not known then, and they change. |
| Number of outputs | 16 | 64 | Nothing in the format prevents it: `Arranged` would have at most 1296 bytes. For RDP it cannot be needed: "the maximum allowed is 16" ([TS_UD_CS_MONITOR](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-rdpbcgr/a8029f8e-01e1-4f19-af67-bcad5bdef624)). For a console session, no page read gives a limit. |
| The message | `Arranged` in the place of `Resized` | `Resized` stays, and a second message has the places | Between the two, the service would have a size without places. |

### 9.4 Added to `helper/outputs.rs`

The approved text gives no way to read the size and the places out of an `Arrangement`, so the helper could not fill the message. Added: `Arrangement::size`, `Arrangement::at` and `Composed::arrangement`. Each returns the field of the view of the same name. The approved text there does not change.
