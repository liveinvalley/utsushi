# Test stack for the input tests of P4

utsushi on Windows Server 2025 (its console, English display, English and Japanese input), and Guacamole from the fixed commits of [ADR-020](../../docs/decisions.md) on a Linux instance. No port is open to the internet: the browser reaches Guacamole through a port forwarded by Systems Manager.

Needs AWS credentials, a region, Node.js, the AWS CLI and its [Session Manager plugin](https://docs.aws.amazon.com/systems-manager/latest/userguide/session-manager-working-with-install-plugin.html) on the `PATH`.

```
npm ci
./run.sh deploy
./run.sh guacamole [<jar>]  # builds guacd and the web application, starts both; <jar>: the extension guacamole-remote-ime
./run.sh novnc              # noVNC of ../client-test, on the Linux instance
./run.sh windows <folder> [us|jis]   # <folder>: utsushi.exe and utsushi-helper.exe of the CI artefact utsushi-x64; again for another build or keyboard
./run.sh keyboard           # once tester is signed in: the keyboard type that Windows reports
./run.sh passwords          # Guacamole user "owner"; Windows users "tester", "admintester" (administrator) and "rdptester"; VNC
./run.sh forward            # leave running; open http://localhost:18080/guacamole/
./run.sh forward novnc      # leave running; open http://localhost:16080/vnc.html
./run.sh forward vnc        # leave running; TigerVNC to localhost::15900, without Guacamole: the console, listener "plain"
./run.sh forward vnc-exclusive   # the same for localhost::15902: listener "exclusive"
./run.sh forward vnc-overview    # the same for localhost::15904: listener "overview", after "performance start"
./run.sh forward vnc-rdp    # the same for localhost::15901: the RDP session
./run.sh forward rdp        # leave running; Microsoft client to localhost:13389
./run.sh cad on             # the sign-in and lock screens ask for Ctrl+Alt+Del; "cad off": they do not
./run.sh sas on             # sets the policy that Ctrl+Alt+Del needs, and restarts utsushi; "sas off": removes it
./run.sh debug on           # the log at the level debug; "debug off": as before. Both restart utsushi
./run.sh second-client button|cut   # the second client of check 6 of docs/p4/input-test-procedure.md
./run.sh probe <utsushi-probe.exe>   # installs the probe and its service (CI artefact utsushi-probe-x64)
./run.sh rdp [1920x1080]    # an RDP session of the user "rdptester", by FreeRDP on the Linux instance
./run.sh rdp-end
./run.sh log
./run.sh save-log <file>    # the whole log
./run.sh stop               # between two days of tests; "./run.sh start" goes on
./run.sh destroy
```

- **`jis`** sets four values under `i8042prt\Parameters`, as the [AppStream documentation](https://docs.aws.amazon.com/appstream2/latest/developerguide/special-considerations-japanese-language-settings.html) gives them. [Microsoft](https://learn.microsoft.com/en-us/windows-hardware/drivers/hid/ps-2--i8042prt--driver) documents only that type and subtype can be overridden there. **Check with `./run.sh keyboard` that it says type 7** before testing.
- utsushi has four listeners. 5900 (the console) and 5901 (the RDP session, `rdp:active`, with `trust_all_rdp_users`: every account of this machine is the tester's own) have the [sample for Japanese](../../docs/configuration.md#sample-for-japanese); Guacamole has a connection for each. 5902 (`exclusive`) and 5903 (`plain`) show the console without it, so that TigerVNC's Japanese keys go by scan code.
- `guacamole` is needed only for tests with Guacamole.
- The sign-in screen does not ask for Ctrl+Alt+Del (`DisableCAD`) until `./run.sh cad on`.
- The passwords are generated in Secrets Manager. That of `tester` can be typed by hand and has symbols that sit on different keys of a JIS and a US keyboard.
- **Run `./run.sh destroy` when you are done.** It deletes everything, the log included.

## With a graphics card

For checks that need one. It takes a quota of 4 vCPUs for "Running On-Demand G and VT instances", and `g4dn.xlarge` costs about 0.89 USD an hour (Windows, Tokyo) instead of 0.07.

```
npx cdk diff -c windowsType=g4dn.xlarge   # only InstanceType may change
./run.sh deploy gpu       # stops Windows and starts it as g4dn.xlarge; the disk stays
./run.sh gpu-driver       # once: NVIDIA's driver, a restart, the adapters and the log
./run.sh deploy           # back to t3.medium
```

- **Installing the driver accepts the [NVIDIA GRID Cloud EULA](https://docs.aws.amazon.com/AWSEC2/latest/UserGuide/nvidia-GRID-driver.html).**
- **The disk of 30 GB is too small for the driver.** `gpu-driver` wants about 7 GB free. Enlarge the volume first, with `aws ec2 modify-volume --size 50` and `Resize-Partition` on Windows; not in the CDK app, where another size could replace the instance. A volume cannot be made smaller again.
- Windows shows the sign-in screen and the prompts on the first screen, that of the Microsoft Basic Display Adapter. To have them on the card, disable that adapter (`Disable-PnpDevice`). **Enable it again before `./run.sh deploy`**: `t3.medium` has no other.

## Measuring the speed (P5)

With [rfb-measure](../rfb-measure/README.md), cross-built by `scripts/xbuild.sh`:

```
./run.sh measure-install <folder>   # utsushi.exe, utsushi-helper.exe and rfb-measure.exe; sets the log to debug
./run.sh measure text raw           # tester has to be signed in at the console
./run.sh measure text raw 1920x1080 rdptester   # after "./run.sh rdp 1920x1080"
./run.sh measure-remote raw [5901]  # at once afterwards: the same content, from the Linux instance
```

- The console of `t3.medium` has no size but 800×600: give `800x600`, or use the RDP session.
- With a graphics card, disable the Basic Display Adapter and give the listener `plain` the line `monitor = "primary"`. Otherwise it shows a second, empty screen too.
- `measure-remote` needs `/root/rfb-measure`, built for `x86_64-unknown-linux-gnu`, and the VNC password in `/root/vncpw`. Delete the password afterwards.
- `./run.sh debug off` sets the log back.

The checks of the [P5 test procedure](../../docs/p5/performance-test-procedure.md), on the graphics card and with the Linux instance as the client:

```
./run.sh performance start <folder>   # the files of measure-install, and rfb-measure for x86_64-unknown-linux-gnu
./run.sh performance clients-install  # once: the TigerVNC viewer and a Chromium without a screen, on the Linux instance
./run.sh performance sign-in          # types the name and the password of tester into the sign-in screen
./run.sh performance show full 300    # the content in the session of tester, for 300 s
./run.sh performance login            # guacd: a wrong password, the right one, four sessions at once
./run.sh performance targets [text]   # rates and sizes with each encoding; without a kind, all four
./run.sh performance clients [novnc [still]]   # TigerVNC, noVNC and Guacamole: what each has decoded, compared
./run.sh performance overview         # four clients that watch, and one that operates
./run.sh performance pointer          # the pointer in the overview, and that the overview takes no input
./run.sh performance slow-line        # a client on 2 Mbit/s types
./run.sh performance pictures <folder>   # what clients and pointer have saved
./run.sh performance end              # puts everything back
```

- `clients` needs `./run.sh novnc` and `./run.sh guacamole`. Each client runs by [remote/clients.py](remote/clients.py): the viewer on a screen in memory (Xvfb), the two others in Chromium, driven by Playwright. The picture is read from the client's own canvas or window, so nothing is scaled.
- `login` talks to guacd in its container, as the web application does ([remote/login.py](remote/login.py)).
- The pictures stay in `/root/p5-pictures` on the Linux instance until the stack is destroyed.

`start` disables the Basic Display Adapter, and writes the old configuration beside the new one. **Run `end` before `./run.sh deploy`**, and before `./run.sh windows`, which writes the configuration anew.
