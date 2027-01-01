# P5 stage 5, platform C: ZRLE, Tight and JPEG with several encodings at once

Date: 2027-01-01. Windows Server 2025 on EC2, Tokyo, `g4dn.xlarge`: Xeon Platinum 8259CL, 2.5 GHz, 4 processors, Tesla T4. Console 1920×1080; the Basic Display Adapter was disabled, and the listener had `monitor = "primary"`. The client: `t3.large`, Linux, the same network. Log at the level `debug`. Every pixel of the content changes in every frame, 60 times a second.

**Build:** release, cross-built from the code of pull request 103, with a patch that is not in the repository: the client's list of encodings carries a number that says which way the server takes and how many encodings it may have at once. So all ways ran in one process, one after the other. The content ran on without a break.

**The client reads everything and draws nothing**, so that it does not limit the rate. Its `pictures` are left out for that reason.

| Name | Way ([ADR-025](../../../decisions.md#adr-025-several-encodings-at-once-and-the-zlib-streams)) |
|---|---|
| Z1, Z2, Z3 | ZRLE, each piece apart, with 1, 2, 3 encodings at once. Z2 is what pull request 103 does |
| A | Tight, one stream with history, as in pull request 103 |
| B2, B3 | Tight, 2 or 3 streams with history, the pieces of an update in turns |
| E2, E3 | Tight, the pieces of an update alone if it has more than one, otherwise stream 0 with history |
| J-... | The same with JPEG, quality 8. J-A1 has one encoding at once, J-A2 is what pull request 103 does |

One run of 5 s for each, then all again in the opposite order. Then three clients at the same time, 4 s, one line for each client.

## `text`

```
warm | updates/s=27.4 | KB/update=540 request to answer 0.2/2.1/533.3 arrival 26.3/29.1/33.2 
Z1 | updates/s=29.5 | KB/update=530 request to answer 0.2/1.6/224.8 arrival 32.0/34.5/36.3 
Z2 | updates/s=41.7 | KB/update=532 request to answer 0.2/4.9/215.6 arrival 21.9/24.9/25.8 
Z3 | updates/s=47.6 | KB/update=531 request to answer 0.3/8.3/222.7 arrival 18.1/20.3/23.7 
A | updates/s=29.9 | KB/update=493 request to answer 0.2/0.9/216.1 arrival 30.4/36.6/40.1 
B2 | updates/s=40.6 | KB/update=496 request to answer 0.4/7.0/350.2 arrival 21.0/23.6/26.2 
B3 | updates/s=52.8 | KB/update=493 request to answer 0.2/7.4/232.8 arrival 16.3/18.8/20.3 
E2 | updates/s=43.0 | KB/update=496 request to answer 0.2/6.1/214.9 arrival 20.8/23.2/25.0 
E3 | updates/s=52.0 | KB/update=497 request to answer 0.2/8.1/11.5 arrival 17.4/20.1/22.8 
J-A1 | updates/s=22.4 | KB/update=494 request to answer 13.5/15.7/204.5 arrival 29.1/31.7/35.8 
J-A2 | updates/s=23.6 | KB/update=492 request to answer 13.0/15.5/19.4 arrival 28.9/31.0/36.1 
J-E2 | updates/s=29.1 | KB/update=496 request to answer 13.3/15.7/222.8 arrival 19.4/21.5/23.6 
J-E3 | updates/s=31.7 | KB/update=497 request to answer 13.3/16.7/224.0 arrival 16.6/19.0/20.1 
J-E3 | updates/s=32.0 | KB/update=495 request to answer 13.0/16.2/220.0 arrival 16.5/18.4/19.9 
J-E2 | updates/s=29.0 | KB/update=493 request to answer 13.0/15.6/213.0 arrival 19.7/21.7/22.9 
J-A2 | updates/s=23.0 | KB/update=494 request to answer 13.0/15.7/198.7 arrival 28.6/30.2/31.7 
J-A1 | updates/s=22.1 | KB/update=495 request to answer 13.4/18.7/203.4 arrival 28.9/34.8/38.5 
E3 | updates/s=50.3 | KB/update=495 request to answer 0.3/8.3/231.1 arrival 16.6/19.2/22.2 
E2 | updates/s=44.9 | KB/update=493 request to answer 0.2/6.2/223.5 arrival 20.2/22.4/23.3 
B3 | updates/s=52.5 | KB/update=494 request to answer 0.3/8.1/237.0 arrival 16.1/18.5/21.1 
B2 | updates/s=45.6 | KB/update=496 request to answer 0.3/5.7/218.9 arrival 19.8/22.1/22.9 
A | updates/s=32.8 | KB/update=495 request to answer 0.2/0.7/211.6 arrival 28.8/31.1/36.5 
Z3 | updates/s=49.7 | KB/update=529 request to answer 0.3/7.8/225.6 arrival 17.3/19.8/21.0 
Z2 | updates/s=43.7 | KB/update=530 request to answer 0.2/7.1/205.4 arrival 20.2/22.9/24.4 
Z1 | updates/s=31.0 | KB/update=533 request to answer 0.3/1.0/205.8 arrival 30.5/32.8/34.0 
three clients
Z1 | updates/s=19.7 | KB/update=526 request to answer 0.8/8.0/213.5 arrival 45.6/49.1/51.8 
Z1 | updates/s=20.0 | KB/update=526 request to answer 0.2/8.8/215.0 arrival 45.2/49.4/52.8 
Z1 | updates/s=19.9 | KB/update=526 request to answer 0.2/8.7/215.9 arrival 45.9/50.1/52.1 
Z2 | updates/s=20.6 | KB/update=533 request to answer 0.3/8.9/210.5 arrival 42.9/59.1/67.3 
Z2 | updates/s=20.6 | KB/update=533 request to answer 0.2/9.7/202.6 arrival 43.1/55.9/64.1 
Z2 | updates/s=20.8 | KB/update=533 request to answer 0.2/9.1/207.5 arrival 42.7/55.5/71.9 
Z3 | updates/s=20.7 | KB/update=530 request to answer 0.3/8.6/217.1 arrival 43.4/55.6/68.9 
Z3 | updates/s=21.2 | KB/update=529 request to answer 0.2/7.2/212.6 arrival 43.3/54.4/62.6 
Z3 | updates/s=21.0 | KB/update=529 request to answer 0.3/8.0/227.1 arrival 43.3/54.0/60.4 
A | updates/s=21.7 | KB/update=486 request to answer 0.2/9.3/208.7 arrival 41.2/45.5/46.7 
A | updates/s=21.7 | KB/update=486 request to answer 0.2/8.4/204.4 arrival 41.8/44.9/50.8 
A | updates/s=21.6 | KB/update=487 request to answer 0.2/8.3/206.5 arrival 41.9/45.4/51.6 
B2 | updates/s=22.4 | KB/update=499 request to answer 0.2/9.0/208.9 arrival 40.9/49.5/56.3 
B2 | updates/s=21.9 | KB/update=499 request to answer 0.2/8.6/218.7 arrival 42.1/52.0/58.6 
B2 | updates/s=22.0 | KB/update=501 request to answer 0.3/8.8/213.0 arrival 41.6/51.4/55.3 
E2 | updates/s=20.7 | KB/update=492 request to answer 0.2/15.8/206.8 arrival 41.9/53.2/58.1 
E2 | updates/s=21.9 | KB/update=491 request to answer 0.2/9.0/198.8 arrival 41.5/55.5/58.0 
E2 | updates/s=21.5 | KB/update=492 request to answer 0.2/8.9/205.4 arrival 41.4/55.6/59.0 
E3 | updates/s=21.9 | KB/update=492 request to answer 0.3/8.5/215.4 arrival 41.1/53.6/61.3 
E3 | updates/s=21.9 | KB/update=492 request to answer 0.2/9.6/210.7 arrival 42.0/53.6/65.2 
E3 | updates/s=20.9 | KB/update=493 request to answer 0.3/8.4/217.5 arrival 42.8/55.9/65.5
```

## `desktop`

```
warm | updates/s=43.9 | KB/update=465 request to answer 0.2/7.2/220.9 arrival 18.5/20.7/22.4 
Z1 | updates/s=34.7 | KB/update=454 request to answer 0.2/1.4/208.9 arrival 27.3/29.2/32.4 
Z2 | updates/s=46.8 | KB/update=454 request to answer 0.2/7.8/215.3 arrival 18.5/20.8/22.2 
Z3 | updates/s=54.5 | KB/update=456 request to answer 0.3/6.0/231.3 arrival 15.9/18.1/20.2 
A | updates/s=33.5 | KB/update=466 request to answer 0.2/1.2/201.0 arrival 28.4/31.5/35.0 
B2 | updates/s=46.6 | KB/update=468 request to answer 0.2/6.7/228.0 arrival 18.9/21.3/24.2 
B3 | updates/s=55.9 | KB/update=471 request to answer 0.3/6.2/223.3 arrival 15.6/17.2/19.1 
E2 | updates/s=48.9 | KB/update=469 request to answer 0.2/7.2/7.8 arrival 18.6/21.3/22.8 
E3 | updates/s=55.6 | KB/update=468 request to answer 0.2/7.2/10.7 arrival 16.3/19.3/20.8 
J-A1 | updates/s=24.1 | KB/update=319 request to answer 13.4/16.2/18.0 arrival 27.9/30.4/32.5 
J-A2 | updates/s=24.7 | KB/update=319 request to answer 12.9/16.1/205.7 arrival 25.9/28.7/29.8 
J-E2 | updates/s=30.4 | KB/update=320 request to answer 13.3/16.6/19.8 arrival 19.4/21.8/22.7 
J-E3 | updates/s=30.9 | KB/update=322 request to answer 13.4/16.0/227.9 arrival 17.3/19.8/21.1 
J-E3 | updates/s=30.9 | KB/update=321 request to answer 13.0/18.2/219.7 arrival 17.5/19.7/21.3 
J-E2 | updates/s=28.9 | KB/update=321 request to answer 13.4/16.4/216.2 arrival 19.6/21.9/23.9 
J-A2 | updates/s=24.5 | KB/update=319 request to answer 13.2/16.0/214.8 arrival 25.6/27.9/30.9 
J-A1 | updates/s=24.2 | KB/update=319 request to answer 13.0/16.1/18.1 arrival 28.0/30.7/33.4 
E3 | updates/s=52.3 | KB/update=471 request to answer 0.4/7.8/219.0 arrival 16.1/19.0/21.5 
E2 | updates/s=46.9 | KB/update=469 request to answer 0.3/7.1/225.4 arrival 18.9/21.1/22.8 
B3 | updates/s=55.3 | KB/update=471 request to answer 0.3/7.6/228.4 arrival 15.6/17.9/19.4 
B2 | updates/s=48.8 | KB/update=468 request to answer 0.4/6.8/8.5 arrival 19.1/21.2/22.2 
A | updates/s=33.7 | KB/update=467 request to answer 0.2/1.1/205.6 arrival 28.3/30.6/31.6 
Z3 | updates/s=53.7 | KB/update=457 request to answer 0.3/8.6/230.4 arrival 15.7/17.8/21.1 
Z2 | updates/s=47.4 | KB/update=456 request to answer 0.3/7.5/221.1 arrival 18.4/21.2/22.0 
Z1 | updates/s=35.9 | KB/update=455 request to answer 0.2/0.8/2.6 arrival 27.7/30.3/31.9 
three clients
Z1 | updates/s=21.9 | KB/update=461 request to answer 0.4/8.7/215.0 arrival 40.9/45.2/47.6 
Z1 | updates/s=21.9 | KB/update=462 request to answer 0.2/8.7/215.2 arrival 41.2/45.0/47.0 
Z1 | updates/s=21.7 | KB/update=461 request to answer 0.2/8.5/215.3 arrival 41.3/46.5/48.3 
Z2 | updates/s=23.0 | KB/update=457 request to answer 0.3/8.0/204.5 arrival 39.6/49.9/54.4 
Z2 | updates/s=23.2 | KB/update=456 request to answer 0.2/7.7/202.7 arrival 39.1/50.4/62.3 
Z2 | updates/s=23.2 | KB/update=457 request to answer 0.2/8.6/202.6 arrival 38.8/50.5/56.8 
Z3 | updates/s=22.7 | KB/update=457 request to answer 0.2/8.4/217.8 arrival 38.6/52.2/61.1 
Z3 | updates/s=22.9 | KB/update=455 request to answer 0.4/8.0/211.3 arrival 38.5/52.3/56.0 
Z3 | updates/s=23.9 | KB/update=456 request to answer 0.2/9.5/207.9 arrival 37.4/49.8/57.9 
A | updates/s=22.8 | KB/update=465 request to answer 0.2/9.0/207.5 arrival 39.9/43.7/44.7 
A | updates/s=22.7 | KB/update=465 request to answer 0.2/9.0/206.1 arrival 39.6/43.3/51.8 
A | updates/s=22.7 | KB/update=464 request to answer 0.2/9.4/207.4 arrival 40.2/43.3/46.9 
B2 | updates/s=24.1 | KB/update=471 request to answer 0.2/8.9/223.2 arrival 37.4/45.1/50.4 
B2 | updates/s=23.1 | KB/update=469 request to answer 0.2/8.9/215.2 arrival 37.8/48.3/54.6 
B2 | updates/s=23.4 | KB/update=468 request to answer 0.2/8.6/214.6 arrival 38.0/47.9/57.3 
E2 | updates/s=22.4 | KB/update=473 request to answer 0.2/7.3/208.2 arrival 40.5/53.5/59.4 
E2 | updates/s=23.6 | KB/update=470 request to answer 0.2/7.6/202.6 arrival 38.2/51.4/57.6 
E2 | updates/s=22.4 | KB/update=472 request to answer 0.4/10.0/199.7 arrival 39.8/53.5/56.6 
E3 | updates/s=23.1 | KB/update=469 request to answer 0.4/8.6/225.5 arrival 38.4/49.4/55.0 
E3 | updates/s=22.4 | KB/update=468 request to answer 0.4/9.4/235.1 arrival 40.1/50.9/67.8 
E3 | updates/s=22.9 | KB/update=470 request to answer 0.4/9.2/216.6 arrival 39.0/48.2/53.4
```

## `full`

```
warm | updates/s=22.7 | KB/update=1775 request to answer 0.4/0.8/235.6 arrival 38.4/42.5/47.9 
Z1 | updates/s=16.4 | KB/update=1779 request to answer 0.2/1.4/178.0 arrival 58.0/64.4/70.0 
Z2 | updates/s=24.5 | KB/update=1778 request to answer 0.2/1.5/210.2 arrival 38.6/42.2/44.1 
Z3 | updates/s=28.8 | KB/update=1776 request to answer 0.3/1.6/215.0 arrival 32.5/35.1/38.2 
A | updates/s=17.5 | KB/update=1683 request to answer 0.2/0.9/179.4 arrival 54.9/57.8/60.1 
B2 | updates/s=25.9 | KB/update=1686 request to answer 0.2/0.7/203.6 arrival 36.6/39.7/40.3 
B3 | updates/s=31.8 | KB/update=1685 request to answer 0.2/1.5/226.1 arrival 29.5/31.3/33.3 
E2 | updates/s=26.6 | KB/update=1686 request to answer 0.2/1.3/193.0 arrival 36.0/38.6/39.4 
E3 | updates/s=31.2 | KB/update=1686 request to answer 0.2/1.5/220.5 arrival 30.1/32.7/34.0 
J-A1 | updates/s=12.1 | KB/update=1379 request to answer 19.8/21.7/22.0 arrival 63.0/65.4/66.0 
J-A2 | updates/s=12.7 | KB/update=1382 request to answer 19.8/22.0/192.8 arrival 55.8/57.9/58.3 
J-E2 | updates/s=15.8 | KB/update=1377 request to answer 19.9/22.2/25.0 arrival 43.1/45.6/47.8 
J-E3 | updates/s=15.8 | KB/update=1379 request to answer 19.8/22.6/209.8 arrival 40.9/43.9/46.2 
J-E3 | updates/s=15.7 | KB/update=1383 request to answer 20.2/23.2/212.7 arrival 40.8/43.3/60.0 
J-E2 | updates/s=15.3 | KB/update=1377 request to answer 19.8/22.0/200.8 arrival 42.8/45.8/47.0 
J-A2 | updates/s=12.7 | KB/update=1381 request to answer 19.8/21.7/195.3 arrival 56.2/58.6/59.3 
J-A1 | updates/s=11.6 | KB/update=1383 request to answer 19.7/22.1/183.0 arrival 63.4/65.5/65.8 
E3 | updates/s=30.9 | KB/update=1686 request to answer 0.3/1.8/209.2 arrival 30.4/33.4/36.3 
E2 | updates/s=26.2 | KB/update=1686 request to answer 0.2/1.2/210.0 arrival 36.1/39.1/40.0 
B3 | updates/s=31.4 | KB/update=1681 request to answer 0.2/4.1/216.2 arrival 29.6/32.4/33.9 
B2 | updates/s=25.6 | KB/update=1686 request to answer 0.2/1.3/212.4 arrival 36.8/40.2/44.9 
A | updates/s=17.1 | KB/update=1684 request to answer 0.2/0.4/189.3 arrival 56.0/58.8/61.2 
Z3 | updates/s=29.9 | KB/update=1775 request to answer 0.2/0.5/3.9 arrival 32.9/35.6/38.7 
Z2 | updates/s=25.4 | KB/update=1777 request to answer 0.2/1.2/189.1 arrival 37.4/40.3/41.7 
Z1 | updates/s=15.6 | KB/update=1778 request to answer 0.2/1.2/186.2 arrival 60.5/73.6/78.0 
three clients
Z1 | updates/s=10.7 | KB/update=1779 request to answer 0.3/9.1/156.1 arrival 88.7/92.2/95.2 
Z1 | updates/s=10.7 | KB/update=1778 request to answer 0.3/8.4/151.7 arrival 87.8/91.8/93.2 
Z1 | updates/s=10.7 | KB/update=1778 request to answer 0.2/0.9/225.0 arrival 88.5/95.4/97.6 
Z2 | updates/s=10.8 | KB/update=1777 request to answer 0.3/5.4/195.4 arrival 86.1/110.4/117.3 
Z2 | updates/s=11.6 | KB/update=1778 request to answer 0.2/5.3/185.4 arrival 82.1/100.2/118.4 
Z2 | updates/s=10.3 | KB/update=1777 request to answer 0.2/8.6/192.0 arrival 89.2/118.4/120.5 
Z3 | updates/s=11.0 | KB/update=1780 request to answer 0.2/6.5/192.0 arrival 85.6/103.1/111.3 
Z3 | updates/s=11.0 | KB/update=1777 request to answer 0.4/6.5/204.0 arrival 86.4/100.0/120.2 
Z3 | updates/s=10.7 | KB/update=1779 request to answer 0.2/6.3/179.8 arrival 86.9/112.4/122.7 
A | updates/s=11.9 | KB/update=1683 request to answer 0.3/7.7/189.9 arrival 78.1/83.8/86.0 
A | updates/s=11.8 | KB/update=1683 request to answer 0.4/7.0/188.7 arrival 79.5/82.3/82.7 
A | updates/s=12.0 | KB/update=1684 request to answer 0.2/4.8/187.6 arrival 78.8/82.8/84.6 
B2 | updates/s=12.1 | KB/update=1685 request to answer 0.4/13.5/204.7 arrival 75.3/94.3/99.9 
B2 | updates/s=12.2 | KB/update=1684 request to answer 0.4/6.0/197.3 arrival 76.9/93.2/101.9 
B2 | updates/s=12.4 | KB/update=1684 request to answer 0.4/8.4/184.3 arrival 77.3/92.9/103.0 
E2 | updates/s=11.7 | KB/update=1687 request to answer 0.2/4.4/176.4 arrival 79.5/104.6/106.5 
E2 | updates/s=12.0 | KB/update=1688 request to answer 0.2/7.0/185.4 arrival 81.0/99.0/99.1 
E2 | updates/s=12.4 | KB/update=1687 request to answer 0.3/7.2/197.9 arrival 75.6/93.5/99.1 
E3 | updates/s=11.7 | KB/update=1688 request to answer 0.2/10.2/227.0 arrival 77.3/95.2/107.4 
E3 | updates/s=12.0 | KB/update=1687 request to answer 0.2/6.0/217.6 arrival 77.8/93.8/95.7 
E3 | updates/s=11.7 | KB/update=1686 request to answer 0.3/6.0/204.2 arrival 80.0/96.5/112.8
```

## `video`

```
warm | updates/s=13.2 | KB/update=5078 request to answer 0.3/1.7/244.8 arrival 66.8/70.3/72.4 
Z1 | updates/s=10.1 | KB/update=5079 request to answer 0.3/1.1/136.7 arrival 96.4/101.0/102.5 
Z2 | updates/s=14.9 | KB/update=5078 request to answer 0.3/1.1/187.1 arrival 63.8/69.0/71.6 
Z3 | updates/s=16.9 | KB/update=5078 request to answer 0.3/1.2/181.1 arrival 56.4/59.5/61.3 
A | updates/s=10.7 | KB/update=5417 request to answer 0.2/1.0/154.7 arrival 90.5/94.7/96.9 
B2 | updates/s=16.1 | KB/update=5417 request to answer 0.3/1.2/180.7 arrival 59.3/64.3/65.7 
B3 | updates/s=18.7 | KB/update=5417 request to answer 0.3/0.6/197.3 arrival 50.9/53.6/57.8 
E2 | updates/s=16.0 | KB/update=5417 request to answer 0.3/0.6/207.3 arrival 59.5/64.0/64.6 
E3 | updates/s=18.2 | KB/update=5416 request to answer 0.2/1.1/197.6 arrival 52.7/56.7/58.5 
J-A1 | updates/s=12.2 | KB/update=270 request to answer 19.6/21.9/106.9 arrival 60.9/65.0/65.4 
J-A2 | updates/s=16.1 | KB/update=270 request to answer 19.5/22.4/196.8 arrival 39.5/43.9/47.5 
J-E2 | updates/s=16.4 | KB/update=269 request to answer 19.3/22.3/174.5 arrival 39.5/43.2/44.2 
J-E3 | updates/s=17.5 | KB/update=270 request to answer 19.4/23.5/225.1 arrival 35.0/38.1/41.3 
J-E3 | updates/s=17.5 | KB/update=270 request to answer 19.6/21.9/214.4 arrival 34.9/37.1/37.8 
J-E2 | updates/s=16.2 | KB/update=270 request to answer 19.8/24.0/150.6 arrival 38.9/46.8/53.4 
J-A2 | updates/s=17.4 | KB/update=270 request to answer 19.4/21.2/23.5 arrival 38.0/42.2/44.8 
J-A1 | updates/s=11.9 | KB/update=270 request to answer 19.5/23.5/119.0 arrival 62.5/65.7/67.3 
E3 | updates/s=18.3 | KB/update=5415 request to answer 0.3/0.9/214.7 arrival 51.8/54.9/57.9 
E2 | updates/s=16.1 | KB/update=5416 request to answer 0.3/1.1/186.7 arrival 58.9/64.5/66.7 
B3 | updates/s=18.6 | KB/update=5417 request to answer 0.3/0.9/213.1 arrival 50.8/54.1/58.4 
B2 | updates/s=16.7 | KB/update=5417 request to answer 0.4/1.1/4.6 arrival 59.4/63.0/65.1 
A | updates/s=10.6 | KB/update=5417 request to answer 0.2/0.5/156.4 arrival 91.1/94.6/96.2 
Z3 | updates/s=16.8 | KB/update=5079 request to answer 0.3/1.4/200.2 arrival 56.7/60.3/61.4 
Z2 | updates/s=15.1 | KB/update=5078 request to answer 0.3/0.7/176.4 arrival 63.5/68.3/70.6 
Z1 | updates/s=9.5 | KB/update=5078 request to answer 0.4/0.5/152.1 arrival 101.5/105.7/107.4 
three clients
Z1 | updates/s=6.2 | KB/update=5079 request to answer 0.3/7.9/140.1 arrival 156.2/161.9/163.6 
Z1 | updates/s=6.2 | KB/update=5080 request to answer 0.3/8.5/140.0 arrival 154.5/160.6/161.5 
Z1 | updates/s=6.3 | KB/update=5078 request to answer 0.3/1.8/139.8 arrival 153.6/158.8/168.2 
Z2 | updates/s=6.6 | KB/update=5079 request to answer 0.2/8.0/141.7 arrival 145.8/177.6/188.7 
Z2 | updates/s=5.9 | KB/update=5081 request to answer 0.4/5.8/170.3 arrival 160.6/196.1/198.3 
Z2 | updates/s=6.2 | KB/update=5080 request to answer 0.2/1.9/158.3 arrival 159.9/188.7/203.4 
Z3 | updates/s=6.2 | KB/update=5077 request to answer 0.3/17.9/174.9 arrival 149.5/186.0/200.2 
Z3 | updates/s=6.1 | KB/update=5077 request to answer 0.4/5.9/168.4 arrival 151.2/198.1/215.0 
Z3 | updates/s=6.5 | KB/update=5079 request to answer 0.2/8.1/145.2 arrival 143.8/187.1/197.9 
A | updates/s=6.9 | KB/update=5414 request to answer 0.4/8.8/149.4 arrival 138.7/145.5/145.8 
A | updates/s=6.9 | KB/update=5415 request to answer 0.4/6.7/143.6 arrival 138.7/143.2/146.9 
A | updates/s=7.0 | KB/update=5414 request to answer 0.3/1.3/145.3 arrival 138.6/144.0/150.3 
B2 | updates/s=6.9 | KB/update=5417 request to answer 0.3/8.4/171.4 arrival 136.0/173.0/174.0 
B2 | updates/s=6.9 | KB/update=5417 request to answer 0.4/9.0/167.3 arrival 140.7/159.3/162.8 
B2 | updates/s=7.4 | KB/update=5418 request to answer 0.3/6.2/184.9 arrival 122.9/171.4/173.6 
E2 | updates/s=6.7 | KB/update=5418 request to answer 0.3/9.0/150.8 arrival 149.6/181.0/193.5 
E2 | updates/s=7.0 | KB/update=5417 request to answer 0.3/8.3/165.9 arrival 135.8/163.1/170.7 
E2 | updates/s=7.2 | KB/update=5416 request to answer 0.2/6.1/161.7 arrival 129.9/165.6/166.7 
E3 | updates/s=6.9 | KB/update=5416 request to answer 0.3/7.3/152.0 arrival 141.5/170.8/179.2 
E3 | updates/s=7.2 | KB/update=5417 request to answer 0.2/4.2/151.5 arrival 136.7/159.2/175.2 
E3 | updates/s=6.7 | KB/update=5417 request to answer 0.4/6.6/156.0 arrival 143.4/170.2/192.7
```

## Are the pictures right?

Here the client draws, and compares every pixel with the content. `02`: way A, or ZRLE, with 2 at once; `03`: 3 at once; `13`: B3; `23`: E3.

`text`:

```
02:zrle 1920x1080 seconds=4.0 updates/s=39.0 pictures/s=39.0 of 57.7 rects/update=17.0 KB/update=5 pictures that differ=0 most=0 mean of those=0.00
03:zrle 1920x1080 seconds=4.0 updates/s=44.0 pictures/s=44.0 of 59.7 rects/update=17.0 KB/update=5 pictures that differ=0 most=0 mean of those=0.00
02:tight 1920x1080 seconds=4.0 updates/s=29.0 pictures/s=29.0 of 60.7 rects/update=17.0 KB/update=4 pictures that differ=0 most=0 mean of those=0.00
13:tight 1920x1080 seconds=4.0 updates/s=47.9 pictures/s=47.9 of 59.7 rects/update=17.0 KB/update=4 pictures that differ=0 most=0 mean of those=0.00
23:tight 1920x1080 seconds=4.0 updates/s=44.4 pictures/s=44.4 of 60.6 rects/update=17.0 KB/update=4 pictures that differ=0 most=0 mean of those=0.00
23:jpeg 1920x1080 seconds=4.0 updates/s=29.3 pictures/s=29.3 of 59.5 rects/update=17.0 KB/update=4 pictures that differ=0 most=0 mean of those=0.00
```

`full`:

```
02:zrle 1920x1080 seconds=4.0 updates/s=20.7 pictures/s=20.7 of 55.9 rects/update=17.0 KB/update=1 pictures that differ=0 most=0 mean of those=0.00
03:zrle 1920x1080 seconds=4.0 updates/s=21.7 pictures/s=21.7 of 59.9 rects/update=17.0 KB/update=1 pictures that differ=0 most=0 mean of those=0.00
02:tight 1920x1080 seconds=4.1 updates/s=16.5 pictures/s=16.5 of 59.2 rects/update=17.0 KB/update=1 pictures that differ=0 most=0 mean of those=0.00
13:tight 1920x1080 seconds=4.0 updates/s=28.4 pictures/s=28.4 of 59.2 rects/update=17.0 KB/update=1 pictures that differ=0 most=0 mean of those=0.00
23:tight 1920x1080 seconds=4.0 updates/s=27.9 pictures/s=27.9 of 58.9 rects/update=17.0 KB/update=1 pictures that differ=0 most=0 mean of those=0.00
23:jpeg 1920x1080 seconds=4.1 updates/s=13.6 pictures/s=13.6 of 60.5 rects/update=89.9 KB/update=1 pictures that differ=55 most=41 mean of those=0.19
```
