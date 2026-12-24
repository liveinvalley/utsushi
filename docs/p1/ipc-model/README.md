# Models of the helper–service transport

Evidence for ADR-007 as amended on 2026-12-24. Two small explicit-state models, explored breadth-first over every interleaving. They were written during the review of the frame transport ([../stage-7-report.md](../stage-7-report.md), "IPC review").

| File | What it models |
|---|---|
| `model_a.py` | The chosen design: a section with a mutex and an event, two pipes, the heartbeat. |
| `model_b.py`, `run_b.py` | The alternative that was not adopted: token passing with `Published` and `Ack` over the pipes. |
| `out_a.txt`, `out_b_matrix.txt`, `out_b_mutants.txt` | Output of the runs below. |

## Run

Python 3, no packages. About 40 s and 30 s in the devcontainer.

```
python3 model_a.py > out_a.txt
python3 run_b.py matrix > out_b_matrix.txt
python3 run_b.py mutants > out_b_mutants.txt
```

`run_b.py` also has the modes `variants`, `variants2` and `bigger` (larger bounds, up to 9.3 million states, several minutes).

## What the models contain

- **Threads.**
  - Service: the frame thread ("pump"), a pipe reader, a pipe writer with a bounded queue, a watchdog.
  - Helper: a capture thread and a pipe reader.
- **Pipes.** FIFO with a small capacity. A write blocks until the message fits. One "big" message fills a pipe; it stands for `CursorShape`.
- **Events from outside.** Screen changes, a resolution change, key and ping messages, and for model A a capture thread that hangs or panics in any state.

## Results the ADR relies on

**Model A:**

| Variant | Result |
|---|---|
| Stale-heartbeat check on the frame thread | 150 stuck states: a helper that hangs while it holds the mutex blocks the frame thread, so the check never runs. |
| The check on a thread of its own | 0 stuck states. |
| A panic that unwinds through a guard which releases the mutex | 1640 states in which the service collects a half-written frame without notice. |
| The panicking thread dies holding the mutex | 0 such states. |
| No failure; the helper's reader writes `Pong` itself and the frame thread puts `Section` into the bounded queue | 1 deadlock, 22 steps, on a resolution change with large messages in transit. |
| Same, with either rule of design §9 | 0 deadlocks. |

**Model B:**

- The token rules are safe: no state where both sides hold the token, none where it is lost.
- The same pipe cycle as in A exists, but on every frame, not only on a resolution change: 369 to 762 deadlock states without the rules, 0 with them.
- Two seeded bugs are found in 3 and 5 steps, so the checks are not vacuous.

## Limits

- No time: nothing about time-outs, pacing or latency.
- Small bounds: pipe capacity 2 or 3, queues 1 or 2, a few events of each kind.
- One capture thread.
- A helper's end and restart is one step.
- Only states with no enabled step are checked for being stuck. There is no fairness or starvation analysis.

The models are evidence for the rules, not a proof of the product. P2 states the rules in its instruction and tests them on real pipes.
