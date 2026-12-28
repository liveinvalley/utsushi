# Test stack for the keyboard tests before P4

utsushi on Windows Server 2025 (its console, English display, English and Japanese input), and Guacamole from the fixed commits of [ADR-020](../../docs/decisions.md) on a Linux instance. No port is open to the internet: the browser reaches Guacamole through a port forwarded by Systems Manager.

Needs AWS credentials, a region, Node.js, the AWS CLI and its Session Manager plugin.

```
npm ci
./run.sh deploy
./run.sh guacamole          # builds guacd and the web application, starts both
./run.sh windows <folder>   # <folder>: utsushi.exe and utsushi-helper.exe of the CI artefact utsushi-x64
./run.sh passwords          # Guacamole user "owner"; Windows user "tester"
./run.sh forward            # leave running; open http://localhost:18080/guacamole/
./run.sh log
./run.sh destroy
```

- The sign-in screen does not ask for Ctrl+Alt+Del (`DisableCAD`), because utsushi cannot send it before P4.
- The passwords are generated in Secrets Manager. That of `tester` can be typed by hand and has symbols that sit on different keys of a JIS and a US keyboard.
- **Run `./run.sh destroy` when you are done.** It deletes everything, the log included.
