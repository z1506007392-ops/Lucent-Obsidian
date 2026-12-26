# Measuring branch only: real pictures of Settings, and what the window costs.
import ctypes, ctypes.wintypes as wt, json, os, pathlib, sqlite3, subprocess, sys, time
import psutil
from PIL import ImageGrab
u = ctypes.windll.user32
ctypes.windll.shcore.SetProcessDpiAwareness(2)
exe, name, out = sys.argv[1], sys.argv[2], pathlib.Path(".")
data = pathlib.Path(os.environ["APPDATA"]) / "airybar"

class DEVMODE(ctypes.Structure):
    _fields_ = [("name", wt.WCHAR * 32), ("a", wt.WORD * 4), ("fields", wt.DWORD), ("pos", wt.LONG * 2), ("o", wt.DWORD * 2), ("c", ctypes.c_short * 5), ("form", wt.WCHAR * 32), ("logpix", wt.WORD), ("bpp", wt.DWORD), ("w", wt.DWORD), ("h", wt.DWORD), ("rest", wt.DWORD * 10)]
def modes():
    i, seen = 0, set()
    while True:
        d = DEVMODE(); d.a[2] = ctypes.sizeof(DEVMODE)
        if not u.EnumDisplaySettingsW(None, i, ctypes.byref(d)): return sorted(seen)
        seen.add((d.w, d.h)); i += 1
def screen(w, h):
    d = DEVMODE(); d.a[2] = ctypes.sizeof(DEVMODE); d.fields = 0x180000; d.w, d.h = w, h
    print("mode", w, h, "->", u.ChangeDisplaySettingsW(ctypes.byref(d), 0))
def scale(steps):
    print("scale +", steps, "->", u.SystemParametersInfoW(0x009F, steps, None, 1)); time.sleep(3)

def setup(**st):
    data.mkdir(parents=True, exist_ok=True)
    s = {"hasCompletedSetup": True, "launchAtLogin": False, "autoHideDock": False, "language": "zh", "schema": 99, "theme": "frost", "ecoMode": False, "dockAllMonitors": True, **st}
    db = sqlite3.connect(data / "lucent.db")
    db.execute("CREATE TABLE IF NOT EXISTS kv (key TEXT PRIMARY KEY, value TEXT NOT NULL, updated_at INTEGER NOT NULL)")
    ws = [("apps", "auto"), ("hidden-tray", "auto"), ("clock", "1x1")]
    lay = json.dumps([{"instanceId": f"{w}-default", "widgetId": w, "span": z} for w, z in ws])
    for k, v in (("settings", json.dumps(s)), ("layout", lay)):
        db.execute("INSERT OR REPLACE INTO kv VALUES (?,?,0)", (k, v))
    db.commit(); db.close()

CLASS = "LucentObsidianSettings"
def window(pid):
    found = []
    @ctypes.WINFUNCTYPE(wt.BOOL, wt.HWND, wt.LPARAM)
    def cb(h, _):
        b = ctypes.create_unicode_buffer(64); u.GetClassNameW(h, b, 64)
        p = wt.DWORD(); u.GetWindowThreadProcessId(h, ctypes.byref(p))
        if p.value == pid and b.value == CLASS and u.IsWindowVisible(h): found.append(h)
        return True
    u.EnumWindows(cb, 0)
    return found[0] if found else None

def start(exe, *args):
    err = open(out / "stderr.txt", "a")
    p = subprocess.Popen([exe, "--keep-taskbar", *args], stderr=err)
    if True:
        for _ in range(60):
            if window(p.pid): break
            time.sleep(0.5)
        else:
            print("DRAG no window", CLASS, "alive", p.poll() is None)
            @ctypes.WINFUNCTYPE(wt.BOOL, wt.HWND, wt.LPARAM)
            def cb(h, _):
                b = ctypes.create_unicode_buffer(64); u.GetClassNameW(h, b, 64); q = wt.DWORD(); u.GetWindowThreadProcessId(h, ctypes.byref(q))
                if q.value == p.pid: print("DRAG   has", b.value, bool(u.IsWindowVisible(h)))
                return True
            u.EnumWindows(cb, 0)
            for l in (data / "airybar.log", data / "lucent.log"):
                if l.exists(): print("DRAG   log", l.read_text(errors="ignore")[-600:].replace("\n", " | "))
    time.sleep(6)
    return p
def stop(exe, p):
    subprocess.run([exe, "--quit"], timeout=30)
    try: p.wait(15)
    except Exception: p.kill()
def rect(h):
    r = wt.RECT(); u.GetWindowRect(h, ctypes.byref(r)); return r.left, r.top, r.right, r.bottom
def click(x, y):
    u.SetCursorPos(int(x), int(y)); time.sleep(0.15); u.mouse_event(2, 0, 0, 0, 0); time.sleep(0.05); u.mouse_event(4, 0, 0, 0, 0); time.sleep(0.2)
def shot(p, name, z):
    h = window(p.pid)
    if not h: return print("no window for", name)
    l, t, r, b = rect(h); pad = 23 * z
    u.SetCursorPos(int(l + pad + 300 * z), int(t + pad + 4)); time.sleep(1.2)
    ImageGrab.grab((int(l + pad - 12 * z), int(t + pad - 12 * z), int(r - pad + 12 * z), int(b - pad + 12 * z))).save(out / f"{name}.png")


