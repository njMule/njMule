#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Verifies njMule's Linux system tray (StatusNotifierItem + dbusmenu) end-to-end:
#   1. Against a D-Bus StatusNotifierWatcher test harness (checks Id, Title, Status, IconPixmap
#      brand pixels, ToolTip, dbusmenu GetLayout entries, and Activate).
#   2. Optionally inside a real Xvfb + xfwm4 + xfce4-panel desktop session, capturing screenshots
#      of the panel and confirming njMule's icon pixels are actually rendered on screen.
#
# Usage: .github/scripts/linux-tray-test.sh <path-to-njmule-gui> [screenshot-out-dir]
set -euo pipefail

gui="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
shot_dir="${2:-}"
if [[ -n "$shot_dir" ]]; then
    mkdir -p "$shot_dir"
    shot_dir="$(cd "$shot_dir" && pwd)"
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# Minimal stub engine so njmule-gui finishes startup without building njmule-engine.
cat > "$work/fake-engine.py" <<'PY'
import http.server, json, socketserver, sys, threading

class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.end_headers()
        self.wfile.write(b"{}")
    def log_message(self, *args):
        pass

httpd = socketserver.TCPServer(("127.0.0.1", 0), Handler)
port = httpd.server_address[1]
threading.Thread(target=httpd.serve_forever, daemon=True).start()
print("njmule-control " + json.dumps({"url": f"http://127.0.0.1:{port}/api/v1", "token": "test-token"}), flush=True)
# Stay alive until njmule-gui closes stdin on exit.
sys.stdin.read()
httpd.shutdown()
PY

cat > "$work/fake-engine.sh" <<EOF
#!/usr/bin/env bash
exec python3 "$work/fake-engine.py"
EOF
chmod +x "$work/fake-engine.sh"

# ---------------------------------------------------------------------------
# Phase 1: Protocol verification against a StatusNotifierWatcher D-Bus harness
# ---------------------------------------------------------------------------
cat > "$work/dbus-tray-check.py" <<'PY'
import os, signal, subprocess, sys, threading
import dbus, dbus.mainloop.glib, dbus.service
from gi.repository import GLib

gui = sys.argv[1]
fake_engine = sys.argv[2]
profile = sys.argv[3]

dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)
bus = dbus.SessionBus()
loop = GLib.MainLoop()
registered = []
errors = []

class Watcher(dbus.service.Object):
    def __init__(self, conn):
        self.bus_name = dbus.service.BusName("org.kde.StatusNotifierWatcher", conn)
        super().__init__(conn, "/StatusNotifierWatcher")

    @dbus.service.method("org.kde.StatusNotifierWatcher", in_signature="s")
    def RegisterStatusNotifierItem(self, service):
        registered.append(str(service))
        GLib.idle_add(inspect_item, str(service))

    @dbus.service.method("org.freedesktop.DBus.Properties", in_signature="ss", out_signature="v")
    def Get(self, iface, prop):
        if prop == "IsStatusNotifierHostRegistered":
            return dbus.Boolean(True)
        if prop == "RegisteredStatusNotifierItems":
            return dbus.Array(registered, signature="s")
        if prop == "ProtocolVersion":
            return dbus.Int32(0)
        raise dbus.exceptions.DBusException(f"Unknown property {prop}")

    @dbus.service.method("org.freedesktop.DBus.Properties", in_signature="s", out_signature="a{sv}")
    def GetAll(self, iface):
        return {
            "IsStatusNotifierHostRegistered": dbus.Boolean(True),
            "RegisteredStatusNotifierItems": dbus.Array(registered, signature="s"),
            "ProtocolVersion": dbus.Int32(0),
        }

def collect_labels(layout):
    _, item = layout
    labels = []
    def walk(node):
        _id, props, children = node
        label = props.get("label")
        if label:
            labels.append(str(label))
        for child in children:
            walk(child)
    walk(item)
    return labels

