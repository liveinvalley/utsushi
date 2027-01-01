#!/bin/bash
# The Linux side of the checks of P5 (docs/p5/performance-test-procedure.md).
# performance.sh <address of Windows> targets <content> | overview | typing | typing-slow
# Needs /root/rfb-measure, and the VNC password in /root/vncpw.
set -u
windows=$1 content=${3:-}
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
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