import base64, io
from PIL import Image, ImageChops
def full(on):
    print("DRAG show contents while dragging:", on, u.SystemParametersInfoW(0x0025, on, None, 0)); v = wt.BOOL(); u.SystemParametersInfoW(0x0026, 0, ctypes.byref(v), 0); print("DRAG reads back", v.value)
def to(x, y): u.SetCursorPos(int(x), int(y)); time.sleep(0.05)
def down(): u.mouse_event(2, 0, 0, 0, 0); time.sleep(0.25)
def up(): u.mouse_event(4, 0, 0, 0, 0); time.sleep(0.5)
def pic(im, n):
    o = io.BytesIO(); im.convert("RGB").save(o, "JPEG", quality=90); t = base64.b64encode(o.getvalue()).decode()
    for i in range(0, len(t), 8000): print("PIC", n, t[i:i+8000])
def ring(im, box):
    """Share of near-black pixels on the outline of box, 3 px either side, best line."""
    l, t, r, b = box; px = im.convert("L").load(); best = 0
    for d in range(-3, 4):
        pts = [(x, t + d) for x in range(l + 40, r - 40, 3)] + [(x, b + d) for x in range(l + 40, r - 40, 3)]
        pts = [(x, y) for x, y in pts if 0 <= x < im.width and 0 <= y < im.height]
        best = max(best, sum(px[p] < 40 for p in pts) / max(1, len(pts)))
    return round(best, 2)
# A light, plain screen behind the window, so that the outline shows.
import tkinter, threading
def backdrop():
    w = tkinter.Tk(); w.overrideredirect(True); w.geometry("1840x960+40+20"); w.configure(bg="#dfe6ee"); w.mainloop()
threading.Thread(target=backdrop, daemon=True).start(); time.sleep(2)
screen(1920, 1080); time.sleep(2)
WINDOWS = [("settings", "LucentObsidianSettings", ["--open-settings", "appearance"], (163, 603)), ("picker", "LucentObsidianPicker", ["--open-picker"], (60, 59)), ("wizard", "LucentObsidianSetup", ["--setup-wizard"], (95, 53))]
for on in (0, 1):
    full(on)
    for what, CLASS, args, (gx, gy) in WINDOWS:
        setup(settingsLook="light"); p = start(exe, *args); h = window(p.pid)
        if not h: stop(exe, p); continue
        a = rect(h); x, y = a[0] + gx, a[1] + gy; tag = f"DRAG {name} {what} full={on}"
        to(x, y); down(); up(); b = rect(h); print(tag, "click moved it by", (b[0]-a[0], b[1]-a[1]))
        to(x, y); down()
        late = []
        for i in range(1, 9):
            u.SetCursorPos(x - i * 10, y - i * 5); time.sleep(0.12); q = rect(h); late.append(abs(q[0] - (a[0] - i * 10)))
        print(tag, "behind the mouse at each step, px:", late)
        time.sleep(0.5); im = ImageGrab.grab(); m = rect(h); up(); e = rect(h)
        o = (a[0] - 80, a[1] - 40, a[2] - 80, a[3] - 40)
        print(tag, "held: moved by", (m[0]-a[0], m[1]-a[1]), "outline", ring(im, o), "released: moved by", (e[0]-a[0], e[1]-a[1]), "size", (e[2]-e[0], e[3]-e[1]))
        if on == 0: pic(im.crop((max(0, o[0] - 60), max(0, o[1] - 60), o[2] + 140, o[3] + 100)), f"{name}-{what}")
        to(x + 200, y); f = rect(h); print(tag, "mouse moves after the release: moved by", (f[0]-e[0], f[1]-e[1]))
        # Escape puts it back and does not close it.
        x, y = f[0] + gx, f[1] + gy; to(x, y); down(); to(x + 30, y + 20); time.sleep(0.2); g = rect(h) if window(p.pid) else None
        u.keybd_event(0x1B, 1, 0, 0); u.keybd_event(0x1B, 1, 2, 0); time.sleep(0.5); k = rect(h) if window(p.pid) else None; to(x + 60, y); up(); k2 = rect(h) if window(p.pid) else None
        print(tag, "Escape while held:", f, g, k, k2)
        if k2 is None: stop(exe, p); continue
        # Released beside the window, at the edge of the screen.
        f = rect(h); x, y = f[0] + gx, f[1] + gy; to(x, y); down(); u.SetCursorPos(2, 2); time.sleep(0.4); i2 = rect(h); print(tag, "held in the corner", i2); up(); e = rect(h); to(500, 500); print(tag, "to the corner:", (e[0] + gx, e[1] + gy), "stays", rect(h) == e)
        # Another window takes the front while it is held.
        f = rect(h); to(f[0] + gx, f[1] + gy); down(); to(f[0] + gx + 40, f[1] + gy + 40); n = subprocess.Popen(["notepad.exe"]); time.sleep(3); print(tag, "after another window opened: held", rect(h)); up(); e = rect(h); to(900, 700); to(950, 720); print(tag, "then released: stays", rect(h) == e, "alive", p.poll() is None); n.kill()
        stop(exe, p)
u.SystemParametersInfoW(0x0025, 1, None, 0)
print(open("stderr.txt").read()[-1500:])
