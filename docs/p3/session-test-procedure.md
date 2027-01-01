# P3 session test procedure

For the Owner, stage 7 of the [P3 instruction](../instructions/p3.md). It runs on platform B (Windows 11 arm64, Adreno), then A (Windows 11 Pro x64, Intel), then C (Windows Server 2025 on EC2), with the service installed as LocalSystem.

So far the service has run with one real session only, on the CI runners. Two sessions at once were tested on Linux with fake helpers. If a step does not work as written, note what happened and go on.

## Test plan

The checks have the numbers of stage 7. Checks 9 and 10 (several monitors, rotation) are in section 5. They run on one machine only, A or B, whichever takes the second monitor.

| # | Check | B | A | C | What it adds |
|---|---|---|---|---|---|
| 6 | Lock and unlock the console | ✓ | ✓ | — | The hold of the black first picture, on the two GPUs that showed it |
| 1 | Console and RDP at once | ✓ | ✓ | — | Two helpers in two sessions, on Windows for the first time |
| 7 | End one of the two helpers | ✓ | — | — | The clients of the other session do not notice |
| 2 | `follow`: to the RDP session and back | ✓ | — | — | A move with another size, through Guacamole too; releases at the moment the console leaves a session |
| 3 | `on_connect`: RDP away for 30 s | ✓ | — | — | A long `NOT_FOUND` |
| 8 | GDI fallback | — | ✓ | — | The way back from GDI to duplication (P2, F14) |
| 4 | Microsoft client minimised | — | ✓ | — | A long `E_ACCESSDENIED` |
| 5 | Sign out in the RDP session | — | ✓ | — | A session that ends under a binding; the order of exit and logoff on x64 |
| 11 | Two RDP sessions | — | — | ✓ | "The one connected last", and `rdp:user` |
| 12 | Disconnect and reconnect | — | — | ✓ | The session that lives for about a second |
| 13 | Microsoft client minimised | — | — | ✓ | The same against a server (design §17 item 10) |
| 14 | Sign in through VNC, without NLA | — | — | ✓ | The sign-in screen of an RDP session |
| 9 | Two monitors with different scaling | one of the two | | — | Places and pointer on real outputs, also left of the primary one; whether `GetSystemMetrics` gives physical pixels there (os-constraints A5) |
| 10 | One monitor rotated by 90° | the same machine | | — | Which way Windows turns the picture (os-constraints A10), and the pointer's shape there |

Do them in the order of this table, one platform after the other.

**Pass, for every check:**

- the viewer shows and operates the screen named, as you see it;
- the log has the same `connection{id=…}` before and after;
- the log has no `closing` line for that connection.

## 0. Before you start

