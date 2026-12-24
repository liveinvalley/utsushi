#!/usr/bin/env python3
"""Explicit-state explorer for option B (token passing).

Threads modelled
  service: pump (reads h->s pipe, copies on Published, must get Ack/Section out),
           writer (bounded queue wq -> s->h pipe), input/timer sources feeding wq.
  helper : reader (reads s->h pipe), capture thread (writes section, sends
           Published/Resized/CursorShape), optional log thread, optional pong path.
Pipes are FIFO with capacity CAP units; a write blocks until the whole message
fits. Small messages are 1 unit, the big one (CursorShape) is CAP units.

Variants
  ack   : 'direct' pump writes Ack/Section straight into the pipe (blocks if full)
          'queue'  pump enqueues to the bounded writer queue (blocks if full)
          'slot'   pump puts it in a never-blocking priority slot the writer drains first
  pong  : 'reader' helper reader thread writes Pong itself (blocks if pipe full)
          'flag'   reader sets a flag; a helper writer path sends it
  gencheck : helper ignores Ack of another generation
  flush    : on helper death the service discards queue, slot and pump state
"""
import sys, itertools, time
from collections import namedtuple, deque

S = namedtuple('S', 'h2s s2h pump wq slot gen svc want hgen tok pend capg cap rdr pongs hlog hw secg secv scr b')
B = namedtuple('B', 'screen resize crash key ping stop start big log rf bigs')

