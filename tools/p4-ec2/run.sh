#!/usr/bin/env bash
# Drives the stack for the input tests of P4. See README.md.
set -euo pipefail
cd "$(dirname "$0")"
STACK=UtsushiInputTest
REGION=$(aws configure get region)

output() {
  aws cloudformation describe-stacks --stack-name "$STACK" \
    --query "Stacks[0].Outputs[?OutputKey=='$1'].OutputValue" --output text
}

# ssm <instance id> <document> <command>...: runs the commands and prints their output.
ssm() {
  local instance=$1 document=$2 id status commands
  shift 2
  commands=$(python3 -c 'import json,sys; print(json.dumps({"commands": sys.argv[1:], "executionTimeout": ["5400"]}))' "$@")
  id=$(aws ssm send-command --instance-ids "$instance" --document-name "$document" \
    --parameters "$commands" --query Command.CommandId --output text)
  while :; do
    sleep 5
    status=$(aws ssm get-command-invocation --command-id "$id" --instance-id "$instance" \
      --query Status --output text 2>/dev/null || echo Pending)
    case $status in Pending | InProgress | Delayed) ;; *) break ;; esac
  done
  aws ssm get-command-invocation --command-id "$id" --instance-id "$instance" \
    --query '[StandardOutputContent, StandardErrorContent]' --output text
  [ "$status" = Success ] || { echo "command ended with: $status" >&2; return 1; }
}

online() { # <instance id>
  until [ "$(aws ssm describe-instance-information --filters "Key=InstanceIds,Values=$1" \
    --query 'InstanceInformationList[0].PingStatus' --output text)" = Online ]; do sleep 5; done
}

boot_time() { # <Windows instance id>
  ssm "$1" AWS-RunPowerShellScript \
    "'boot ' + (Get-CimInstance Win32_OperatingSystem).LastBootUpTime.Ticks" | grep -oE 'boot [0-9]+' || true
}

# restart <Windows instance id>: returns once Windows has started again. It may
# go on for minutes before it shuts down, and counts as online all that time.
restart() {
  local before now
  before=$(boot_time "$1")
  [ -n "$before" ] || { echo "the time of the last start cannot be read" >&2; return 1; }
  aws ec2 reboot-instances --instance-ids "$1"
  while :; do
    sleep 20
    online "$1"
    now=$(boot_time "$1")
    [ -z "$now" ] || [ "$now" = "$before" ] || break
  done
}

# keep_forwarding <instance id> <remote port> <local port>
# Needs session-manager-plugin on the PATH.
# An idle session ends after some minutes, so it is started again. End with Ctrl+C.
keep_forwarding() {
  while :; do
    aws ssm start-session --target "$1" --document-name AWS-StartPortForwardingSession \
      --parameters "{\"portNumber\":[\"$2\"],\"localPortNumber\":[\"$3\"]}" || true
    sleep 2
  done
}