def inspect_item(service):
    try:
        proxy = bus.get_object(service, "/StatusNotifierItem")
        props = dbus.Interface(proxy, "org.freedesktop.DBus.Properties")
        item_id = str(props.Get("org.kde.StatusNotifierItem", "Id"))
        title = str(props.Get("org.kde.StatusNotifierItem", "Title"))
        category = str(props.Get("org.kde.StatusNotifierItem", "Category"))
        status = str(props.Get("org.kde.StatusNotifierItem", "Status"))
        pixmaps = props.Get("org.kde.StatusNotifierItem", "IconPixmap")
        tooltip = props.Get("org.kde.StatusNotifierItem", "ToolTip")

        assert item_id == "org.njmule.njMule", f"unexpected Id: {item_id!r}"
        assert title == "njMule", f"unexpected Title: {title!r}"
        assert category == "ApplicationStatus", f"unexpected Category: {category!r}"
        assert status == "Active", f"unexpected Status: {status!r}"
        assert len(pixmaps) >= 1, "IconPixmap is empty"

        w, h, raw = int(pixmaps[0][0]), int(pixmaps[0][1]), bytes(pixmaps[0][2])
        assert w > 0 and h > 0 and len(raw) == w * h * 4, f"bad IconPixmap {w}x{h} len={len(raw)}"
        brand_blue = sum(
            1 for i in range(0, len(raw), 4)
            if raw[i] > 200 and abs(raw[i+1] - 0x24) < 15 and abs(raw[i+2] - 0x42) < 15 and abs(raw[i+3] - 0x7A) < 15
        )
        assert brand_blue > 50, f"expected njMule blue pixels in IconPixmap, found {brand_blue}"
        assert str(tooltip[2]) == "njMule", f"unexpected ToolTip title: {tooltip[2]!r}"

        menu_path = str(props.Get("org.kde.StatusNotifierItem", "Menu"))
        menu_obj = bus.get_object(service, menu_path)
        menu = dbus.Interface(menu_obj, "com.canonical.dbusmenu")
        layout = menu.GetLayout(dbus.Int32(0), dbus.Int32(-1), dbus.Array([], signature="s"))
        labels = collect_labels(layout)
        for expected in ("Show njMule", "MiniMule", "Full speed", "Slow down", "Connect", "Options", "Quit njMule"):
            assert expected in labels, f"missing menu label {expected!r} in {labels!r}"

        sni = dbus.Interface(proxy, "org.kde.StatusNotifierItem")
        sni.Activate(dbus.Int32(0), dbus.Int32(0))

        print(f"D-Bus SNI verified: id={item_id} icon={w}x{h} (blue_px={brand_blue}) menu={labels}")
    except Exception as exc:
        errors.append(str(exc))
    finally:
        loop.quit()
    return False

watcher = Watcher(bus)
env = os.environ.copy()
env["NJMULE_CORE"] = fake_engine
proc = subprocess.Popen([gui, "--config-dir", profile], env=env)

def on_timeout():
    errors.append("timed out waiting for RegisterStatusNotifierItem")
    loop.quit()
    return False

GLib.timeout_add_seconds(30, on_timeout)
loop.run()

proc.terminate()
try:
    proc.wait(timeout=10)
except subprocess.TimeoutExpired:
    proc.kill()

if errors:
    for err in errors:
        print("FAIL:", err, file=sys.stderr)
    sys.exit(1)
PY

echo "=== Phase 1: D-Bus StatusNotifierItem + dbusmenu check ==="
xvfb-run -a -s "-screen 0 1280x800x24" \
    dbus-run-session -- python3 "$work/dbus-tray-check.py" "$gui" "$work/fake-engine.sh" "$work/profile-dbus"

# ---------------------------------------------------------------------------
# Phase 2: Real XFCE panel rendering check + screenshot capture
# ---------------------------------------------------------------------------
if [[ -n "$shot_dir" ]] && command -v xfce4-panel >/dev/null 2>&1 && command -v scrot >/dev/null 2>&1; then
    echo "=== Phase 2: Real xfce4-panel rendering + screenshot ==="
    cat > "$work/xfce-tray-visual.sh" <<'SH'
#!/usr/bin/env bash
set -euo pipefail
gui="$1"
fake_engine="$2"
profile="$3"
shot_dir="$4"
home_dir="$5"

export HOME="$home_dir"
export XDG_CONFIG_HOME="$home_dir/.config"
export XDG_CACHE_HOME="$home_dir/.cache"
export XDG_DATA_HOME="$home_dir/.local/share"
mkdir -p "$XDG_CONFIG_HOME/xfce4/xfconf/xfce-perchannel-xml" "$XDG_CACHE_HOME" "$XDG_DATA_HOME"

# Configure a clean top bar with the XFCE Status Tray (systray) plugin enabled.
cat > "$XDG_CONFIG_HOME/xfce4/xfconf/xfce-perchannel-xml/xfce4-panel.xml" <<'XML'
<?xml version="1.0" encoding="UTF-8"?>
<channel name="xfce4-panel" version="1.0">
  <property name="configver" type="int" value="2"/>
  <property name="panels" type="array">
    <value type="int" value="1"/>
    <property name="panel-1" type="empty">
      <property name="position" type="string" value="p=6;x=0;y=0"/>
      <property name="length" type="uint" value="100"/>
      <property name="position-locked" type="bool" value="true"/>
      <property name="size" type="uint" value="32"/>
      <property name="plugin-ids" type="array">
        <value type="int" value="1"/>
        <value type="int" value="2"/>
        <value type="int" value="3"/>
      </property>
    </property>
  </property>
  <property name="plugins" type="empty">
    <property name="plugin-1" type="string" value="tasklist"/>
    <property name="plugin-2" type="string" value="separator">
      <property name="expand" type="bool" value="true"/>
      <property name="style" type="uint" value="0"/>
    </property>
    <property name="plugin-3" type="string" value="systray">
      <property name="icon-size" type="int" value="24"/>
      <property name="symbolic-icons" type="bool" value="false"/>
    </property>
  </property>
