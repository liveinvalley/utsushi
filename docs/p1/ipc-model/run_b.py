#!/usr/bin/env python3
"""Exhaustive runs of model_b with budgets small enough to finish (no state limit hit)."""
import sys
from model_b import explore, B
#            screen resize crash key ping stop start big log rf bigs
CORE   = B(1, 1, 1, 2, 1, 0, 0, 1, 0, 0, 0)   # resize + crash + traffic
FLOOD  = B(1, 1, 0, 3, 1, 0, 0, 1, 1, 0, 0)   # no crash, more traffic to fill queues
STARTS = B(2, 0, 1, 1, 0, 1, 1, 0, 0, 1, 0)   # start/stop/requestfull + crash
which = sys.argv[1]
if which == 'matrix':
    for name, bud in (('CORE', CORE), ('FLOOD', FLOOD), ('STARTS', STARTS)):
        for ack in ('direct', 'queue', 'slot'):
            for pong in ('reader', 'flag'):
                print('[%s]' % name, end=' ')
                explore(ack=ack, pong=pong, Q=1, budget=bud, limit=20_000_000)
elif which == 'variants':
    print('[no flush on helper death]'); explore(ack='slot', pong='flag', flush=False, Q=1, budget=CORE, limit=20_000_000)
    print('[no flush, queue]');          explore(ack='queue', pong='flag', flush=False, Q=1, budget=CORE, limit=20_000_000)
    print('[no generation check]');      explore(ack='slot', pong='flag', gencheck=False, Q=1, budget=CORE, limit=20_000_000)
    print('[no gencheck, no flush]');    explore(ack='slot', pong='flag', gencheck=False, flush=False, Q=1, budget=CORE, limit=20_000_000)
elif which == 'bigger':
    BIG = B(2, 2, 1, 2, 1, 0, 0, 1, 0, 0, 1)
    for ack in ('direct', 'queue', 'slot'):
        print('[BIGGER CAP=3 Q=2]', end=' ')
        explore(ack=ack, pong='flag', CAP=3, Q=2, budget=BIG, limit=20_000_000)
elif which == 'variants2':
    V = B(2, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0)   # two resizes, two crashes, little traffic
    for gc in (True, False):
        for fl in (True, False):
            print('[2 resizes 2 crashes gencheck=%s flush=%s]' % (gc, fl), end=' ')
            explore(ack='slot', pong='flag', gencheck=gc, flush=fl, Q=1, budget=V, limit=20_000_000)
            print('[same, ack=queue]', end=' ')
            explore(ack='queue', pong='flag', gencheck=gc, flush=fl, Q=1, budget=V, limit=20_000_000)
elif which == 'mutants':
    # sanity check of the checker itself: seeded bugs must be found
    print('[mutant: helper keeps token after Published]'); explore(ack='slot', pong='flag', Q=1, budget=CORE, mutant='keeptok')
    print('[mutant: pump uses try_send on the bounded queue and drops on full]'); explore(ack='queue', pong='flag', Q=1, budget=CORE, mutant='tryack')
