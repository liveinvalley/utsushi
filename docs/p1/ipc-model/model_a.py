#!/usr/bin/env python3
"""Explicit-state explorer for corrected option A (mutex + event + heartbeat).

service: reader thread (h->s pipe -> bounded queue mq -> message event; blocks when mq full),
         pump (WaitForMultipleObjects on frame event / message event; on frame event
               waits INFINITE on the mutex, copies, unlocks; on message: Resized -> must
               send Section through the writer queue), writer thread (wq -> s->h pipe),
         watchdog (heartbeat judge).
helper : capture thread (lock, write, unlock, set event; sends Resized / CursorShape on the
         pipe, never while holding the mutex), reader thread (Ping -> Pong).
Variants
  watchdog: 'pump'   stale-heartbeat check runs in the pump on its wait timeout
            'thread' check runs on a thread that never blocks on mutex, queue or pipe
  pong    : 'reader' helper reader writes Pong itself (can block) / 'flag'
  ctl     : 'queue'  pump enqueues Section to the bounded writer queue (can block) / 'slot'
  panic   : 'unwind' a panic in the capture thread releases the mutex through a guard
            'abandon' the thread dies holding it (or panic=abort): WAIT_ABANDONED
Kill = TerminateProcess; it abandons the mutex and closes the pipes; modelled as
reaching the absorbing state RESTART (which is the intended recovery).
"""
import sys, time
from collections import namedtuple, deque
S = namedtuple('S', 'mx cap dirty pend dmg torn evf h2s s2h mq rd pump wq slot hrd pongs b')
B = namedtuple('B', 'screen resize big key ping hang panic')
RESTART = 'RESTART'

