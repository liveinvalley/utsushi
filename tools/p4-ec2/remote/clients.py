#!/usr/bin/env python3
"""Runs a real client without a screen and saves what it shows.

clients.py tigervnc <vnc host:port> <password file> <folder> <name>
clients.py novnc <url of vnc.html> <password file> <folder> <name>
clients.py guacamole <url of the web application> <password file of owner> <folder> <name> <connection>

The client connects while the content moves. <folder>/<name>-held.png is its picture
once the content holds its last frame, and <name>-after.png the desktop after the
content has gone. Both are the pixels that the client has decoded, not scaled.

A picture counts as the held frame if it has the stamp of the content and stays the
same for a while; as the desktop if it has no stamp and stays the same.
"""
import base64
import os
import subprocess
import sys
import time

BLOCK, CHECK = 8, 0x5A3C96E1
# Seconds between two looks, and the most to wait for each picture.
EVERY, PATIENCE = 1.5, float(os.environ.get("PATIENCE", 150))


def pixels(png):
    """Width, height and RGB rows of a PNG, by ImageMagick, which is there for import."""
    out = subprocess.run(
        ["convert", "png:-", "-depth", "8", "-alpha", "off", "ppm:-"],
        input=png, stdout=subprocess.PIPE, check=True).stdout
    # P6\n<width> <height>\n255\n
    head = out.split(b"\n", 3)
    width, height = map(int, head[1].split())
    return width, height, head[3]


def stamped(png):
    """Whether the picture has the stamp of the content (content.rs)."""
    width, height, rgb = pixels(png)
    if width < 32 * BLOCK or height < 3 * BLOCK:
        return False

    def word(row):
        value = 0
        for i in range(32):
            x, y = i * BLOCK + BLOCK // 2, row * BLOCK + BLOCK // 2
            value |= (rgb[(y * width + x) * 3 + 1] > 127) << i
        return value

    return word(2) == word(0) ^ word(1) ^ CHECK


def settle(look, want_stamp, path):
    """Saves the first picture that stays the same and has a stamp, or none."""
    until, before = time.monotonic() + PATIENCE, None
    while time.monotonic() < until:
        time.sleep(EVERY)
        now = look()
        if now is not None and now == before and stamped(now) == want_stamp:
            with open(path, "wb") as f:
                f.write(now)
            print(f"saved {os.path.basename(path)}")
            return True
        before = now
    print(f"no picture for {os.path.basename(path)}: "
          + ("the stamp never stood still" if want_stamp else "the content did not go"))
    return False


def both(look, folder, name):
    ok = settle(look, True, f"{folder}/{name}-held.png")
    return settle(look, False, f"{folder}/{name}-after.png") and ok


def tigervnc(address, password_file, folder, name):
    display = ":77"
    # Larger than the desktop, so that the window is not cut.
    screen = subprocess.Popen(["Xvfb", display, "-screen", "0", "2560x1440x24", "-nolisten", "tcp"],
                              stderr=subprocess.DEVNULL)
    env = dict(os.environ, DISPLAY=display, VNC_PASSWORD=open(password_file).read().strip())
    viewer = None
    try:
        time.sleep(1)
        host, port = address.rsplit(":", 1)
        # The settings are those of the program: JPEG is allowed.
        viewer = subprocess.Popen(["vncviewer", f"{host}::{port}"], env=env,
                                  stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)

        def look():
            if viewer.poll() is not None:
                sys.exit("the viewer has ended: " + viewer.stderr.read()[-600:])
            found = subprocess.run(["xdotool", "search", "--name", "TigerVNC"],
                                   env=env, capture_output=True, text=True).stdout.split()
            if not found:
                return None
            # The largest window is the desktop; there are no decorations without a
            # window manager.
            sizes = []
            for w in found:
                geometry = subprocess.run(["xdotool", "getwindowgeometry", "--shell", w],
                                          env=env, capture_output=True, text=True).stdout
                values = dict(line.split("=") for line in geometry.split())
                sizes.append((int(values["WIDTH"]) * int(values["HEIGHT"]), w))
            shot = subprocess.run(["import", "-window", max(sizes)[1], "png:-"],
                                  env=env, capture_output=True)
            return shot.stdout if shot.returncode == 0 else None

        return both(look, folder, name)
    finally:
        if viewer:
            viewer.terminate()
        screen.terminate()


def browser(open_page, folder, name):
    from playwright.sync_api import sync_playwright

    with sync_playwright() as p:
        chromium = p.chromium.launch(executable_path=os.environ.get("CHROMIUM") or None,
                                     args=["--no-sandbox"])
        page = chromium.new_page(viewport={"width": 2000, "height": 1200})
        canvas = open_page(page)

        def look():
            # The canvas has the size of the desktop, whatever the page scales it to.
            data = page.evaluate(
                """selector => {
                    const all = [...document.querySelectorAll(selector)];
                    const c = all.sort((a, b) => b.width * b.height - a.width * a.height)[0];
                    return c && c.width >= 640 ? c.toDataURL('image/png') : null;
                }""", canvas)
            return base64.b64decode(data.split(",", 1)[1]) if data else None

        try:
            return both(look, folder, name)
        finally:
            chromium.close()


def novnc(url, password_file, folder, name):
    password = open(password_file).read().strip()

    def open_page(page):
        # The quality and the compression are those of the page.
        page.goto(f"{url}?autoconnect=1&resize=off&password={password}")
        return "#noVNC_container canvas"

    return browser(open_page, folder, name)


def guacamole(url, password_file, folder, name, connection):
    password = open(password_file).read().strip()
    # What the web application calls a connection of user-mapping.xml.
    identity = base64.b64encode(f"{connection}\0c\0default".encode()).decode()

    def open_page(page):
        page.goto(f"{url}#/client/{identity}")
        page.wait_for_selector("input[name=username], div.display canvas", timeout=30_000)
        if page.query_selector("input[name=username]"):
            page.fill("input[name=username]", "owner")
            page.fill("input[name=password]", password)
            page.press("input[name=password]", "Enter")
        page.wait_for_selector("div.display canvas", timeout=30_000)
        return "div.display canvas"

    return browser(open_page, folder, name)


if __name__ == "__main__":
    run = {"tigervnc": tigervnc, "novnc": novnc, "guacamole": guacamole}.get(sys.argv[1])
    if not run or len(sys.argv) < 6:
        sys.exit(__doc__)
    os.makedirs(sys.argv[4], exist_ok=True)
    sys.exit(0 if run(*sys.argv[2:]) else 1)
