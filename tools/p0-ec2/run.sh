#!/usr/bin/env bash
# Drives the P0 test stack. Needs AWS credentials and a region. See README.md.
set -euo pipefail
cd "$(dirname "$0")"
STACK=UtsushiP0Ec2

output() {
  aws cloudformation describe-stacks --stack-name "$STACK" \
    --query "Stacks[0].Outputs[?OutputKey=='$1'].OutputValue" --output text
}

# ssm <instance id> <document> <command>...: runs the commands and prints their output.
ssm() {
  local instance=$1 document=$2 id status
  shift 2
  local commands
  commands=$(python3 -c 'import json,sys; print(json.dumps({"commands": sys.argv[1:], "executionTimeout": ["3600"]}))' "$@")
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

# windows <phase> [options of tests.ps1]
windows() {
  local bucket phase=$1
  shift
  bucket=$(output BucketName)
  aws s3 cp --only-show-errors remote/tests.ps1 "s3://$bucket/remote/tests.ps1"
  ssm "$(output WindowsInstanceId)" AWS-RunPowerShellScript \
    "New-Item -ItemType Directory -Force C:\\p0 | Out-Null" \
    "Read-S3Object -BucketName $bucket -Key remote/tests.ps1 -File C:\\p0\\tests.ps1 | Out-Null" \
    "& C:\\p0\\tests.ps1 -Bucket $bucket -Phase $phase $*"
}

# connect [size]: opens an RDP session as the test user and leaves it open.
# The password never leaves AWS: the client reads it from Secrets Manager.
connect() {
  ssm "$(output ClientInstanceId)" AWS-RunShellScript \
    "pkill xfreerdp3 || true" \
    "export HOME=/root" \
    "PW=\$(aws secretsmanager get-secret-value --secret-id $(output SecretArn) --region $(aws configure get region) --query SecretString --output text)" \
    "nohup xvfb-run -a xfreerdp3 /v:$(output WindowsPrivateIp) /u:$(output TestUser) /p:\"\$PW\" /cert:ignore /size:${1:-1280x800} > /var/log/utsushi-rdp.log 2>&1 &" \
    "sleep 25" \
    "pgrep -x xfreerdp3 > /dev/null && echo 'RDP client is running' || { echo 'RDP client has ended'; tail -n 5 /var/log/utsushi-rdp.log; }"
}

disconnect() {
  ssm "$(output ClientInstanceId)" AWS-RunShellScript "pkill xfreerdp3 || true"
}

case ${1:-} in
  deploy) npx cdk deploy --require-approval never ;;
  destroy) npx cdk destroy --force ;;
  install)
    # $2: utsushi-probe.exe for x64, from the CI artifact utsushi-probe-x64.
    aws s3 cp --only-show-errors "$2" "s3://$(output BucketName)/probe/utsushi-probe.exe"
    windows install
    ;;
  console | console-sas | rdp) windows "$1" ;;
  phase)
    shift
    windows "$@"
    ;;
  connect) connect "${2:-}" ;;
  disconnect) disconnect ;;
  states)
    # Lock, UAC, resolution, RDP disconnect, sign-out, then the console with
    # a user. Reconnecting unlocks the session.
    connect
    windows lock -Method dup
    connect
    windows lock -Method gdi
    connect
    windows uac -Method dup
    windows uac -Method gdi
    for method in dup gdi; do
      # Test 5: a reconnect with another size changes the resolution.
      windows capture -Session rdp -Method $method -Seconds 70 -Label rdp-5 &
      sleep 25
      connect 1024x768
      wait
      connect
    done
    # Test 6.
    windows watch -Method dup -Seconds 90 &
    sleep 30
    disconnect
    sleep 15
    connect
    wait
    windows signout
    connect
    windows tscon
    windows console-user
    windows uac -Session console -Method dup
    windows lock -Session console -Method dup
    ;;
  logs)
    windows collect
    mkdir -p work/logs
    aws s3 sync --only-show-errors "s3://$(output BucketName)/logs" work/logs
    echo "logs are in $(pwd)/work/logs"
    ;;
  *)
    echo "usage: run.sh deploy | install <utsushi-probe.exe> | console | console-sas | connect [size] | rdp | states | phase <name> [options] | disconnect | logs | destroy" >&2
    exit 2
    ;;
esac
