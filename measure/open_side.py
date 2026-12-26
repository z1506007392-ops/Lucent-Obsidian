# Measuring branch only: real pictures of the bar with the open apps past their divider, clicks and drags on it, and what it costs at rest.
import base64, ctypes, ctypes.wintypes as wt, io, json, os, pathlib, sqlite3, subprocess, sys, time
import psutil
from PIL import Image, ImageDraw, ImageGrab
u = ctypes.windll.user32
ctypes.windll.shcore.SetProcessDpiAwareness(2)
exe, part = sys.argv[1], sys.argv[2]
data = pathlib.Path(os.environ["APPDATA"]) / "airybar"
W = os.environ["WINDIR"]; PF = os.environ["ProgramFiles"]; PF86 = os.environ["ProgramFiles(x86)"]
CAND = [("文件资源管理器", W + r"\explorer.exe"), ("Google Chrome", PF + r"\Google\Chrome\Application\chrome.exe"), ("Microsoft Edge", PF86 + r"\Microsoft\Edge\Application\msedge.exe"),
        ("Firefox", PF + r"\Mozilla Firefox\firefox.exe"), ("记事本", W + r"\System32\notepad.exe"), ("7-Zip", PF + r"\7-Zip\7zFM.exe")]
PINS = [(n, p) for n, p in CAND if os.path.exists(p)]
print("OUT pins", PINS)
LOOSE = W + r"\System32\charmap.exe"

class DEVMODE(ctypes.Structure):
    _fields_ = [("name", wt.WCHAR * 32), ("a", wt.WORD * 4), ("fields", wt.DWORD), ("pos", wt.LONG * 2), ("o", wt.DWORD * 2), ("c", ctypes.c_short * 5), ("form", wt.WCHAR * 32), ("logpix", wt.WORD), ("bpp", wt.DWORD), ("w", wt.DWORD), ("h", wt.DWORD), ("rest", wt.DWORD * 10)]
def screen(w, h):
    d = DEVMODE(); d.a[2] = ctypes.sizeof(DEVMODE); d.fields = 0x180000; d.w, d.h = w, h
    print("OUT mode", w, h, "->", u.ChangeDisplaySettingsW(ctypes.byref(d), 0))
def wallpaper():
    im = Image.new("RGB", (1920, 1080)); dr = ImageDraw.Draw(im)
    for y in range(1080):
        t = y / 1079; dr.line([(0, y), (1920, y)], fill=(int(96 + 90 * t), int(150 + 50 * t), int(214 - 10 * t)))
    dr.ellipse([1150, 380, 2100, 1330], fill=(240, 190, 170)); dr.ellipse([-200, 650, 900, 1500], fill=(120, 190, 190))
    p = str(pathlib.Path("wall.bmp").resolve()); im.save(p); print("OUT wallpaper", u.SystemParametersInfoW(20, 0, p, 3))

def setup(ws, pins=None, order=None, **st):
    data.mkdir(parents=True, exist_ok=True)
    s = {"hasCompletedSetup": True, "launchAtLogin": False, "autoHideDock": False, "language": "zh", "schema": 99, "theme": "liquid-glass", "ecoMode": False, "captureVisible": True, "startButtonWidth": 1.0, **st}
    db = sqlite3.connect(data / "lucent.db")
    db.execute("CREATE TABLE IF NOT EXISTS kv (key TEXT PRIMARY KEY, value TEXT NOT NULL, updated_at INTEGER NOT NULL)")
    lay = json.dumps([{"instanceId": f"{w}-default", "widgetId": w, "span": z} for w, z in ws])
    pin = json.dumps([{"target": p, "name": n, "iconKey": p, "exe": p} for n, p in (PINS if pins is None else pins)])
    for k, v in (("settings", json.dumps(s)), ("layout", lay), ("pinned_apps", pin)):
        db.execute("INSERT OR REPLACE INTO kv VALUES (?,?,0)", (k, v))
    db.commit(); db.close()
def saved():
    db = sqlite3.connect(data / "lucent.db"); s = json.loads(db.execute("SELECT value FROM kv WHERE key='settings'").fetchone()[0]); db.close()
    return [pathlib.PureWindowsPath(p).stem for p in s.get("appOrder", [])]
def windows(pid, cls="LucentObsidianDock"):
    found = []
    @ctypes.WINFUNCTYPE(wt.BOOL, wt.HWND, wt.LPARAM)
    def cb(h, _):
        b = ctypes.create_unicode_buffer(64); u.GetClassNameW(h, b, 64)
        q = wt.DWORD(); u.GetWindowThreadProcessId(h, ctypes.byref(q))
        if q.value == pid and b.value == cls and u.IsWindowVisible(h):
            r = wt.RECT(); u.GetWindowRect(h, ctypes.byref(r)); found.append((r.left, r.top, r.right, r.bottom))
        return True
    u.EnumWindows(cb, 0); return found
def start(*args, live=True):
    env = {**os.environ, **({"LUCENT_FORCE_LIVE": "1"} if live else {})}
    p = subprocess.Popen([exe, *args], stderr=open("stderr.txt", "a"), env=env)
    for _ in range(40):
        if windows(p.pid): break
        time.sleep(0.25)
    time.sleep(4); print("OUT bar", windows(p.pid)); return p