def explore(ack='queue', pong='reader', gencheck=True, flush=True, CAP=2, Q=2,
            budget=B(2,1,1,3,2,1,1,1,1,1,0), limit=6_000_000, quiet=False, mutant=None):
    def size(m): return CAP if m in ('B','BS') else 1
    def room(p, m): return sum(size(x) for x in p) + size(m) <= CAP

    init = S((), (), None, (), (), 0, -1, True, 0, True, 0, True, None, None, 0, None, -1, 0, -1, 0, budget)

    def succ(s):
        out = []  # (label, is_env, state)
        b = s.b
        # ---------------- environment ----------------
        if b.screen: out.append(('env:screen', 1, s._replace(scr=s.scr+1, b=b._replace(screen=b.screen-1))))
        if b.resize and s.cap is None:
            out.append(('env:resize(helper will send Resized)', 1, s._replace(cap='R', pend=s.pend+1, hw=-1, b=b._replace(resize=b.resize-1))))
        if b.crash:
            n = s._replace(h2s=(), s2h=(), hgen=None, tok=False, pend=1, capg=False, cap='R', rdr=None,
                           pongs=0, hlog=None, hw=-1, b=b._replace(crash=b.crash-1))
            if flush: n = n._replace(wq=(), slot=(), pump=None)
            out.append(('env:helper crash+restart', 1, n))
        if len(s.wq) < Q:
            if b.key:  out.append(('env:Key queued', 1, s._replace(wq=s.wq+('K',), b=b._replace(key=b.key-1))))
            if b.ping: out.append(('env:Ping queued', 1, s._replace(wq=s.wq+('Pi',), b=b._replace(ping=b.ping-1))))
            if b.rf:   out.append(('env:RequestFull queued', 1, s._replace(wq=s.wq+('RF',), b=b._replace(rf=b.rf-1))))
            if b.bigs: out.append(('env:big s->h queued', 1, s._replace(wq=s.wq+('BS',), b=b._replace(bigs=b.bigs-1))))
            if b.stop and s.want:
                out.append(('env:StopCapture queued', 1, s._replace(wq=s.wq+('Sp',), want=False, b=b._replace(stop=b.stop-1))))
            if b.start and not s.want:
                out.append(('env:StartCapture queued', 1, s._replace(wq=s.wq+('St',), want=True, b=b._replace(start=b.start-1))))
        if b.big and s.cap is None: out.append(('env:cursor shape (capture thread will send big)', 1, s._replace(cap='B', b=b._replace(big=b.big-1))))
        if b.log and s.hlog is None: out.append(('env:helper log line', 1, s._replace(hlog='L', b=b._replace(log=b.log-1))))
        # ---------------- helper ----------------
        if s.cap is None and s.capg and s.tok and s.pend == 0 and s.hw != s.scr:
            out.append(('H.capture: write section, token->service, want send Published(%s)' % s.hgen, 0,
                        s._replace(secv=s.scr, hw=s.scr, tok=(mutant == 'keeptok'), cap=('P', s.hgen))))
        if s.cap is not None and room(s.h2s, s.cap):
            out.append(('H.capture: pipe write %s' % (s.cap,), 0, s._replace(h2s=s.h2s+(s.cap,), cap=None)))
        if s.hlog is not None and room(s.h2s, s.hlog):
            out.append(('H.log: pipe write', 0, s._replace(h2s=s.h2s+('L',), hlog=None)))
        if s.pongs and room(s.h2s, 'Po'):
            out.append(('H.writer: pipe write Pong', 0, s._replace(h2s=s.h2s+('Po',), pongs=s.pongs-1)))
        if s.rdr == 'Po' and room(s.h2s, 'Po'):
            out.append(('H.reader: pipe write Pong', 0, s._replace(h2s=s.h2s+('Po',), rdr=None)))
        if s.rdr is None and s.s2h:
            m, rest = s.s2h[0], s.s2h[1:]
            n = s._replace(s2h=rest)
            if m == 'RF': n = n._replace(hw=-1)
            elif m == 'St': n = n._replace(capg=True)
            elif m == 'Sp': n = n._replace(capg=False)
            elif m == 'Pi': n = n._replace(rdr='Po') if pong == 'reader' else n._replace(pongs=n.pongs+1)
            elif isinstance(m, tuple) and m[0] == 'A':
                if (not gencheck) or m[1] == s.hgen: n = n._replace(tok=True)
            elif isinstance(m, tuple) and m[0] == 'S':
                n = n._replace(hgen=m[1], tok=True, hw=-1, secg=m[1], secv=-1, pend=max(0, s.pend-1))
            out.append(('H.reader: read %s' % (m,), 0, n))
        # ---------------- service ----------------
        if s.pump is None and s.h2s:
            m, rest = s.h2s[0], s.h2s[1:]
            n = s._replace(h2s=rest)
            if isinstance(m, tuple) and m[0] == 'P':
                if m[1] == s.gen: n = n._replace(pump=('copy', m[1]))
            elif m == 'R':
                g = s.gen + 1
                n = n._replace(gen=g, pump=('send', (('S', g),) + ((('St'),) if s.want else ())))
            out.append(('S.pump: read %s' % (m,), 0, n))
        if s.pump and s.pump[0] == 'copy':
            g = s.pump[1]
            n = s._replace(pump=('send', (('A', g),)))
            if s.secg == g: n = n._replace(svc=s.secv)
            out.append(('S.pump: copy done gen %s' % g, 0, n))
        if s.pump and s.pump[0] == 'send':
            m, rest = s.pump[1][0], s.pump[1][1:]
            nxt = ('send', rest) if rest else None
            if ack == 'direct':
                if room(s.s2h, m): out.append(('S.pump: pipe write %s' % (m,), 0, s._replace(s2h=s.s2h+(m,), pump=nxt)))
            elif ack == 'queue':
                if len(s.wq) < Q: out.append(('S.pump: enqueue %s' % (m,), 0, s._replace(wq=s.wq+(m,), pump=nxt)))
                elif mutant == 'tryack': out.append(('S.pump: try_send fails, %s DROPPED' % (m,), 0, s._replace(pump=nxt)))
            else:
                out.append(('S.pump: slot %s' % (m,), 0, s._replace(slot=s.slot+(m,), pump=nxt)))
        if s.slot:
            if room(s.s2h, s.slot[0]):
                out.append(('S.writer: pipe write (slot) %s' % (s.slot[0],), 0, s._replace(s2h=s.s2h+(s.slot[0],), slot=s.slot[1:])))
        elif s.wq and room(s.s2h, s.wq[0]):
            out.append(('S.writer: pipe write %s' % (s.wq[0],), 0, s._replace(s2h=s.s2h+(s.wq[0],), wq=s.wq[1:])))
        return out

    def is_ctl(m): return m == 'R' or (isinstance(m, tuple) and m[0] in ('P', 'A', 'S'))
    def inflight(s):
        pool = list(s.h2s) + list(s.s2h) + list(s.wq) + list(s.slot)
        if s.cap is not None: pool.append(s.cap)
        if s.pump and s.pump[0] == 'send': pool += list(s.pump[1])
        return any(is_ctl(m) for m in pool) or bool(s.pump and s.pump[0] == 'copy')

    def blocked(s):
        r = []
        if s.pump: r.append('S.pump %s' % (s.pump,))
        if s.wq: r.append('S.writer queue=%s' % (s.wq,))
        if s.slot: r.append('S.slot=%s' % (s.slot,))
        if s.cap is not None: r.append('H.capture blocked writing %s' % (s.cap,))
        if s.rdr: r.append('H.reader blocked writing Pong')
        if s.hlog: r.append('H.log blocked')
        if s.pongs: r.append('H.writer pong pending')
        if s.h2s: r.append('h2s=%s' % (s.h2s,))
        if s.s2h: r.append('s2h=%s' % (s.s2h,))
        return r

    parent = {init: None}
    dq = deque([init])
    found = {}   # kind -> state (first, i.e. shortest trace)
    counts = {'both': 0, 'lost': 0, 'deadlock': 0, 'terminal': 0}
    trans = 0
    t0 = time.time()
    while dq:
        s = dq.popleft()
        # safety: both hold
        if s.tok and s.hgen is not None and s.pump == ('copy', s.hgen):
            counts['both'] += 1; found.setdefault('both', s)
        # token lost
        if not (s.tok and s.hgen == s.gen and s.pend == 0) and not inflight(s):
            counts['lost'] += 1; found.setdefault('lost', s)
        sc = succ(s)
        trans += len(sc)
        if not any(not e for _, e, _ in sc):
            counts['terminal'] += 1
            good = not blocked(s) and ((not s.want) or (s.capg and s.tok and s.pend == 0 and s.hgen == s.gen and s.hw == s.scr and s.svc == s.scr))
            if not good:
                counts['deadlock'] += 1; found.setdefault('deadlock', s)
        for lab, e, n in sc:
            if n not in parent:
                parent[n] = (s, lab)
                dq.append(n)
        if len(parent) > limit:
            print('  !! state limit hit'); break
    def trace(s):
        t = []
        while parent[s] is not None:
            p, lab = parent[s]; t.append(lab); s = p
        return t[::-1]
    res = dict(states=len(parent), transitions=trans, counts=counts, secs=round(time.time()-t0, 1))
    if not quiet:
        print('ack=%s pong=%s gencheck=%s flush=%s CAP=%d Q=%d budget=%s' % (ack, pong, gencheck, flush, CAP, Q, tuple(budget)))
        print('  states=%d transitions=%d time=%ss  both-hold=%d token-lost=%d deadlock/stuck terminal=%d (terminal states %d)' % (
            res['states'], trans, res['secs'], counts['both'], counts['lost'], counts['deadlock'], counts['terminal']))
        for k, s in found.items():
            print('  --- shortest counterexample: %s ---' % k)
            for i, l in enumerate(trace(s)): print('    %2d. %s' % (i+1, l))
            print('    state: gen=%s hgen=%s tok=%s pend=%s capg=%s want=%s svc=%s scr=%s' % (s.gen, s.hgen, s.tok, s.pend, s.capg, s.want, s.svc, s.scr))
            for bl in blocked(s): print('      blocked/pending: ' + bl)
    return res, found

if __name__ == '__main__':
    which = sys.argv[1] if len(sys.argv) > 1 else 'matrix'
    if which == 'matrix':
        for ack in ('direct', 'queue', 'slot'):
            for pong in ('reader', 'flag'):
                explore(ack=ack, pong=pong)
    elif which == 'noflush':
        explore(ack='slot', pong='flag', flush=False)
        explore(ack='queue', pong='flag', flush=False)
    elif which == 'nogen':
        explore(ack='slot', pong='flag', gencheck=False)
        explore(ack='slot', pong='flag', gencheck=False, flush=False)
    elif which == 'big':
        # larger bounds on the designs believed safe
        for ack in ('direct', 'queue', 'slot'):
            explore(ack=ack, pong='flag', CAP=3, Q=2, budget=B(2,2,1,3,1,1,1,1,1,0,1), limit=12_000_000)