- **VNC is not encrypted.** What you type in a viewer travels in clear text, Windows passwords too. On B and A use a home network, and unlock at the machine itself where the step says so. On C the traffic crosses the internet: use only the throwaway accounts of section 4, never a password that you use elsewhere.
- **Client device**: the Windows PC of the P2 tests, with the TigerVNC viewer, the Microsoft client (`mstsc`), and Docker with Guacamole ([P1 procedure, section 1](../p1/client-test-procedure.md#1-client-device-once)).
- **Type Windows passwords into the Microsoft client or at the machine**, not into a viewer, unless a step says otherwise.
- **B needs a second account**, below `<second>`, that may sign in by RDP (Settings → System → Remote Desktop → Remote Desktop users). A second user gets a session of their own there, so the clients really move. On A you connect as yourself: your session itself goes from the console to RDP.
- A Windows 11 machine has one active session. While RDP is connected, the console shows a lock or logon screen of a new session. That is what the `console` listener must show then.
- The executables are unsigned. If Smart App Control blocks them, note that and stop on that machine; do not switch it off.
- The listener that is bound to no session shows the **placeholder**: one colour with a crossed-out monitor.

## 1. Install on B and A

1. Set the network to **Private**, and switch Remote Desktop on (Settings → System → Remote Desktop).
2. Record the machine: edition, version and build (`winver`); GPU; resolution and scaling; keyboard layout.
3. Download `utsushi-arm64` (B) or `utsushi-x64` (A) of the newest successful CI run on `main`, for example in the devcontainer: `gh run download <run id> --name utsushi-arm64 --dir p3-arm64`. Copy `utsushi.exe` and `utsushi-helper.exe` to the `Downloads` folder of the machine.
4. Open **Command Prompt as administrator** and paste, with `test1234` replaced by a test VNC password of up to 8 characters (no space before `>`):

   ```
   mkdir "C:\Program Files\utsushi"
   copy /y "%USERPROFILE%\Downloads\utsushi.exe" "C:\Program Files\utsushi\"
   copy /y "%USERPROFILE%\Downloads\utsushi-helper.exe" "C:\Program Files\utsushi\"
   mkdir C:\ProgramData\utsushi
   icacls C:\ProgramData\utsushi /inheritance:r /grant:r *S-1-5-32-544:(OI)(CI)F *S-1-5-18:(OI)(CI)F
   echo test1234>C:\ProgramData\utsushi\password.txt
   ```

5. Write the configuration file. Paste all of it; the prompt says `More?` until the last line:

   ```
   > C:\ProgramData\utsushi\utsushi.toml (
   echo [[listener]]
   echo name = 'console'
   echo bind = '0.0.0.0:5900'
   echo password_file = 'C:\ProgramData\utsushi\password.txt'
   echo select = ['console']
   echo [[listener]]
   echo name = 'rdp'
   echo bind = '0.0.0.0:5901'
   echo password_file = 'C:\ProgramData\utsushi\password.txt'
   echo select = ['rdp:active']
   echo trust_all_rdp_users = true
   echo [[listener]]
   echo name = 'operate'
   echo bind = '0.0.0.0:5902'
   echo password_file = 'C:\ProgramData\utsushi\password.txt'
   echo select = ['rdp:active', 'console']
   echo trust_all_rdp_users = true
   echo rebind = 'follow'
   echo [[listener]]
   echo name = 'stay'
   echo bind = '0.0.0.0:5903'
   echo password_file = 'C:\ProgramData\utsushi\password.txt'
   echo select = ['rdp:active']
   echo trust_all_rdp_users = true
   echo rebind = 'on_connect'
   )
   type C:\ProgramData\utsushi\utsushi.toml
   ```

   `type` must show the four listeners.
6. Create the service and the firewall rule for its four ports. The rule for RDP (3389) is another one, which Windows switches on together with Remote Desktop.

   ```
   sc.exe create utsushi binPath= "\"C:\Program Files\utsushi\utsushi.exe\" service --config C:\ProgramData\utsushi\utsushi.toml --log C:\ProgramData\utsushi\utsushi.log" start= demand
   netsh advfirewall firewall add rule name="utsushi P3" dir=in action=allow protocol=TCP localport=5900-5903 profile=private program="C:\Program Files\utsushi\utsushi.exe"
   sc.exe start utsushi
   ```

7. Look at the log, and leave this window open:

   ```
   powershell -c "Get-Content C:\ProgramData\utsushi\utsushi.log -Wait -Tail 40 | Select-String -NotMatch 'last 10 s','capture summary'"
   ```

   - four warnings `listener "…": listening on a non-loopback address …`;
   - `console session console=Some(<n>) previous=None`; `<n>` is your session;
   - `session list changed sessions=… took_us=…`, then one `session appeared session=… state=… signed_in=… protocol=…` for each session, session 0 too;
   - `binding changed listener="console" from=None to=Some(<n>) selector="console" place=Some(0)`, and the same for `operate` with `place=Some(1)`;
   - `listening listener=…` four times, and `helper started helper=1 session=<n> pid=…`.

   If the service stops at once, the last `ERROR` line names the listener and the key that are wrong.
8. `ipconfig` gives the machine's address, below `<ip>`.

To read the log later without waiting for new lines, open it in Notepad as administrator.

**During the checks note only the time at the start of each check and what you see.** The session numbers and connection ids are in the log and can be read from it afterwards. Only check 7 needs a number while it runs, and says how to get it. The times in the log are UTC.

## 2. Platform B

Start signed in at B's own screen, with no RDP connection.

### Check 6: lock and unlock the console

1. Connect TigerVNC to `<ip>:5900`.
2. In the viewer: Start → your account picture → **Lock**. Watch the moment of the change: is the viewer black in between?
3. Unlock **at the machine**. Then lock and unlock once more: Windows need not present the black picture each time.

Log, each in `session{id=<n>}`:

- `first picture after creating the duplication desktop=Winlogon black=true` (or `black=false`: then nothing was held);
- for each `black=true`: `black first picture was held back held_ms=<t> ended_by=the next picture`. `<t>` is expected to be 130 to 450. `ended_by=the time limit` with about 1000 means that no other picture came within the second.

### Check 1: console and RDP at once

1. Leave the viewer on 5900. Connect a second TigerVNC to `<ip>:5901`: it shows the placeholder.
2. On the client device: `mstsc /v:<ip> /w:1280 /h:720`, as `<second>`. There are two questions, on two screens: the RDP window says that another user is signed in (answer **Yes**), then B asks **on its own screen** whether to let the other user in (allow it there; without an answer Windows goes on by itself after about 30 s).
3. The viewer on 5901 shows the desktop of `<second>`. Open Notepad in it and type `rdp`: the text appears in the RDP window too.
4. The viewer on 5900 shows the lock or logon screen. Press Space in it, type `abc` into the password field if there is one, and delete it. **Do not type a password.**
5. Leave everything connected for check 7.

Log:

- `session appeared session=<r> … protocol=Rdp`, and once signed in `state=Active signed_in=true`;
- `helper started helper=… session=<r>`, with no `starting the helper failed` for `<r>`; then in `session{id=<r>}` `capture back end backend=dxgi`;
- `binding changed listener="rdp" from=None to=Some(<r>) selector="rdp:active" place=Some(0)`, and in the connection of 5901 `moved from=None to=Some(<r>)`;
- `console session console=Some(<m>) previous=…`, `helper started … session=<m>`, and `moved` in the connection of 5900. A `moved … to=None` before it, for less than a second, is expected: Windows names no console session in between.
- no `helper exited … session=<n>`: your own session keeps its helper while it is disconnected.

### Check 7: end one of the two helpers

1. In the **RDP window**: Command Prompt as administrator. If `<second>` is a standard user, the UAC prompt wants the name and password of an administrator of B; type them there, not in a viewer.
2. The window with the log is in your own session and cannot be seen now. Get the console's session here:

   ```
   query session
   ```

   `<m>` is the ID in the line `console`. It can change with every RDP connection.
3. End its helper:

   ```
   taskkill /f /fi "SESSION eq <m>" /im utsushi-helper.exe
   ```

4. At once type a few letters in the viewer on 5901. It goes on without a stop.
5. The viewer on 5900 comes back after about a second.

Log: `helper process exited … code=0x1`, `helper exited … session=<m> … counts_toward_back_off=true`, then `helper started … session=<m>`. In that time no line `helper exited` or `helper started` with `session=<r>`.

If the helper was ended just while it wrote a picture, `the section cannot be read: its mutex was abandoned`, `ending the helper … fault=NoSection` and `terminating the helper` come too. That is no failure.

Then close both viewers. Sign `<second>` out **in the RDP window**, and sign in at B's own screen.

### Checks 2 and 3: `follow` and `on_connect`

One RDP connection serves both.

1. In `home\user-mapping.xml` of Guacamole set `hostname` to `<ip>` and `port` to `5902`. Connect TigerVNC and Guacamole to it. Both show your desktop. Note the two connection ids.
2. In TigerVNC open Notepad and click into its text.
3. Start RDP as in check 1, as `<second>`, but do not allow it yet when B asks. Best start it on another PC than the one with the viewers, for example A: a viewer that loses the focus releases its keys itself, and then step 4 shows nothing. With one PC, note whether the RDP window took the focus before the picture changed.
4. In TigerVNC click into Notepad's text again, **hold the left Shift key**, and now press the button at B's own screen that lets the other user in. Release Shift when the picture has changed.
5. Both clients show the desktop of `<second>`, in the size of the RDP window. Click and type in each.
6. Connect one more TigerVNC to `<ip>:5903`. It shows the same desktop.
7. Close the RDP window (disconnect, do not sign out). The clients on 5902 go back to the console, and the viewer on 5903 **keeps the last picture**.
8. Wait 30 s, then connect again as `<second>`, and allow it at B. The viewer on 5903 goes on: open and close the Start menu in it.
9. Close the RDP window, unlock B at its own screen, and type `abc` into the Notepad of step 2, at the machine: it must come in lower case.

Log for check 2, for both ids:

- `moved from=Some(<n>) to=Some(<r>)`, perhaps with `to=None` in between, and after step 7 `moved … to=Some(<console's session>)`;
- after step 4, `capture summary … refused_inputs=<a> retried_releases=<b>` in `session{id=<n>}` (search for `refused_inputs=`). `<a>` over 0: Windows refused the release at that moment. Then the later lines must show `<b>` over 0 and end with `refused_inputs=0`: the retry got through. All 0: Windows took it at once.

Log for check 3:

- `session changed session=<r> state=Disconnected …`, then in `session{id=<r>}` `capture error … error=DXGI_ERROR_NOT_FOUND` (once, however long it lasts);
- after step 8 `session changed session=<r> state=Active …` and `capture recovered`;
- in between no `ending the helper` and no `helper exited … session=<r>`, and no `moved` for the connection of 5903.

If B has the second monitor, do section 5 now. Go on with section 6 (hand over), then remove utsushi from B.

## 3. Platform A

Install as in section 1. Start signed in at A's own screen, with no RDP connection.

### Check 6: lock and unlock the console

As on B, but **unlock from the viewer**: this is also P2's check 1 with the final code, which A has not run. The password travels in clear text through your home network; if you do not want that, use a local test account. The log lines are those of check 6 on B, and `helper desktop switched desktop=Winlogon`, later `desktop=Default`.

### Check 8: GDI fallback

The P0 probe is needed: CI artefact `utsushi-probe-x64`, copied as in the [P0 procedure](../p0/hardware-test-procedure.md#1-install).

1. Disconnect the viewer and wait 15 s, until `capture paused`.
2. In a Command Prompt **not** as administrator, at the machine:

   ```
   set P="C:\Program Files\utsushi-probe\utsushi-probe.exe"
   for /l %i in (1,1,4) do start "" /min %P% dup --duration 60 --label p3-check8
   ```

3. Connect TigerVNC to `<ip>:5900` at once. The picture comes, more slowly. Move a window.
4. When the four windows have closed, wait 6 s. The picture is smooth again.

Log, in `session{id=<n>}`: `capture error … error=DXGI_ERROR_NOT_CURRENTLY_AVAILABLE`, `capture back end backend=gdi`; after the probes end, `capture back end backend=dxgi previous=gdi` within about 5 s.

### Check 1: console and RDP at once

1. Viewers on `<ip>:5900` and `<ip>:5901`, the second with the placeholder.
2. `mstsc /v:<ip> /w:1280 /h:720`, **as yourself**. Your session goes to the RDP window.
3. The viewer on 5901 shows your desktop: type `rdp` into Notepad there, and see it in the RDP window. The viewer on 5900 shows the lock or logon screen: press Space and type `abc`, and delete it. **Do not type a password.**
4. Leave everything connected.

Log:

- `session changed session=<n> … protocol=Rdp … previous_protocol=Console`: the same session. No helper of `<n>` ends or starts.
- `binding changed listener="rdp" from=None to=Some(<n>) …`;
- `console session console=Some(<m>)`, `helper started … session=<m>`, and `moved` in the connection of 5900.

### Check 4: Microsoft client minimised

1. Minimise the RDP window for 30 s. The viewer on 5901 stands still.
2. Restore it. The viewer goes on; open and close the Start menu in it.

Log, in `session{id=<n>}`: `capture error … error=E_ACCESSDENIED` once, then `capture recovered`. In between no `watchdog: the helper is stuck`, no `ending the helper`, no `helper exited`.

### Check 5: sign out in the RDP session

1. In the viewer on 5901: Start → your account picture → **Sign out**. The RDP window closes, and the viewer shows the placeholder.

Log, with the time of each line:

- `helper process exited helper=<k> …` and `session change event="logoff" session=<n>`. Note the time between them, and which came first.
- `the session has signed out session=<n>`, `binding changed listener="rdp" from=Some(<n>) to=None selector="none"`, and `moved from=Some(<n>) to=None` for the same connection;
- after the `logoff` line no `helper started … session=<n>`.

If A has the second monitor, do section 5 now. Go on with section 6, then remove utsushi from A.

## 4. Platform C (EC2)

### 4.1 Prepare

1. Deploy the stack of [tools/p0-ec2](../../tools/p0-ec2/README.md): `./run.sh deploy`. Its account `probe` is an administrator with a generated password, which `aws secretsmanager get-secret-value --secret-id <SecretArn> --query SecretString --output text` prints.
2. In the EC2 console add two inbound rules to the security group of the Windows instance, both with the source **My IP**: TCP 3389, and TCP 5901-5903. **Never `0.0.0.0/0`.** They go away with the stack.
3. `<ip>` is the instance's public IPv4 address. Connect: `mstsc /v:<ip> /w:1280 /h:720`, as `probe`. This is window 1. If the client reports `0x3000008` and the server has no record of the connection, the client may be set to use an RD Gateway: connect with a file as in check 14, step 3, with the user name and without the line `enablecredsspsupport`.
4. Copy `utsushi.exe` and `utsushi-helper.exe` of the artefact `utsushi-x64` through the clipboard of the RDP window to the `Downloads` folder.
5. In a Command Prompt as administrator, with a test VNC password for `test1234`, and a throwaway password for `<password>` that the server's rules accept (8 characters or more, three kinds):

   ```
   mkdir "C:\Program Files\utsushi"
   copy /y "%USERPROFILE%\Downloads\utsushi.exe" "C:\Program Files\utsushi\"
   copy /y "%USERPROFILE%\Downloads\utsushi-helper.exe" "C:\Program Files\utsushi\"
   mkdir C:\ProgramData\utsushi
   icacls C:\ProgramData\utsushi /inheritance:r /grant:r *S-1-5-32-544:(OI)(CI)F *S-1-5-18:(OI)(CI)F
   echo test1234>C:\ProgramData\utsushi\password.txt
   net user probe2 <password> /add
   net localgroup "Remote Desktop Users" probe2 /add
   ```

6. The configuration file:

   ```
   > C:\ProgramData\utsushi\utsushi.toml (
   echo [[listener]]
   echo name = 'rdp'
   echo bind = '0.0.0.0:5901'
   echo password_file = 'C:\ProgramData\utsushi\password.txt'
   echo select = ['rdp:active']
   echo trust_all_rdp_users = true
   echo [[listener]]
   echo name = 'first'
   echo bind = '0.0.0.0:5902'
   echo password_file = 'C:\ProgramData\utsushi\password.txt'
   echo select = ['rdp:user=probe']
   echo [[listener]]
   echo name = 'signin'
   echo bind = '0.0.0.0:5903'
   echo password_file = 'C:\ProgramData\utsushi\password.txt'
   echo select = ['rdp:active', 'rdp:signin', 'console']
   echo trust_all_rdp_users = true
   echo trust_all_rdp_clients = true
   echo rebind = 'follow'
   )
   ```

7. The service, and the rule of the Windows firewall. The network of an instance need not be private, so the rule holds for every profile; the security group is what keeps others out.

   ```
   sc.exe create utsushi binPath= "\"C:\Program Files\utsushi\utsushi.exe\" service --config C:\ProgramData\utsushi\utsushi.toml --log C:\ProgramData\utsushi\utsushi.log" start= demand
   netsh advfirewall firewall add rule name="utsushi P3" dir=in action=allow protocol=TCP localport=5901-5903 profile=any program="C:\Program Files\utsushi\utsushi.exe"
   sc.exe start utsushi
   ```

   The log shows three listeners, and `helper started` for two sessions: the console's, where nobody is signed in, and that of `probe`, below `<p>`.

### Check 11: two RDP sessions

1. Viewers on `<ip>:5901` and `<ip>:5902`. Both show the desktop of `probe`.
2. Window 2: `mstsc /v:<ip> /w:1024 /h:768 /prompt`, as `probe2`. The viewer on 5901 goes to the desktop of `probe2`; the one on 5902 stays.
3. Type something in each viewer, and look in which RDP window it appears.
4. Close window 2 (disconnect). The viewer on 5901 goes back to `probe`.

Log, with `<q>` for the session of `probe2`:

- `helper started … session=<q>`, while the helpers of the console and of `<p>` run: three at once;
- `binding changed listener="rdp" from=Some(<p>) to=Some(<q>)`, and after step 4 `from=Some(<q>) to=Some(<p>)`;
- no `binding changed` for `listener="first"`, and no `moved` in its connection.

Then connect window 2 again, sign `probe2` out in it, and close the viewers.

### Check 12: disconnect and reconnect

1. A viewer on `<ip>:5903`: the desktop of `probe`.
2. Close window 1. The viewer shows the console: the logon screen of the server.
3. Wait 10 s, and connect as `probe` again. The viewer returns to the desktop.
4. Do steps 2 and 3 twice more: how long the short session lives may differ.

Log, after each reconnect:

- **the short session** `<x>`: `session appeared session=<x> state=… signed_in=… protocol=…`, perhaps `session changed session=<x> …`, and `session gone session=<x> …`. Its life is the time from the first to the last. Copy these lines into the results: they decide about the 3 s of `rdp:signin`. If there is no such line, `session change event=… session=<x>` with an id that is neither `<p>` nor the console's shows that it was there between two readings.
- `binding changed listener="signin"` only twice for each round: from `<p>` to the console's session, and back. Never `to=Some(<x>)`.
- if a start in `<x>` failed or its helper died: `starting the helper failed`, or `helper exited … session=<x>`. The lines for `<p>` and the console must keep their `next_delay_s`, and no helper of theirs ends.

### Check 13: Microsoft client minimised

1. With the viewer still on 5903 and window 1 connected, minimise window 1 for 30 s, then restore it. Open and close the Start menu in the viewer.

Log: as check 4, in `session{id=<p>}`. If there is no `capture error` at all, the server goes on drawing for a minimised client; note whether the viewer went on during the 30 s.

### Check 14: sign in through VNC, without NLA

**The password that you type here in the viewer crosses the internet in clear text.** Use `probe2`, whose password is good for nothing else, and not `probe`, which is an administrator.

1. In window 1, in a Command Prompt as administrator, switch Network Level Authentication off:

   ```
   powershell -c "(Get-WmiObject -Class Win32_TSGeneralSetting -Namespace root\cimv2\TerminalServices -Authentication PacketPrivacy -Filter \"TerminalName='RDP-Tcp'\").SetUserAuthenticationRequired(0)"
   powershell -c "(Get-WmiObject -Class Win32_TSGeneralSetting -Namespace root\cimv2\TerminalServices -Authentication PacketPrivacy -Filter \"TerminalName='RDP-Tcp'\").UserAuthenticationRequired"
   ```

   The second prints `0`. The [class page](https://learn.microsoft.com/en-us/windows/win32/termserv/win32-tsgeneralsetting) says that "window stations not associated with the console session cannot access the methods and properties of this class", and window 1 is not the console. If the commands fail, or print `1`: `SystemPropertiesRemote.exe`, clear the box about Network Level Authentication, OK; and set it again there in step 6. No page says when the change takes effect; if the server refuses the connection in step 3, note it.
2. Close window 1. The viewer on 5903 shows the console.
3. On the client device, in a Command Prompt, with the address for `<ip>`. The file makes the Microsoft client connect without signing in first:

   ```
   > "%TEMP%\signin.rdp" (
   echo full address:s:<ip>
   echo enablecredsspsupport:i:0
   echo gatewayusagemethod:i:0
   echo gatewayprofileusagemethod:i:1
   echo screen mode id:i:1
   echo desktopwidth:i:1280
   echo desktopheight:i:720
   )
   mstsc "%TEMP%\signin.rdp"
   ```

   If the client asks for a user, enter nothing that signs in; the RDP window must show the sign-in screen of the server. Type nothing in it.
4. Wait 10 s. After 3 to 4 s the viewer shows the same sign-in screen.
5. **In the viewer**, sign in as `probe2`. Do it within a minute: the server may close a connection on which nobody signs in. The desktop appears in the viewer and in the RDP window.
6. Sign `probe2` out, connect window 1 again as `probe`, and **switch Network Level Authentication on again**:

   ```
   powershell -c "(Get-WmiObject -Class Win32_TSGeneralSetting -Namespace root\cimv2\TerminalServices -Authentication PacketPrivacy -Filter \"TerminalName='RDP-Tcp'\").SetUserAuthenticationRequired(1)"
   powershell -c "(Get-WmiObject -Class Win32_TSGeneralSetting -Namespace root\cimv2\TerminalServices -Authentication PacketPrivacy -Filter \"TerminalName='RDP-Tcp'\").UserAuthenticationRequired"
   ```

   The second prints `1`.

Log, with `<s>` for the new session:

- `session appeared session=<s> state=Connected signed_in=false protocol=Rdp`;
- 3 to 4 s later `binding changed listener="signin" from=Some(<console>) to=Some(<s>) selector="rdp:signin" place=Some(1)`, and `moved` in the connection;
- in `session{id=<s>}` `helper desktop switched desktop=Winlogon`, and at the sign-in `desktop=Default`;
- at the sign-in `session changed session=<s> state=Active signed_in=true …`, and **no** `moved` after it until you sign out.

Go on with section 6. Then `./run.sh destroy`: it removes the instance, its accounts and the rules of the security group.

## 5. Several monitors

On the machine that takes the second monitor, installed as in section 1, signed in at its own screen, with no RDP connection. For the two checks three listeners show `all`, `primary` and the output 1 at the same time.

### 5.1 Prepare

1. Connect the second monitor. Settings → System → Display → **Extend these displays**. Give the two monitors **different scaling**, for example 150 % and 100 %. Drag the second monitor to the **left** of the main one, with its top edge lower or higher, and press Apply.
2. In a Command Prompt as administrator:

   ```
   sc.exe stop utsushi
   timeout /t 5
   > C:\ProgramData\utsushi\monitors.toml (
   echo [[listener]]
   echo name = 'all'
   echo bind = '0.0.0.0:5900'
   echo password_file = 'C:\ProgramData\utsushi\password.txt'
   echo select = ['console']
   echo monitor = 'all'
   echo [[listener]]
   echo name = 'primary'
   echo bind = '0.0.0.0:5901'
   echo password_file = 'C:\ProgramData\utsushi\password.txt'
   echo select = ['console']
   echo monitor = 'primary'
   echo [[listener]]
   echo name = 'second'
   echo bind = '0.0.0.0:5902'
   echo password_file = 'C:\ProgramData\utsushi\password.txt'
   echo select = ['console']
   echo monitor = 1
   )
   type C:\ProgramData\utsushi\monitors.toml
   sc.exe config utsushi binPath= "\"C:\Program Files\utsushi\utsushi.exe\" service --config C:\ProgramData\utsushi\monitors.toml --log C:\ProgramData\utsushi\utsushi.log"
   sc.exe start utsushi
   ```

3. Look at the log as in section 1, step 7. In `session{id=<n>}`:

   - `output number=0 output=\\.\DISPLAY… left=0 top=0 width=… height=…`, the main monitor, and `output number=1 output=\\.\DISPLAY… left=-… top=… width=… height=…`, the second one. Width and height are the **full resolutions** that Settings shows, not divided by the scaling;
   - `screen size width=… height=… arrangement=… outputs=2`: the box around both;
   - `capture back end backend=dxgi number=0`, and the same with `number=1`.

**Stop here and send the log if there is a line `the frame is not at the place of the virtual screen frame=… screen=…` that stays the last word** (one during a change of the settings, followed by a new `screen size`, does not count). It means that assumption A5 is wrong: the two values are what is needed.

### Check 9: two monitors with different scaling

1. Connect three viewers: `<ip>:5900` shows both monitors as they stand, and black where there is none; `<ip>:5901` shows the main monitor only; `<ip>:5902` shows the second one only.
2. Open Notepad on each monitor and maximise it. In each viewer, on each monitor that it shows, open the **File** menu with a click (top left), and click the **minimise** button (top right); then bring the window back with a click on the taskbar. The click must land on the thing under the viewer's pointer. The buttons are small: an error in the scaling shows on the far side of the monitor first.
3. In the viewer on 5900 drag a Notepad that is not maximised from one monitor to the other, and back. It arrives, and leaves nothing behind.
4. Settings → System → Display → **Show only on** the main monitor. The viewer on 5902 shows the placeholder, 5901 goes on, and 5900 shows the main monitor alone. Then **Extend these displays** again: the viewer on 5902 shows the second monitor again, without a new connection.

Log:

- after each change in step 4 new `output number=…` lines and one `screen size …` with the number of outputs;
- in the connection of 5902 ``the session has no such output as `monitor` names; showing the placeholder``, then ``the output that `monitor` names is there again``;
- in between no `watchdog: the helper is stuck`, no `ending the helper`, no `helper exited`.

### Check 10: one monitor rotated by 90°

1. Settings → System → Display → the second monitor → Display orientation → **Portrait** → Keep changes.
2. The viewers on 5902 and 5900 show the second monitor **upright**: text reads as on the monitor when you turn your head with it (or turn the monitor itself).
3. In the viewer on 5902 repeat step 2 of check 9 on that monitor, then drag a window over it, and scroll a long text. Nothing is left behind, and nothing appears at a wrong place.
4. In the viewer on 5902 move the pointer over text (an I-beam). Is it upright, or turned by 90°? Windows' documentation does not say. Note it.
5. Set the orientation back to **Landscape**.

If the picture is upside down, note that and try **Portrait (flipped)** too. Otherwise the other angles add nothing: the arithmetic for them is proved and tested, and only the direction was not known.

Log, after step 1: `output number=1 …` with width and height exchanged; `desktop duplication created … rotation=2`; no `the picture does not fit the output's place`.

Afterwards bring the monitors back to how they were.

## 6. Hand over, and remove

1. In a Command Prompt as administrator:

   ```
   sc.exe stop utsushi
   timeout /t 5
   copy /y C:\ProgramData\utsushi\utsushi.log "%USERPROFILE%\Downloads\utsushi-p3.log"
   findstr /c:"readings of the session list" "%USERPROFILE%\Downloads\utsushi-p3.log"
   ```

   The last command prints how long the readings of the session list took on this machine (`mean_us`, `longest_us`). CI has measured them with one session only.
2. Hand over the log and the table below. The log has no user names from the session list, but the helper's lines and the addresses of your devices are in it; say if something is to be removed first. The Implementer puts them into `docs/p3/results/<platform>/`.
3. On B and A, remove utsushi:

   ```
   sc.exe delete utsushi
   netsh advfirewall firewall delete rule name="utsushi P3"
   rmdir /s /q C:\ProgramData\utsushi
   rmdir /s /q "C:\Program Files\utsushi"
   ```

   Set `port` in Guacamole's `user-mapping.xml` back to `5900`.

```
# P3 session tests, platform <B, A or C>

Machine: … (edition, build, x64/arm64, GPU, resolution and scaling, keyboard layout) · date: … · utsushi from CI run …
Client device: OS; TigerVNC viewer …; Guacamole … (check 2)
Sessions: own <n>, …

| # | Check | Time | Connection id(s) | Shown and operated | Same id, no `closing` | Notes |
|---|---|---|---|---|---|---|
| 6 | Lock, unlock | | | | | black in the viewer: yes/no; held_ms=… |
| 1 | Console and RDP | | | 5900: · 5901: | | |
| 7 | End one helper (B) | | | 5901 without a stop: yes/no | | |
| 2 | follow (B) | | TigerVNC: · Guacamole: | | | refused_inputs=…, retried_releases=…; `abc` in lower case: yes/no |
| 3 | on_connect (B) | | | last picture stayed: yes/no | | |
| 8 | GDI (A) | | | | | dxgi … s after the probes ended |
| 4 | Minimised (A) | | | | | |
| 5 | Sign out (A) | | | placeholder: yes/no | | exit to logoff: … s |
| 11 | Two RDP sessions (C) | | 5901: · 5902: | | | |
| 12 | Reconnect (C) | | | | | short session: state, signed_in, protocol, life |
| 13 | Minimised (C) | | | | | viewer went on while minimised: yes/no |
| 9 | Two monitors (A or B) | | 5900: · 5901: · 5902: | | | scaling …/…; clicks on the far side land: yes/no; placeholder and back: yes/no |
| 10 | Rotated by 90° (A or B) | | 5902: | | | upright: yes/no; clicks land: yes/no; I-beam: upright/turned |
| 14 | Sign in through VNC (C) | | | | | seconds until the sign-in screen: …; NLA on again: yes |

Notes (anything unusual):
```
