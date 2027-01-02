#!/bin/bash
# The Linux side of the checks of P5 (docs/p5/performance-test-procedure.md).
# performance.sh <address of Windows> targets <content> | overview | typing | typing-slow
#   | sign-in <secret of tester> <region> | login | clients-install | clients <client> <content> | pointer | no-input
# Needs /root/rfb-measure, and the VNC password in /root/vncpw. The pictures of clients
# and pointer are left in /root/p5-pictures.
set -u
windows=$1 content=${3:-}
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
mkdir -p /root/p5-pictures
measure=/root/rfb-measure
# watch <port> <milliseconds> <file>: the picture that a client has after that time,
# whether the screen changes or not. ZRLE has no loss.
watch() {
  echo "wait $2" > "$out/wait-$2"
  $measure client --address "$windows:$1" --password-file /root/vncpw --encoding zrle \
    --play "$out/wait-$2" --save "$3" > /dev/null
}
# client <address> <argument>...: gives up if nothing changes on the screen.
client() {
  local address=$1
  shift
  timeout 90 /root/rfb-measure client --address "$address" --password-file /root/vncpw "$@" ||
    echo "the client ended with $?"
}
case $2 in
  targets)
    client "$windows:5903" --encoding zrle --no-draw --seconds 2 > /dev/null
    for encoding in zrle tight jpeg raw; do
      echo "-- $encoding, drawn and compared"
      client "$windows:5903" --encoding $encoding --content "$content" --seconds 10 | grep -v '^frame '
      echo "-- $encoding, only received"
      client "$windows:5903" --encoding $encoding --no-draw --seconds 5
    done
    ;;
  overview)
    # Four that watch, and one that types into the same session.
    for i in 1 2 3 4; do
      client "$windows:5904" --encoding tight --seconds 20 > "$out/$i" &
    done
    sleep 3
    client "$windows:5903" --encoding tight --type 4 --seconds 10 > "$out/operates"
    wait
    for i in 1 2 3 4; do echo "-- watches $i"; cat "$out/$i"; done
    echo "-- operates"
    cat "$out/operates"
    ;;
  sign-in)
    # The sign-in screen after a start asks for the name and the password.
    export HOME=/root PATH=$PATH:/snap/bin
    (
      umask 077
      echo "key space"
      echo "wait 3000"
      echo "text tester"
      echo "key Tab"
      echo "text $(aws secretsmanager get-secret-value --region "$4" --secret-id "$3" --query SecretString --output text)"
      echo "key Return"
      echo "wait 20000"
    ) > "$out/sign-in"
    $measure client --address "$windows:5903" --password-file /root/vncpw --encoding zrle \
      --play "$out/sign-in" --save /root/p5-pictures/sign-in.png
    ;;
  login)
    # guacd has no port on the host, but the host reaches its container.
    guacd=$(docker inspect -f '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}' guacd)
    python3 /root/login.py "$guacd:4822" "$windows" 5900 /root/vncpw
    ;;
  clients-install)
    export DEBIAN_FRONTEND=noninteractive
    {
      apt-get update -q
      apt-get install -yq tigervnc-viewer xvfb xdotool imagemagick python3-venv
      [ -x /opt/clients/bin/python ] || python3 -m venv /opt/clients
      /opt/clients/bin/pip install -q playwright==1.66.1
      /opt/clients/bin/playwright install --with-deps chromium
    } > /var/log/install-clients.log 2>&1 || { tail -n 30 /var/log/install-clients.log; exit 1; }
    vncviewer --version 2>&1 | grep -m1 TigerVNC
    /opt/clients/bin/python -c 'from playwright.sync_api import sync_playwright as p
with p() as b: print("Chromium", b.chromium.launch().version)'
    ;;
  clients)
    # $3: tigervnc, novnc or guacamole; $4: the content that is on the screen now.
    client=$3 content=$4 name=$3-$4
    find /root/p5-pictures -name "$name-*.png" -delete
    case $client in
      tigervnc) set -- "$windows:5903" /root/vncpw /root/p5-pictures "$name" ;;
      novnc) set -- http://127.0.0.1:6080/vnc.html /root/vncpw /root/p5-pictures "$name" ;;
      guacamole) set -- http://127.0.0.1:8080/guacamole/ /root/guacpw /root/p5-pictures "$name" utsushi ;;
      *) echo "clients: tigervnc, novnc or guacamole"; exit 2 ;;
    esac
    /opt/clients/bin/python /root/clients.py "$client" "$@" || echo "the client ended with $?"
    if [ -f "/root/p5-pictures/$name-held.png" ]; then
      echo -n "held frame, "
      $measure compare --picture "/root/p5-pictures/$name-held.png" --content "$content" --mean 10
    fi
    if [ -f "/root/p5-pictures/$name-after.png" ]; then
      # The desktop as a client without loss has it now.
      watch 5903 2000 "$out/desktop.png"
      echo -n "desktop afterwards, "
      $measure compare --picture "/root/p5-pictures/$name-after.png" --with "$out/desktop.png" --mean 10
    fi
    ;;
  pointer)
    # The places are those of pointer.ps1: the empty desktop, the text of Notepad, and
    # the right edge of its window. The overview has a third of the size.
    cat > "$out/moves" <<'MOVES'
move 1850 300
wait 6000
move 1500 850
wait 6000
move 700 450
wait 6000
move 1196 450
wait 6000
move 1850 300
wait 6000
MOVES
    $measure client --address "$windows:5903" --password-file /root/vncpw --encoding zrle \
      --play "$out/moves" > /dev/null &
    find /root/p5-pictures -name 'pointer-*.png' -delete
    for place in away desktop text edge back; do
      sleep 2
      watch 5904 2500 /root/p5-pictures/pointer-$place.png
      sleep 1.5
    done
    wait
    at() { # <place> <x,y in the overview>
      echo -n "$1, "
      $measure pointer --without /root/p5-pictures/pointer-away.png \
        --with "/root/p5-pictures/pointer-$1.png" --at "$2" \
        --crop "/root/p5-pictures/pointer-$1-enlarged.png"
    }
    at desktop 500,283
    at text 233,150
    at edge 398,150
    echo -n "back where it was, "
    $measure compare --picture /root/p5-pictures/pointer-back.png --with /root/p5-pictures/pointer-away.png
    ;;
  no-input)
    # The overview takes no input: the content must not get these keys.
    client "$windows:5904" --encoding tight --type 4 --seconds 6 > /dev/null
    echo "typed into the overview for 6 s"
    ;;
  typing)
    echo "-- typing, without a limit"
    client "$windows:5903" --encoding tight --no-draw --type 4 --seconds 10
    ;;
  typing-slow)
    /root/rfb-measure record --listen 127.0.0.1:6001 --to "$windows:5903" --mbit 2 > /dev/null 2>&1 &
    record=$!
    sleep 1
    echo "-- typing, at 2 Mbit/s"
    client 127.0.0.1:6001 --encoding tight --no-draw --type 4 --seconds 20
    kill $record
    ;;
esac