def explore(watchdog='thread', pong='reader', ctl='queue', panic='abandon', CAP=2, Q=1, MQ=1,
            budget=B(2,1,1,2,1,1,1)):
    def size(m): return CAP if m == 'B' else 1
    def room(p, m): return sum(size(x) for x in p) + size(m) <= CAP
    init = S(None, 'idle', False, 0, False, False, False, (), (), (), None, 'wait', (), (), None, 0, budget)
    STALE = ('hung', 'hung_hold', 'dead', 'dead_hold')

    def succ(s):
        if s == RESTART: return []
        out = []; b = s.b
        # ---- environment
        if b.screen: out.append(('env:screen change', 1, s._replace(dirty=True, b=b._replace(screen=b.screen-1))))
        if b.resize and s.cap == 'idle': out.append(('env:resize (capture thread will send Resized)', 1, s._replace(cap=('send','R'), pend=s.pend+1, dirty=True, b=b._replace(resize=b.resize-1))))
        if b.big and s.cap == 'idle': out.append(('env:cursor shape (capture thread will send big)', 1, s._replace(cap=('send','B'), b=b._replace(big=b.big-1))))
        if len(s.wq) < Q:
            if b.key: out.append(('env:Key queued', 1, s._replace(wq=s.wq+('K',), b=b._replace(key=b.key-1))))
            if b.ping: out.append(('env:Ping queued', 1, s._replace(wq=s.wq+('Pi',), b=b._replace(ping=b.ping-1))))
        if b.hang and s.cap not in STALE:
            out.append(('env:capture thread HANGS in state %s' % (s.cap,), 1, s._replace(cap='hung_hold' if s.cap == 'hold' else 'hung', b=b._replace(hang=b.hang-1))))
        if b.panic and s.cap not in STALE:
            nb = b._replace(panic=b.panic-1)
            if s.cap == 'hold':
                if panic == 'unwind': out.append(('env:capture thread PANICS holding mutex; guard releases it', 1, s._replace(cap='dead', mx=None, torn=True, b=nb)))
                else: out.append(('env:capture thread DIES holding mutex (abandoned)', 1, s._replace(cap='dead_hold', mx='ABANDONED', b=nb)))
            else: out.append(('env:capture thread PANICS (not holding)', 1, s._replace(cap='dead', b=nb)))
        # ---- helper capture thread
        if s.cap == 'idle' and s.dirty and s.pend == 0: out.append(('H.capture: wait mutex', 0, s._replace(cap='lockwait')))
        if s.cap == 'lockwait' and s.mx is None: out.append(('H.capture: got mutex', 0, s._replace(cap='hold', mx='H')))
        if s.cap == 'hold': out.append(('H.capture: write+damage, unlock, SetEvent', 0, s._replace(cap='idle', mx=None, dirty=False, dmg=True, evf=True)))
        if isinstance(s.cap, tuple) and room(s.h2s, s.cap[1]): out.append(('H.capture: pipe write %s' % s.cap[1], 0, s._replace(cap='idle', h2s=s.h2s+(s.cap[1],))))
        # ---- helper reader / pong
        if s.hrd == 'Po' and room(s.h2s, 'Po'): out.append(('H.reader: pipe write Pong', 0, s._replace(hrd=None, h2s=s.h2s+('Po',))))
        if s.pongs and room(s.h2s, 'Po'): out.append(('H.writer: pipe write Pong', 0, s._replace(pongs=s.pongs-1, h2s=s.h2s+('Po',))))
        if s.hrd is None and s.s2h:
            m = s.s2h[0]; n = s._replace(s2h=s.s2h[1:])
            if m == 'Pi': n = n._replace(hrd='Po') if pong == 'reader' else n._replace(pongs=n.pongs+1)
            elif m == 'S': n = n._replace(pend=max(0, s.pend-1), dirty=True)
            out.append(('H.reader: read %s' % m, 0, n))
        # ---- service reader thread
        if s.rd is None and s.h2s: out.append(('S.reader: read %s' % s.h2s[0], 0, s._replace(rd=s.h2s[0], h2s=s.h2s[1:])))
        if s.rd is not None and len(s.mq) < MQ: out.append(('S.reader: queue %s, set msg event' % s.rd, 0, s._replace(mq=s.mq+(s.rd,), rd=None)))
        # ---- service pump
        if s.pump == 'wait':
            if s.evf: out.append(('S.pump: frame event -> wait mutex INFINITE', 0, s._replace(pump='lockwait', evf=False)))
            if s.mq:
                m = s.mq[0]
                out.append(('S.pump: take msg %s' % m, 0, s._replace(mq=s.mq[1:], pump=('send','S') if m == 'R' else 'wait')))
        if s.pump == 'lockwait':
            if s.mx is None: out.append(('S.pump: got mutex', 0, s._replace(pump='hold', mx='S')))
            if s.mx == 'ABANDONED': out.append(('S.pump: WAIT_ABANDONED -> terminate helper, restart', 0, RESTART))
        if s.pump == 'hold': out.append(('S.pump: copy out, clear damage, unlock', 0, s._replace(pump='wait', mx=None, dmg=False)))
        if isinstance(s.pump, tuple):
            if ctl == 'queue':
                if len(s.wq) < Q: out.append(('S.pump: enqueue Section', 0, s._replace(wq=s.wq+('S',), pump='wait')))
            else: out.append(('S.pump: slot Section', 0, s._replace(slot=s.slot+('S',), pump='wait')))
        # ---- service writer
        if s.slot:
            if room(s.s2h, 'S'): out.append(('S.writer: pipe write (slot) Section', 0, s._replace(s2h=s.s2h+('S',), slot=s.slot[1:])))
        elif s.wq and room(s.s2h, s.wq[0]): out.append(('S.writer: pipe write %s' % s.wq[0], 0, s._replace(s2h=s.s2h+(s.wq[0],), wq=s.wq[1:])))
        # ---- watchdog: heartbeat counter is stale exactly when the capture thread is hung or dead
        if s.cap in STALE and (watchdog == 'thread' or s.pump == 'wait'):
            out.append(('S.watchdog: stale heartbeat -> terminate helper, restart', 0, RESTART))
        return out

    def blocked(s):
        r = []
        if s.pump != 'wait': r.append('S.pump=%s' % (s.pump,))
        if s.rd is not None: r.append('S.reader blocked on full mq holding %s' % s.rd)
        if s.wq: r.append('S.writer queue=%s' % (s.wq,))
        if s.slot: r.append('S.slot=%s' % (s.slot,))
        if s.cap != 'idle': r.append('H.capture=%s' % (s.cap,))
        if s.hrd: r.append('H.reader blocked writing Pong')
        if s.mq: r.append('mq=%s' % (s.mq,))
        if s.h2s: r.append('h2s=%s' % (s.h2s,))
        if s.s2h: r.append('s2h=%s' % (s.s2h,))
        if s.mx: r.append('mutex=%s' % s.mx)
        return r

    parent = {init: None}; dq = deque([init]); found = {}; cnt = {'deadlock': 0, 'torn': 0, 'terminal': 0}; trans = 0
    while dq:
        s = dq.popleft()
        if s == RESTART: continue
        sc = succ(s); trans += len(sc)
        if not any(not e for _, e, _ in sc):
            cnt['terminal'] += 1
            if blocked(s) or s.dirty or s.dmg or s.evf or s.pend:
                cnt['deadlock'] += 1; found.setdefault('deadlock', s)
        if s.torn and s.pump == 'hold':
            cnt['torn'] += 1; found.setdefault('torn frame collected without notice', s)
        for lab, e, n in sc:
            if n not in parent: parent[n] = (s, lab); dq.append(n)
    def trace(s):
        t = []
        while parent[s] is not None: p, lab = parent[s]; t.append(lab); s = p
        return t[::-1]
    print('watchdog=%s pong=%s ctl=%s panic=%s CAP=%d Q=%d MQ=%d budget=%s' % (watchdog, pong, ctl, panic, CAP, Q, MQ, tuple(budget)))
    print('  states=%d transitions=%d  stuck terminal=%d (terminal %d)  torn-collect states=%d' % (len(parent), trans, cnt['deadlock'], cnt['terminal'], cnt['torn']))
    for k, s in found.items():
        print('  --- shortest counterexample: %s ---' % k)
        for i, l in enumerate(trace(s)): print('    %2d. %s' % (i+1, l))
        for bl in blocked(s): print('      blocked/pending: ' + bl)

if __name__ == '__main__':
    for wd in ('pump', 'thread'):
        for pong in ('reader', 'flag'):
            for ctl in ('queue', 'slot'):
                explore(watchdog=wd, pong=pong, ctl=ctl)
    explore(watchdog='thread', pong='flag', ctl='slot', panic='unwind')
    # no failures injected: is the plain structure deadlock-free?
    for pong in ('reader', 'flag'):
        for ctl in ('queue', 'slot'):
            explore(watchdog='thread', pong=pong, ctl=ctl, budget=B(2,1,1,3,2,0,0))
    explore(watchdog="thread", pong="flag", ctl="slot", CAP=3, Q=2, MQ=2, budget=B(2,2,1,3,1,1,1))
    # the pipe cycle with no failure injected: three big helper-to-service messages
    for pong in ('reader', 'flag'):
        for ctl in ('queue', 'slot'):
            explore(watchdog='thread', pong=pong, ctl=ctl, budget=B(0,1,3,3,1,0,0))