def stop(p):
    subprocess.run([exe, "--quit"], timeout=30)
    try: p.wait(10)
    except Exception: p.kill()
def pic(im, n):
    o = io.BytesIO(); im.convert("RGB").save(o, "PNG"); t = base64.b64encode(o.getvalue()).decode()
    for i in range(0, len(t), 8000): print("PIC", n, t[i:i+8000])
def shot(p, n, box=None):
    im = ImageGrab.grab(); w, h = im.size
    pic(im.crop(box or (w // 2 - 560, h - 230, w // 2 + 560, h)), n)
def away(): u.SetCursorPos(30, 300)
def down(): u.mouse_event(2, 0, 0, 0, 0)
def up(): u.mouse_event(4, 0, 0, 0, 0)
def click(x, y): u.SetCursorPos(int(x), int(y)); time.sleep(0.4); down(); time.sleep(0.05); up()
apps = []
def op(*a): apps.append(subprocess.Popen(a)); time.sleep(3)
def close_all():
    for n in ("notepad.exe", "charmap.exe", "chrome.exe", "msedge.exe", "firefox.exe", "7zFM.exe", "mspaint.exe"):
        subprocess.run(["taskkill", "/f", "/im", n], capture_output=True)
    time.sleep(1.5)
def small():
    """Open windows out of the way of the bar."""
    @ctypes.WINFUNCTYPE(wt.BOOL, wt.HWND, wt.LPARAM)
    def cb(h, _):
        b = ctypes.create_unicode_buffer(64); u.GetClassNameW(h, b, 64)
        if u.IsWindowVisible(h) and b.value in ("Notepad", "Chrome_WidgetWin_1", "MozillaWindowClass", "MyWndClass", "#32770", "CharMap", "FM", "7-Zip::FM"): u.SetWindowPos(h, 0, 200, 60, 900, 500, 0x4)
        return True
    u.EnumWindows(cb, 0); time.sleep(0.5)

u.SystemParametersInfoW(0x1043, 0, ctypes.c_void_p(1), 3)
wallpaper(); screen(1920, 1080); time.sleep(1); close_all()
# The build machine's own console is not part of the picture.
@ctypes.WINFUNCTYPE(wt.BOOL, wt.HWND, wt.LPARAM)
def console(h, _):
    b = ctypes.create_unicode_buffer(64); u.GetClassNameW(h, b, 64)
    if b.value in ("CASCADIA_HOSTING_WINDOW_CLASS", "ConsoleWindowClass", "CabinetWClass") or (b.value == "#32770" and u.IsWindowVisible(h)): u.ShowWindow(h, 0); print("OUT hidden", b.value)
    return True
u.EnumWindows(console, 0); time.sleep(0.5)
FULL = [("apps", "auto"), ("hidden-tray", "auto"), ("clock", "1x1")]
NOTE = dict(PINS)["记事本"]
if part == "pictures":
    print("OUT scale", u.SystemParametersInfoW(0x009F, 2, None, 1)); time.sleep(3)
    for name, st in (("on", {}), ("off", {"splitOpenApps": False})):
        close_all(); setup(FULL, **st); p = start(); away(); time.sleep(1)
        if name == "on": shot(p, "nothing-open")
        op(NOTE); op(LOOSE)
        if len(PINS) > 5: op(dict(PINS)["7-Zip"])
        small(); away(); time.sleep(1.5); shot(p, "open-" + name)
        stop(p)
    print("OUT done", part)
elif part == "clicks":
    # Only the apps on the bar: the icons' places follow from the layout (medium size).
    pins = [x for x in PINS if x[0] in ("文件资源管理器", "记事本", "7-Zip", "Google Chrome")]
    n = len(pins); setup([("apps", "auto")], pins=pins); p = start()
    l, t, r, b = windows(p.pid)[0]; cx = (l + r) / 2
    def place(i, shelf, total):
        """The i-th icon's centre: `shelf` icons, the divider, the others."""
        split = 15 if 0 < shelf < total else 0
        w = 11 + 42 + total * 44 - 2 + split + 17 + 16 + 11
        return cx - w / 2 + 53 + 21 + 44 * i + (split if i >= shelf else 0)
    y = b - 23 - 24
    away(); time.sleep(1); shot(p, "c0")
    names = [x[0] for x in pins]; k = names.index("记事本")
    x = place(k, n, n); click(x, y); time.sleep(4); small(); away(); time.sleep(1.5); shot(p, "c1-clicked")
    print("OUT notepad runs after the click:", any(q.name().lower() == "notepad.exe" for q in psutil.process_iter()))
    # Minimized by a click on its new place, and back.
    fg = lambda: (lambda h: (lambda b: (u.GetClassNameW(h, b, 64), b.value)[1])(ctypes.create_unicode_buffer(64)))(u.GetForegroundWindow())
    a = fg(); click(place(n - 1, n - 1, n), y); time.sleep(1.5); print("OUT in front:", a, "after a click past the divider:", fg()); away(); time.sleep(1.5); shot(p, "c2-minimized")
    # The pins dragged while it is open: the first one after the second.
    x0, x1 = place(0, n - 1, n), place(1, n - 1, n) + 12
    u.SetCursorPos(int(x0), y); time.sleep(0.8); down(); time.sleep(0.8)
    for i in range(1, 16): u.SetCursorPos(int(x0 + (x1 - x0) * i / 15), y); time.sleep(0.03)
    time.sleep(0.3); shot(p, "c3-dragging"); up(); time.sleep(1.5); away(); time.sleep(1); shot(p, "c4-dragged"); print("OUT saved order:", saved(), "pins were", names)
    # A pin let go past the divider stays before it.
    x0, x1 = place(0, n - 1, n), place(n - 1, n - 1, n) + 30
    u.SetCursorPos(int(x0), y); time.sleep(0.8); down(); time.sleep(0.8)
    for i in range(1, 16): u.SetCursorPos(int(x0 + (x1 - x0) * i / 15), y); time.sleep(0.03)
    time.sleep(0.3); up(); time.sleep(1.5); away(); time.sleep(1); shot(p, "c5-across"); print("OUT saved order:", saved())
    # Two open apps change places, a third one opened then comes last, and nothing of it is saved.
    before = saved(); op(LOOSE); small(); away(); time.sleep(1.5); shot(p, "d0")
    x0, x1 = place(n - 1, n - 1, n + 1), place(n, n - 1, n + 1) + 12
    u.SetCursorPos(int(x0), y); time.sleep(0.8); down(); time.sleep(0.8)
    for i in range(1, 16): u.SetCursorPos(int(x0 + (x1 - x0) * i / 15), y); time.sleep(0.03)
    time.sleep(0.3); up(); time.sleep(1.5); away(); time.sleep(1.5); shot(p, "d1-swapped")
    op(dict(PINS)["7-Zip"]); small(); away(); time.sleep(1.5); shot(p, "d2-third"); print("OUT order saved meanwhile:", saved() != before)
    subprocess.run(["taskkill", "/f", "/im", "notepad.exe"], capture_output=True); time.sleep(2.5); shot(p, "c6-closed"); stop(p)
elif part == "edges":
    many = [(f"App {i}", p) for i, p in enumerate(sorted(str(q) for q in pathlib.Path(W, "System32").glob("*.exe")))]
    keep = [m for m in many if pathlib.Path(m[1]).stem.lower() in ("calc", "cmd", "cleanmgr", "colorcpl", "dfrgui", "eudcedit", "iexpress", "magnify", "mmc", "mobsync", "msconfig", "msinfo32", "mstsc", "narrator", "osk", "perfmon", "psr", "regedt32", "resmon", "sndvol", "taskmgr", "utilman", "wusa", "write", "charmap", "control", "displayswitch", "dxdiag", "fsquirt", "odbcad32", "recdisc", "rstrui", "sdclt", "shrpubw", "sigverif", "slui", "snippingtool", "winver", "optionalfeatures", "wscript", "presentationhost", "isoburn", "hdwwiz", "easeofaccessdialog")]
    setup(FULL, position="left"); p = start(); op(NOTE); op(LOOSE); small(); away(); time.sleep(1.5); w, h = ImageGrab.grab().size; shot(p, "side", (0, h // 2 - 330, 260, h // 2 + 330)); stop(p); close_all()
    pins = PINS + keep; print("OUT crowded:", len(pins)); setup(FULL, pins=pins, size="large"); p = start(); away(); time.sleep(1); im = ImageGrab.grab(); pic(im.crop((0, h - 170, w, h)), "crowded-0")
    op(NOTE); u.SetWindowPos(u.GetForegroundWindow(), 0, 200, 60, 900, 500, 0x4); time.sleep(1.5); im = ImageGrab.grab(); pic(im.crop((0, h - 170, w, h)), "crowded-1"); stop(p); close_all()
    setup(FULL); p = start("--open-settings", "dock"); time.sleep(2); click(968, 255); time.sleep(2); pic(ImageGrab.grab((440, 160, 1480, 870)), "settings"); stop(p)
    p = start("--open-settings", "appearance"); time.sleep(2); pic(ImageGrab.grab((440, 160, 1480, 870)), "appearance"); stop(p)
elif part == "cost":
    for name, st in (("off", {"splitOpenApps": False}), ("on", {}), ("off", {"splitOpenApps": False}), ("on", {})):
        close_all(); setup(FULL, theme="beige", **st); p = start(live=False); op(NOTE); op(LOOSE); small(); away(); time.sleep(4)
        q = psutil.Process(p.pid); a = sum(q.cpu_times()[:2]); time.sleep(15); b = sum(q.cpu_times()[:2])
        print("OUT cost", name, "CPU s in 15 s:", round(b - a, 3), "memory MB:", round(q.memory_info().rss / 2**20, 1), "private:", round(q.memory_info().private / 2**20, 1)); stop(p)
print("OUT", open("stderr.txt").read()[-1500:])
