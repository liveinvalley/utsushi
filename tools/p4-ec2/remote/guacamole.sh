#!/usr/bin/env bash
# Builds Guacamole from the fixed commits of ADR-020 and starts it.
# Usage: guacamole.sh <region> <windows ip> <vnc secret> <guacamole secret> [<bucket> <key of an extension>]
set -euo pipefail
export HOME=/root DEBIAN_FRONTEND=noninteractive
REGION=$1 WINDOWS_IP=$2 VNC_SECRET=$3 GUAC_SECRET=$4 BUCKET=${5:-} EXTENSION=${6:-}
SERVER=8e9609e1dc15ff847f571a159e44398b59306a1f
CLIENT=b07bd5176e48a133335c2950f3a09e1aefe4150f

if ! command -v docker >/dev/null; then
  apt-get update -q
  apt-get install -yq docker.io docker-buildx git
fi
command -v aws >/dev/null || snap install aws-cli --classic

fetch() { # <repository> <commit>
  mkdir -p "/opt/src/$1"
  cd "/opt/src/$1"
  [ -d .git ] || git init -q
  git fetch -q --depth 1 "https://github.com/apache/$1" "$2"
  git checkout -q --force FETCH_HEAD
  [ "$(git rev-parse HEAD)" = "$2" ]
}
fetch guacamole-server "$SERVER"
fetch guacamole-client "$CLIENT"

docker buildx build --load -t guacd:test \
  --build-arg WITH_LIBVNCCLIENT=LibVNCServer-0.9.15 /opt/src/guacamole-server \
  > /var/log/build-guacd.log 2>&1 &
guacd=$!
# Without the unit tests of the web application, which want a browser.
docker buildx build --load -t guacamole:test \
  --build-arg MAVEN_ARGUMENTS=-DskipTests=true /opt/src/guacamole-client \
  > /var/log/build-guacamole.log 2>&1 &
web=$!
failed=0
wait $guacd || { failed=1; echo "guacd failed"; tail -n 40 /var/log/build-guacd.log; }
wait $web || { failed=1; echo "web application failed"; tail -n 40 /var/log/build-guacamole.log; }
[ $failed = 0 ] || exit 1

value() { aws secretsmanager get-secret-value --region "$REGION" --secret-id "$1" --query SecretString --output text; }
mkdir -p /opt/guacamole-home
umask 077
rm -rf /opt/guacamole-home/extensions
if [ -n "$EXTENSION" ]; then
  mkdir /opt/guacamole-home/extensions
  aws s3 cp --only-show-errors --region "$REGION" "s3://$BUCKET/$EXTENSION" /opt/guacamole-home/extensions/
fi
cat > /opt/guacamole-home/user-mapping.xml <<XML
<user-mapping>
    <authorize username="owner" password="$(value "$GUAC_SECRET")">
        <connection name="utsushi">
            <protocol>vnc</protocol>
            <param name="hostname">$WINDOWS_IP</param>
            <param name="port">5900</param>
            <param name="password">$(value "$VNC_SECRET")</param>
            <param name="encodings">tight zrle copyrect raw</param>
        </connection>
        <connection name="utsushi, wrong password">
            <protocol>vnc</protocol>
            <param name="hostname">$WINDOWS_IP</param>
            <param name="port">5900</param>
            <param name="password">wrong</param>
        </connection>
        <connection name="utsushi overview">
            <protocol>vnc</protocol>
            <param name="hostname">$WINDOWS_IP</param>
            <param name="port">5904</param>
            <param name="password">$(value "$VNC_SECRET")</param>
            <param name="encodings">tight zrle copyrect raw</param>
        </connection>
        <connection name="utsushi rdp">
            <protocol>vnc</protocol>
            <param name="hostname">$WINDOWS_IP</param>
            <param name="port">5901</param>
            <param name="password">$(value "$VNC_SECRET")</param>
            <param name="encodings">tight zrle copyrect raw</param>
        </connection>
    </authorize>
</user-mapping>
XML
chown -R 1001:1001 /opt/guacamole-home

docker network create guac 2>/dev/null || true
docker rm -f guacd guacamole 2>/dev/null || true
docker run -d --name guacd --network guac --restart unless-stopped guacd:test
docker run -d --name guacamole --network guac --restart unless-stopped \
  -e GUACD_HOSTNAME=guacd -e GUACAMOLE_HOME=/etc/guacamole-home \
  -v /opt/guacamole-home:/etc/guacamole-home:ro -p 127.0.0.1:8080:8080 guacamole:test
for _ in $(seq 60); do
  curl -fs -o /dev/null http://127.0.0.1:8080/guacamole/ && break
  sleep 2
done
curl -fs -o /dev/null -w 'web application: HTTP %{http_code}\n' http://127.0.0.1:8080/guacamole/
grep -hoE 'checking for rfbClient.GotXCutTextUTF8.*' /var/log/build-guacd.log | head -1
docker logs guacd 2>&1 | tail -n 5
docker logs guacamole 2>&1 | grep -i extension || true