</channel>
XML

xfwm4 --compositor=off >/dev/null 2>&1 &
wm_pid=$!
xfce4-panel --disable-wm-check >/dev/null 2>&1 &
panel_pid=$!

cleanup() {
    kill "${gui_pid:-}" "$panel_pid" "$wm_pid" 2>/dev/null || true
}
trap cleanup EXIT

# Wait until xfce4-panel's Status Tray plugin owns org.kde.StatusNotifierWatcher.
ready=0
for _ in $(seq 1 40); do
    if python3 -c '
import dbus, sys
bus = dbus.SessionBus()
obj = bus.get_object("org.kde.StatusNotifierWatcher", "/StatusNotifierWatcher")
props = dbus.Interface(obj, "org.freedesktop.DBus.Properties")
sys.exit(0 if bool(props.Get("org.kde.StatusNotifierWatcher", "IsStatusNotifierHostRegistered")) else 1)
' 2>/dev/null; then
        ready=1
        break
    fi
    sleep 0.5
done
if [[ "$ready" -ne 1 ]]; then
    echo "xfce4-panel did not register StatusNotifierWatcher" >&2
    exit 1
fi
echo "xfce4-panel StatusNotifierWatcher is live"

NJMULE_CORE="$fake_engine" "$gui" --config-dir "$profile" >/dev/null 2>&1 &
gui_pid=$!

# Wait until njMule appears in xfce4-panel's RegisteredStatusNotifierItems.
item_service=""
for _ in $(seq 1 40); do
    item_service="$(python3 -c '
import dbus
bus = dbus.SessionBus()
obj = bus.get_object("org.kde.StatusNotifierWatcher", "/StatusNotifierWatcher")
props = dbus.Interface(obj, "org.freedesktop.DBus.Properties")
items = list(props.Get("org.kde.StatusNotifierWatcher", "RegisteredStatusNotifierItems"))
for item in items:
    print(item)
    break
' 2>/dev/null || true)"
    if [[ -n "$item_service" ]]; then
        break
    fi
    sleep 0.5
done
if [[ -z "$item_service" ]]; then
    echo "njMule did not register with xfce4-panel" >&2
    exit 1
fi
echo "njMule registered with xfce4-panel as: $item_service"

# Give X11/GTK time to paint the panel icon and main window, then capture screenshots.
sleep 3
scrot -o "$shot_dir/linux-desktop-with-tray.png"

# Activate the tray icon to hide the window into the tray and capture a second screenshot.
python3 - "$item_service" <<'PY'
import dbus, sys
service = sys.argv[1].split("/")[0]
bus = dbus.SessionBus()
obj = bus.get_object(service, "/StatusNotifierItem")
dbus.Interface(obj, "org.kde.StatusNotifierItem").Activate(dbus.Int32(0), dbus.Int32(0))
PY
sleep 2
scrot -o "$shot_dir/linux-desktop-hidden-in-tray.png"

# Crop the top panel bar (and zoomed right corner) and verify njMule's brand blue icon pixels are drawn.
python3 - "$shot_dir" <<'PY'
import os, sys
from PIL import Image

shot_dir = sys.argv[1]
full = Image.open(os.path.join(shot_dir, "linux-desktop-with-tray.png")).convert("RGB")
w, h = full.size
bar = full.crop((0, 0, w, 40))
bar.save(os.path.join(shot_dir, "linux-tray-bar.png"))
corner = full.crop((max(0, w - 200), 0, w, 40)).resize((800, 160), Image.Resampling.NEAREST)
corner.save(os.path.join(shot_dir, "linux-tray-zoom.png"))

# Count pixels matching njMule's brand blue (#24427A) in the right side of the top panel bar.
tray_region = full.crop((max(0, w - 300), 0, w, 40))
blue_px = sum(
    1 for (r, g, b) in tray_region.getdata()
    if abs(r - 0x24) <= 25 and abs(g - 0x42) <= 25 and abs(b - 0x7A) <= 25
)
print(f"Rendered njMule tray icon pixels in XFCE panel bar: {blue_px}")
assert blue_px >= 40, f"njMule icon was not visibly rendered in XFCE panel (blue_px={blue_px})"
PY
SH
    chmod +x "$work/xfce-tray-visual.sh"
    xvfb-run -a -s "-screen 0 1280x800x24" \
        dbus-run-session -- "$work/xfce-tray-visual.sh" \
        "$gui" "$work/fake-engine.sh" "$work/profile-xfce" "$shot_dir" "$work/home"
fi
