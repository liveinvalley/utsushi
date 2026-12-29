# Test stack for the keyboard tests before P4

utsushi on Windows Server 2025 (its console, English display, English and Japanese input), and Guacamole from the fixed commits of [ADR-020](../../docs/decisions.md) on a Linux instance. No port is open to the internet: the browser reaches Guacamole through a port forwarded by Systems Manager.

Needs AWS credentials, a region, Node.js, the AWS CLI and its [Session Manager plugin](https://docs.aws.amazon.com/systems-manager/latest/userguide/session-manager-working-with-install-plugin.html) on the `PATH`.

```
npm ci
./run.sh deploy
./run.sh guacamole          # builds guacd and the web application, starts both
./run.sh windows <folder> [us|jis]   # <folder>: utsushi.exe and utsushi-helper.exe of the CI artefact utsushi-x64
./run.sh keyboard           # once tester is signed in: the keyboard type that Windows reports
./run.sh passwords          # Guacamole user "owner"; Windows user "tester"; VNC
./run.sh forward            # leave running; open http://localhost:18080/guacamole/
./run.sh forward vnc        # leave running; TigerVNC to localhost::15900, without Guacamole
./run.sh cad on             # the sign-in and lock screens ask for Ctrl+Alt+Del; "cad off": they do not
./run.sh probe <utsushi-probe.exe>   # installs the probe and its service (CI artefact utsushi-probe-x64)
./run.sh rdp                # an RDP session of the user "rdptester", by FreeRDP on the Linux instance
./run.sh rdp-end
./run.sh log
./run.sh destroy
```

- **`jis`** sets four values under `i8042prt\Parameters`, as the [AppStream documentation](https://docs.aws.amazon.com/appstream2/latest/developerguide/special-considerations-japanese-language-settings.html) gives them. [Microsoft](https://learn.microsoft.com/en-us/windows-hardware/drivers/hid/ps-2--i8042prt--driver) documents only that type and subtype can be overridden there. **Check with `./run.sh keyboard` that it says type 7** before testing.
- `guacamole` is needed only for tests with Guacamole.
- The sign-in screen does not ask for Ctrl+Alt+Del (`DisableCAD`), because utsushi cannot send it before P4.
- The passwords are generated in Secrets Manager. That of `tester` can be typed by hand and has symbols that sit on different keys of a JIS and a US keyboard.
- **Run `./run.sh destroy` when you are done.** It deletes everything, the log included.
