# P0 test stack for platform C

Runs the probe on Windows Server 2025 in EC2 without manual steps. A second instance opens an RDP session with FreeRDP, so that the tests of an RDP session can run unattended. Both instances are reached through Systems Manager only; no port is open to the internet.

It covers most of `docs/p0/hardware-test-procedure.md` for platform C: capture and input on the console and in an RDP session, lock, UAC prompt, sign-out, RDP disconnect and reconnect, a resolution change by reconnecting, and test 9 (`SendSAS`). Not covered: the Microsoft RDP client (test 7), a second duplication user (test 8), unlock and sign-in during a capture.

A server is not Windows 11: there an RDP connection takes over the user's session. That case needs platform A or B.

## Cost and clean-up

One `t3.medium` Windows instance and one `t3.small` Linux instance, a bucket and a secret: a few cents per hour. **Run `./run.sh destroy` when you are done.** The bucket, with all logs and screenshots, is deleted with the stack.

## Use

Needs AWS credentials, a region, Node.js and the AWS CLI. Once per account and region: `npx cdk bootstrap`.

```
npm ci
./run.sh deploy
./run.sh install <path to utsushi-probe.exe for x64>
./run.sh console      # before anybody has signed in
./run.sh connect      # opens the RDP session
./run.sh rdp
./run.sh states       # lock, UAC, resolution, disconnect, sign-out, console with a user
./run.sh logs         # copies logs and screenshots to work/logs
./run.sh destroy
```

Wait a few minutes after `deploy`: the instances install their software on first start. Summarise the logs with `scripts/summarise-probe-logs.py`. Do not commit `work/`.

## Notes

- The test user is `probe`, a member of Administrators. Its password is generated in Secrets Manager; the scripts never print it. On the client instance it appears on the command line of FreeRDP while the session is open.
- Package versions are pinned in `package.json` and `package-lock.json`. The two machine images are the latest ones at deploy time; note their ids with the results.