case ${1:-} in
  deploy)
    # The other type stops Windows and starts it again; the disk stays.
    case ${2:-} in '') type=t3.medium ;; gpu) type=g4dn.xlarge ;; *) echo "deploy: nothing or gpu" >&2; exit 2 ;; esac
    npx cdk deploy --require-approval never -c "windowsType=$type"
    ;;
  gpu-driver)
    # After "deploy gpu", once.
    instance=$(output WindowsInstanceId)
    online "$instance"
    ssm "$instance" AWS-RunPowerShellScript \
      "[IO.File]::WriteAllBytes('C:\setup\gpu.ps1', [Convert]::FromBase64String('$(base64 -w0 remote/gpu.ps1)'))" \
      "& C:\setup\gpu.ps1; exit \$LASTEXITCODE"
    restart "$instance"
    ssm "$instance" AWS-RunPowerShellScript \
      "Get-CimInstance Win32_VideoController | Format-Table Name, DriverVersion, Status, CurrentHorizontalResolution, CurrentVerticalResolution | Out-String" \
      "Get-Content C:\ProgramData\utsushi\utsushi.log -Tail 200 | Select-String 'adapter=' | Select-Object -Last 3"
    ;;
  destroy) npx cdk destroy --force ;;
  stop | start)
    # Stopped, only the disks cost. Everything on them stays.
    instances=("$(output WindowsInstanceId)" "$(output LinuxInstanceId)")
    aws ec2 "$1-instances" --instance-ids "${instances[@]}" --output text > /dev/null
    if [ "$1" = stop ]; then
      aws ec2 wait instance-stopped --instance-ids "${instances[@]}"
    else
      aws ec2 wait instance-running --instance-ids "${instances[@]}"
      for i in "${instances[@]}"; do online "$i"; done
    fi
    ;;
  guacamole)
    instance=$(output LinuxInstanceId)
    online "$instance"
    # $2: the .jar of guacamole-remote-ime, if it is to be installed.
    bucket='' extension=''
    if [ -n "${2:-}" ]; then
      bucket=$(output BucketName) extension=extensions/$(basename "$2")
      aws s3 cp --only-show-errors "$2" "s3://$bucket/$extension"
    fi
    ssm "$instance" AWS-RunShellScript \
      "echo $(gzip -9c remote/guacamole.sh | base64 -w0) | base64 -d | gunzip > /root/guacamole.sh" \
      "bash /root/guacamole.sh $REGION $(output WindowsPrivateIp) $(output VncSecret) $(output GuacSecret) $bucket $extension"
    ;;
  windows)
    # $2: folder with utsushi.exe and utsushi-helper.exe for x64, from CI.
    # $3: the keyboard that Windows is to report, us (default) or jis.
    keyboard=${3:-us}
    case $keyboard in us | jis) ;; *) echo "keyboard: us or jis" >&2; exit 2 ;; esac
    instance=$(output WindowsInstanceId) bucket=$(output BucketName)
    aws s3 cp --only-show-errors "$2/utsushi.exe" "s3://$bucket/bin/utsushi.exe"
    aws s3 cp --only-show-errors "$2/utsushi-helper.exe" "s3://$bucket/bin/utsushi-helper.exe"
    aws s3 cp --only-show-errors --recursive remote "s3://$bucket/remote"
    online "$instance"
    ssm "$instance" AWS-RunPowerShellScript \
      "Read-S3Object -BucketName $bucket -KeyPrefix remote -Folder C:\\setup | Out-Null" \
      "& C:\\setup\\windows1.ps1 -Keyboard $keyboard"
    restart "$instance"
    ssm "$instance" AWS-RunPowerShellScript \
      "& C:\\setup\\windows2.ps1 -Bucket $bucket -WindowsSecret $(output WindowsSecret) -VncSecret $(output VncSecret) -RdpSecret $(output RdpSecret) -AdminSecret $(output AdminSecret)"
    ;;
  novnc)
    # noVNC of tools/client-test, on the Linux instance.
    instance=$(output LinuxInstanceId)
    online "$instance"
    ssm "$instance" AWS-RunShellScript \
      "mkdir -p /opt/novnc" \
      "echo $(base64 -w0 < ../client-test/novnc/Dockerfile) | base64 -d > /opt/novnc/Dockerfile" \
      "docker buildx build --load -t novnc:test /opt/novnc > /var/log/build-novnc.log 2>&1 || { tail -n 40 /var/log/build-novnc.log; exit 1; }" \
      "docker rm -f novnc 2>/dev/null" \
      "docker run -d --name novnc --restart unless-stopped -e VNC_TARGET=$(output WindowsPrivateIp):5903 -p 127.0.0.1:6080:6080 novnc:test" \
      "sleep 3" \
      "curl -fs -o /dev/null -w 'noVNC: HTTP %{http_code}\n' http://127.0.0.1:6080/vnc.html"
    ;;
  second-client)
    # The second client of check 6, from the Linux instance.
    case ${2:-} in button | cut) ;; *) echo "second-client: button or cut" >&2; exit 2 ;; esac
    ssm "$(output LinuxInstanceId)" AWS-RunShellScript \
      "echo $(gzip -9c remote/second-client.py | base64 -w0) | base64 -d | gunzip > /root/second-client.py" \
      "PATH=\$PATH:/snap/bin python3 /root/second-client.py $2 $(output WindowsPrivateIp) $REGION $(output VncSecret)"
    ;;
  passwords)
    for s in Guac Windows Admin Rdp Vnc; do
      printf '%-8s %s\n' "$s" "$(aws secretsmanager get-secret-value --secret-id "$(output ${s}Secret)" --query SecretString --output text)"
    done
    ;;
  forward)
    case ${2:-guacamole} in
      guacamole) keep_forwarding "$(output LinuxInstanceId)" 8080 18080 ;;
      novnc) keep_forwarding "$(output LinuxInstanceId)" 6080 16080 ;;
      # The listener without overrides: only there do TigerVNC's Japanese keys go by scan code.
      vnc) keep_forwarding "$(output WindowsInstanceId)" 5903 15900 ;;
      vnc-exclusive) keep_forwarding "$(output WindowsInstanceId)" 5902 15902 ;;
      vnc-rdp) keep_forwarding "$(output WindowsInstanceId)" 5901 15901 ;;
      vnc-overview) keep_forwarding "$(output WindowsInstanceId)" 5904 15904 ;;
      rdp) keep_forwarding "$(output WindowsInstanceId)" 3389 13389 ;;
      *) echo "forward: guacamole, novnc, vnc, vnc-exclusive, vnc-overview, vnc-rdp or rdp" >&2; exit 2 ;;
    esac
    ;;
  keyboard)
    # What Windows reports in the session of tester, who must be signed in.
    ssm "$(output WindowsInstanceId)" AWS-RunPowerShellScript "& C:\\setup\\keyboard.ps1"
    ;;
  cad)
    # Whether the sign-in and lock screens ask for Ctrl+Alt+Del.
    case ${2:-} in on) value=0 ;; off) value=1 ;; *) echo "cad: on or off" >&2; exit 2 ;; esac
    ssm "$(output WindowsInstanceId)" AWS-RunPowerShellScript \
      "Set-ItemProperty HKLM:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Policies\\System -Name DisableCAD -Value $value -Type DWord"
    ;;
  sas)
    # The policy that Ctrl+Alt+Del needs. The new instance has no such value, so
    # "off" removes it. utsushi reads it at start, so the service starts again.
    key='HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System'
    case ${2:-} in
      on) change="Set-ItemProperty $key -Name SoftwareSASGeneration -Value 3 -Type DWord" ;;
      off) change="Remove-ItemProperty $key -Name SoftwareSASGeneration -ErrorAction SilentlyContinue" ;;
      *) echo "sas: on or off" >&2; exit 2 ;;
    esac
    ssm "$(output WindowsInstanceId)" AWS-RunPowerShellScript \
      "'before: ' + (Get-ItemProperty $key).SoftwareSASGeneration" \
      "$change" \
      "'now: ' + (Get-ItemProperty $key).SoftwareSASGeneration" \
      "Restart-Service utsushi" "Start-Sleep 3" \
      "Get-Content C:\\ProgramData\\utsushi\\utsushi.log -Tail 40 | Select-String SoftwareSASGeneration | Select-Object -Last 1"
    ;;
  debug)
    # The log at the level debug, which names the lengths of copied texts.
    key='HKLM:\SYSTEM\CurrentControlSet\Services\utsushi'
    case ${2:-} in
      on) change="Set-ItemProperty $key -Name Environment -Value @('UTSUSHI_LOG=debug') -Type MultiString" ;;
      off) change="Remove-ItemProperty $key -Name Environment -ErrorAction SilentlyContinue" ;;
      *) echo "debug: on or off" >&2; exit 2 ;;
    esac
    ssm "$(output WindowsInstanceId)" AWS-RunPowerShellScript \
      "$change" "Restart-Service utsushi" \
      "'environment of the service: ' + (Get-ItemProperty $key).Environment"
    ;;
  measure-install)
    # $2: folder with utsushi.exe, utsushi-helper.exe and rfb-measure.exe for x64.
    bucket=$(output BucketName)
    for f in utsushi.exe utsushi-helper.exe rfb-measure.exe; do
      aws s3 cp --only-show-errors "$2/$f" "s3://$bucket/measure/$f"
    done
    aws s3 cp --only-show-errors remote/measure.ps1 "s3://$bucket/remote/measure.ps1"
    ssm "$(output WindowsInstanceId)" AWS-RunPowerShellScript \
      "Read-S3Object -BucketName $bucket -Key remote/measure.ps1 -File C:\\setup\\measure.ps1 | Out-Null" \
      "& C:\\setup\\measure.ps1 -Install -Bucket $bucket"
    ;;
  measure-remote)
    # From the Linux instance, at once after "measure". $2: encoding, $3: port.
    # The program is at /root/rfb-measure, the password at /root/vncpw.
    ssm "$(output LinuxInstanceId)" AWS-RunShellScript \
      "/root/rfb-measure client --address $(output WindowsPrivateIp):${3:-5903} --password-file /root/vncpw --encoding ${2:-raw} --seconds 8"
    ;;
  measure)
    # $2: content, $3: encoding, $4: size, $5: tester, who has to be signed in at the
    # console, or rdptester ("rdp 1920x1080").
    ssm "$(output WindowsInstanceId)" AWS-RunPowerShellScript \
      "& C:\\setup\\measure.ps1 -Content ${2:-text} -Encoding ${3:-raw} -Size ${4:-1920x1080} -User ${5:-tester}"
    ;;
  performance)
    # The checks of docs/p5/performance-test-procedure.md. tester has to be signed in
    # at the console for all but start and end.
    windows=$(output WindowsInstanceId) linux=$(output LinuxInstanceId) address=$(output WindowsPrivateIp)
    here() { ssm "$windows" AWS-RunPowerShellScript "& C:\\setup\\performance.ps1 $*"; }
    there() { ssm "$linux" AWS-RunShellScript "bash /root/performance.sh $address $*"; }
    case ${2:-} in
      start)
        # $3: folder with rfb-measure for x86_64-unknown-linux-gnu, and the build for
        # x64 with rfb-measure.exe beside it.
        bucket=$(output BucketName)
        aws s3 cp --only-show-errors "$3/rfb-measure" "s3://$bucket/measure/rfb-measure"
        for f in performance.ps1 pointer.ps1 performance.sh clients.py login.py; do
          aws s3 cp --only-show-errors "remote/$f" "s3://$bucket/remote/$f"
        done
        "$0" measure-install "$3"
        ssm "$linux" AWS-RunShellScript \
          "export HOME=/root PATH=\$PATH:/snap/bin AWS_DEFAULT_REGION=$REGION; umask 077; set -e" \
          "aws s3 cp --only-show-errors s3://$bucket/measure/rfb-measure /root/rfb-measure" \
          "for f in performance.sh clients.py login.py; do aws s3 cp --only-show-errors s3://$bucket/remote/\$f /root/\$f; done" \
          "chmod +x /root/rfb-measure" \
          "aws secretsmanager get-secret-value --secret-id $(output VncSecret) --query SecretString --output text | cat > /root/vncpw" \
          "aws secretsmanager get-secret-value --secret-id $(output GuacSecret) --query SecretString --output text | cat > /root/guacpw"
        ssm "$windows" AWS-RunPowerShellScript \
          "Read-S3Object -BucketName $bucket -Key remote/performance.ps1 -File C:\\setup\\performance.ps1 | Out-Null" \
          "Read-S3Object -BucketName $bucket -Key remote/pointer.ps1 -File C:\\setup\\pointer.ps1 | Out-Null"
        here -Start
        ;;
      show) here "-Show ${3:-text} -Seconds ${4:-600} -Size ${5:-1920x1080}" ;;
      targets)
        # $3: the kinds of content, or all.
        for content in ${3:-text desktop full video}; do
          echo "== $content"
          here "-Show $content -Seconds 110"
          there targets "$content"
        done
        ;;
      overview)
        here "-Show text -Seconds 45"
        there overview
        here -Report
        ;;
      slow-line)
        for how in typing typing-slow; do
          here "-Show full -Seconds 60"
          there $how
          here -Report
        done
        ;;
      sign-in)
        # Signs tester in at the console, if nobody is: the keys go through utsushi.
        who="(query user 2>\$null) -match 'tester'"
        if ssm "$windows" AWS-RunPowerShellScript "if ($who) { 'signed in' }" | grep -q 'signed in'; then
          echo "tester is signed in already"
        else
          there sign-in "$(output WindowsSecret)" "$REGION"
        fi
        ssm "$windows" AWS-RunPowerShellScript "query user; exit 0"
        ;;
      login)
        # Check 1: guacd with a wrong password, the right one, and four sessions at once.
        here -Mark
        here "-Show text -Seconds 70"
        there login
        here -Report
        here "-Since 'authentication failed|delaying the challenge|authenticated|had not authenticated|refused'"
        ;;
      clients-install) there clients-install ;;
      clients)
        # Check 3: each real client, without a screen, on the Linux instance.
        # $3: the clients, $4: the kinds of content; without them, all.
        for client in ${3:-tigervnc novnc guacamole}; do
          for content in ${4:-full video still}; do
            echo "== $client, $content"
            here -Mark
            here "-Show $content -Seconds 30 -Hold 45"
            there clients "$client" "$content"
            here "-Since 'encodings list| closing'"
          done
        done
        ;;
      pointer)
        # Check 4: the pointer in the overview, and that the overview takes no input.
        here "-Pointer -Seconds 45"
        there pointer
        here -Report
        here "-Show text -Seconds 30"
        there no-input
        here -Report
        ;;
      pictures)
        # $3: the folder for what clients and pointer have saved.
        [ -n "${3:-}" ] || { echo "performance pictures: name a folder" >&2; exit 2; }
        bucket=$(output BucketName)
        ssm "$linux" AWS-RunShellScript \
          "export HOME=/root PATH=\$PATH:/snap/bin AWS_DEFAULT_REGION=$REGION" \
          "aws s3 cp --only-show-errors --recursive /root/p5-pictures s3://$bucket/pictures"
        aws s3 cp --only-show-errors --recursive "s3://$bucket/pictures" "$3"
        ls "$3"
        ;;
      end)
        ssm "$linux" AWS-RunShellScript "pkill rfb-measure; cd /root && rm -f vncpw guacpw rfb-measure performance.sh clients.py login.py"
        here -End
        ;;
      *) echo "performance: start <folder> | clients-install | sign-in | show [<content> [<seconds> [<size>]]] | login | targets [<content>] | clients [<clients> [<contents>]] | overview | pointer | slow-line | pictures <folder> | end" >&2; exit 2 ;;
    esac
    ;;
  probe)
    # $2: utsushi-probe.exe for x64, from the CI artefact utsushi-probe-x64.
    bucket=$(output BucketName)
    aws s3 cp --only-show-errors "$2" "s3://$bucket/bin/utsushi-probe.exe"
    ssm "$(output WindowsInstanceId)" AWS-RunPowerShellScript \
      "\$ErrorActionPreference = 'Stop'" \
      "\$folder = 'C:\\Program Files\\utsushi-probe'; \$probe = \"\$folder\\utsushi-probe.exe\"" \
      "New-Item -ItemType Directory -Force \$folder | Out-Null" \
      "if (Get-Service UtsushiProbe -ErrorAction SilentlyContinue) { & \$probe service-uninstall | Out-Null }" \
      "Read-S3Object -BucketName $bucket -Key bin/utsushi-probe.exe -File \$probe | Out-Null" \
      "& \$probe service-install" "exit \$LASTEXITCODE"
    ;;
  rdp)
    # Opens an RDP session as rdptester with FreeRDP and leaves it open. $2: its size.
    # The client reads the password from Secrets Manager.
    online "$(output LinuxInstanceId)"
    ssm "$(output LinuxInstanceId)" AWS-RunShellScript \
      "export HOME=/root DEBIAN_FRONTEND=noninteractive" \
      "command -v xfreerdp3 >/dev/null || { apt-get update -q && apt-get install -yq xvfb freerdp3-x11; } > /var/log/install-freerdp.log 2>&1" \
      "command -v aws >/dev/null || snap install aws-cli --classic" \
      "pkill xfreerdp3 || true" \
      "PW=\$(aws secretsmanager get-secret-value --secret-id $(output RdpSecret) --region $REGION --query SecretString --output text)" \
      "nohup xvfb-run -a -s '-screen 0 1920x1080x24' xfreerdp3 /v:$(output WindowsPrivateIp) /u:rdptester /p:\"\$PW\" /cert:ignore /size:${2:-1280x800} > /var/log/utsushi-rdp.log 2>&1 &" \
      "sleep 25" \
      "pgrep -x xfreerdp3 > /dev/null && echo 'RDP client is running' || { echo 'RDP client has ended'; tail -n 5 /var/log/utsushi-rdp.log; exit 1; }"
    ;;
  rdp-end) ssm "$(output LinuxInstanceId)" AWS-RunShellScript "pkill xfreerdp3 || true" ;;
  log) ssm "$(output WindowsInstanceId)" AWS-RunPowerShellScript "Get-Content C:\\ProgramData\\utsushi\\utsushi.log -Tail ${2:-60}" ;;
  save-log)
    # $2: the file to write. The whole log, which "log" would cut.
    [ -n "${2:-}" ] || { echo "save-log: name a file" >&2; exit 2; }
    bucket=$(output BucketName)
    ssm "$(output WindowsInstanceId)" AWS-RunPowerShellScript \
      "\$ErrorActionPreference = 'Stop'" \
      "Copy-Item C:\\ProgramData\\utsushi\\utsushi.log C:\\setup\\utsushi.log" \
      "Write-S3Object -BucketName $bucket -Key logs/utsushi.log -File C:\\setup\\utsushi.log"
    aws s3 cp --only-show-errors "s3://$bucket/logs/utsushi.log" "$2"
    ;;
  *)
    echo "usage: run.sh deploy [gpu] | gpu-driver | stop | start | guacamole [<extension.jar>] | windows <folder with the x64 build> [us|jis] | keyboard | passwords | novnc | forward [guacamole|novnc|vnc|vnc-exclusive|vnc-overview|vnc-rdp|rdp] | second-client button|cut | measure-install <folder> | measure [<content> [<encoding> [<size> [tester|rdptester]]]] | performance start|clients-install|sign-in|show|login|targets|clients|overview|pointer|slow-line|pictures|end | debug on|off | cad on|off | sas on|off | probe <utsushi-probe.exe> | rdp [<size>] | rdp-end | log [lines] | save-log <file> | destroy" >&2
    exit 2
    ;;
esac
