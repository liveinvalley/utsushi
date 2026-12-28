#!/usr/bin/env bash
# Drives the stack for the keyboard tests before P4. See README.md.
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

case ${1:-} in
  deploy) npx cdk deploy --require-approval never ;;
  destroy) npx cdk destroy --force ;;
  guacamole)
    instance=$(output LinuxInstanceId)
    online "$instance"
    ssm "$instance" AWS-RunShellScript \
      "echo $(gzip -9c remote/guacamole.sh | base64 -w0) | base64 -d | gunzip > /root/guacamole.sh" \
      "bash /root/guacamole.sh $REGION $(output WindowsPrivateIp) $(output VncSecret) $(output GuacSecret)"
    ;;
  windows)
    # $2: folder with utsushi.exe and utsushi-helper.exe for x64, from CI.
    instance=$(output WindowsInstanceId) bucket=$(output BucketName)
    aws s3 cp --only-show-errors "$2/utsushi.exe" "s3://$bucket/bin/utsushi.exe"
    aws s3 cp --only-show-errors "$2/utsushi-helper.exe" "s3://$bucket/bin/utsushi-helper.exe"
    aws s3 cp --only-show-errors --recursive remote "s3://$bucket/remote"
    online "$instance"
    ssm "$instance" AWS-RunPowerShellScript \
      "Read-S3Object -BucketName $bucket -KeyPrefix remote -Folder C:\\setup | Out-Null" \
      "& C:\\setup\\windows1.ps1"
    aws ec2 reboot-instances --instance-ids "$instance"
    sleep 60
    online "$instance"
    ssm "$instance" AWS-RunPowerShellScript \
      "& C:\\setup\\windows2.ps1 -Bucket $bucket -WindowsSecret $(output WindowsSecret) -VncSecret $(output VncSecret)"
    ;;
  passwords)
    for s in Guac Windows; do
      printf '%-8s %s\n' "$s" "$(aws secretsmanager get-secret-value --secret-id "$(output ${s}Secret)" --query SecretString --output text)"
    done
    ;;
  forward)
    # Needs session-manager-plugin on the PATH.
    # An idle session ends after some minutes, so it is started again. End with Ctrl+C.
    while :; do
      aws ssm start-session --target "$(output LinuxInstanceId)" --document-name AWS-StartPortForwardingSession \
        --parameters '{"portNumber":["8080"],"localPortNumber":["18080"]}' || true
      sleep 2
    done
    ;;
  log) ssm "$(output WindowsInstanceId)" AWS-RunPowerShellScript "Get-Content C:\\ProgramData\\utsushi\\utsushi.log -Tail ${2:-60}" ;;
  *)
    echo "usage: run.sh deploy | guacamole | windows <folder with the x64 build> | passwords | forward | log [lines] | destroy" >&2
    exit 2
    ;;
esac
