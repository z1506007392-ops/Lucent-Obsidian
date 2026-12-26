# Installs a real older version, gives it some settings, then runs the new Airybar installer over it, and checks that the
# settings are there and that nothing of the old one is left. Every new version has to pass this. -From:
#   obsidian   the original author's Lucent Obsidian 3.0.25, which this app comes from, running
#   nsis, msi  Lucent 2.1.6, running
#   1.0.0      installed over Lucent Obsidian 3.0.25, as this app's first users did, running
#   1.0.1      in another folder than the new one, ended as by a power cut: the Windows taskbar was not given back
#   none
# For a throw-away machine only (CI): it installs and uninstalls for real.
param([ValidateSet("obsidian", "nsis", "msi", "1.0.0", "1.0.1", "none")][string]$From = "obsidian", [string]$SetupDir = "setup")
$ErrorActionPreference = "Stop"
if (-not $env:CI) { throw "throw-away machines only" }
New-Item -ItemType Directory -Force upgrade-log | Out-Null
$script:failed = 0
function Check($what, $ok) { Write-Host ("{0}  {1}" -f $(if ($ok) { "ok  " } else { "FAIL" }), $what); if (-not $ok) { $script:failed++ } }
function Save-Screen($name) {
    try {
        Add-Type -AssemblyName System.Windows.Forms, System.Drawing
        $b = [Windows.Forms.SystemInformation]::VirtualScreen
        $bmp = New-Object Drawing.Bitmap $b.Width, $b.Height
        [Drawing.Graphics]::FromImage($bmp).CopyFromScreen($b.Location, [Drawing.Point]::Empty, $b.Size)
        $bmp.Save("$pwd\upgrade-log\$name.png")
    } catch { Write-Host "no screenshot: $_" }
}
# The app itself, without its helper processes (guardian, key helper).
function Main-Process($name) { @(Get-CimInstance Win32_Process -Filter "Name='$name.exe'" | Where-Object { $_.CommandLine -notmatch "--lucent-" }) }
function Read-Settings($folder) { python -c "import os,sqlite3;c=sqlite3.connect(os.environ['APPDATA']+'/$folder/lucent.db');print('\n'.join(str(r) for r in c.execute('select * from kv')))" }
function Wait-For($seconds, $test) { for ($i = 0; $i -lt $seconds; $i++) { if (& $test) { return $true }; Start-Sleep 1 }; return $false }
function Get-Setup($url, $file, $sha) {
    Invoke-WebRequest $url -OutFile $file -UseBasicParsing
    if ($sha -and (Get-FileHash ".\$file" -Algorithm SHA256).Hash -ne $sha) { throw "$url is not the file this test was written for" }
}
# A finished setup, a look, a pin and a picture of its own, as a real user has.
function Seed($folder, $more) {
    @"
import json, os, sqlite3
c = sqlite3.connect(os.environ['APPDATA'] + '/$folder/lucent.db')
row = c.execute("select value from kv where key='settings'").fetchone()
s = json.loads(row[0]) if row else {'schema': 8}
s.update(hasCompletedSetup=True, theme='cobalt', language='zh', $more)
pad = r'C:\Windows\notepad.exe'
pins = [dict(target=pad, name='Kept pin', iconKey=pad, exe=pad)]
for key, value in (('settings', json.dumps(s)), ('pinned_apps', json.dumps(pins)), ('upgrade_test', 'kept')):
    c.execute("insert or replace into kv(key, value, updated_at) values(?, ?, 0)", (key, value))
c.commit()
"@ | Set-Content seed.py -Encoding ascii
    python seed.py
    Check "settings were seeded" ($LASTEXITCODE -eq 0)
    New-Item -ItemType Directory -Force "$env:APPDATA\$folder\widget_media" | Out-Null
    Set-Content "$env:APPDATA\$folder\widget_media\frame-17.gif" "kept"
}
# Everything on this PC that carries a former name: files, the registry (names and contents), scheduled tasks.
function Traces {
    $name = "lucent|wingloss|winglass|ayoubyone"
    # Airybar's own database, and what Windows itself writes down about any program that ran.
    $fine = '\\Roaming\\airybar\\lucent\.db|\\NotifyIconSettings\\|\\MuiCache|\\AppCompatFlags\\|\\CurrentVersion\\(UFH|RunNotification|Search|Explorer\\FeatureUsage)\b'
    $found = @(foreach ($root in $env:APPDATA, $env:LOCALAPPDATA, $env:ProgramData, $env:ProgramFiles, ${env:ProgramFiles(x86)}, $env:PUBLIC, $desk) {
        Get-ChildItem $root -Recurse -Depth 5 -Force -ErrorAction SilentlyContinue | Where-Object { $_.Name -match $name } | ForEach-Object { "file  $($_.FullName)" }
    })
    $machine = "HKLM\Software\Microsoft\Windows\CurrentVersion"
    $found += @(foreach ($place in "HKCU", "$machine\Uninstall", "$machine\Run", "HKLM\Software\Classes\Installer\Products") {
        foreach ($word in "lucent", "wingloss", "winglass", "ayoubyone") {
            $key = ""
            foreach ($line in (reg query $place /s /f $word)) {
                if ($line -match "^HKEY_") { $key = $line; if (($line -split "\\")[-1] -match $name) { "reg   $line" } }
                elseif ($line -match "^    ") { "reg   $key :: $($line.Trim())" }
            }
        }
    })
    # reg.exe says « nothing found » with an exit code, which would end the job.
    $global:LASTEXITCODE = 0
    $found += @(Get-ScheduledTask -ErrorAction SilentlyContinue | Where-Object { $_.TaskName -match $name } | ForEach-Object { "task  $($_.TaskName)" })
    $found | Where-Object { $_ -notmatch $fine } | Sort-Object -Unique
}
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class Tray {
  [StructLayout(LayoutKind.Sequential)] struct AppBar { public int size; public IntPtr window; public uint message, edge; public int left, top, right, bottom; public IntPtr param; }
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindow(string c, string n);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("shell32.dll")] static extern IntPtr SHAppBarMessage(uint m, ref AppBar d);
  public static bool Visible() { return IsWindowVisible(FindWindow("Shell_TrayWnd", null)); }
  public static bool AutoHides() { var d = new AppBar(); d.size = Marshal.SizeOf(typeof(AppBar)); return (SHAppBarMessage(4, ref d).ToInt64() & 1) == 1; }
}
"@

$uninstall = "Software\Microsoft\Windows\CurrentVersion\Uninstall"
$run = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
$approved = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"
$airybar = "https://github.com/z1506007392-ops/Airybar/releases/download"
$author = "https://github.com/Ayoub-Yone"
$desk = [Environment]::GetFolderPath("Desktop")
$new = "$env:LOCALAPPDATA\Airybar\airybar.exe"
$autoHid = [Tray]::AutoHides()

if ($From -in "obsidian", "1.0.0") {
    $old = "$env:LOCALAPPDATA\Lucent Obsidian\lucent-obsidian.exe"
    # This repository no longer publishes its versions from before the new name. The author's has the same names and folders.
    Get-Setup "$author/Lucent-Obsidian/releases/download/v3.0.25/LucentObsidian_3.0.25_x64-setup.exe" old.exe "55614aeca691be931a90c53918bc2ae82740cbf79811d39699dcbd6476a08c91"
    Start-Process .\old.exe "/S" -Wait
    Check "Lucent Obsidian 3.0.25 is installed" (Test-Path $old)
    Start-Process $old "--hide-taskbar"
    Check "it makes its database" (Wait-For 60 { Test-Path "$env:APPDATA\lucent-obsidian\lucent.db" })
    Start-Sleep 10
    Start-Process $old "--quit" -Wait
    Seed "lucent-obsidian" "launchAtLogin=True, dockRadius=21"
    # Turned off in Task Manager: must stay off under the new name.
    if (-not (Test-Path $approved)) { New-Item $approved -Force | Out-Null }
    New-ItemProperty $approved -Name LucentObsidian -PropertyType Binary -Value ([byte[]](3,0,0,0,1,2,3,4,5,6,7,8)) -Force | Out-Null
    $link = (New-Object -ComObject WScript.Shell).CreateShortcut("$desk\Lucent Obsidian.lnk")
    $link.TargetPath = $old; $link.Save()
    # What its updater downloaded.
    Set-Content "$env:TEMP\LucentObsidian_3.0.26_x64-setup.exe" "x"
    if ($From -eq "obsidian") {
        Start-Process $old "--lucent-admin-keys on" -Wait
        Check "its key helper is in Program Files" (Test-Path "$env:ProgramFiles\Lucent Obsidian Keys\lucent-obsidian-keys.exe")
    }
    Start-Process $old "--hide-taskbar"
    Start-Sleep 20
    Save-Screen "1-lucent-obsidian"
    Check "Lucent Obsidian runs, the Windows taskbar hidden" ((@(Main-Process "lucent-obsidian").Count -eq 1) -and -not [Tray]::Visible())
    Check "it starts with the session" ((Get-Item $run).Property -contains "LucentObsidian")
}
if ($From -eq "1.0.0") {
    Get-Setup "$airybar/v1.0.0/Airybar_1.0.0_x64-setup.exe" older.exe "c5ff0053d0272312809e03c9d7e82663a08faf450b56858f56c894834e30bd1f"
    Start-Process .\older.exe "/S /RELAUNCH"
    Check "Airybar 1.0.0 takes over" (Wait-For 60 { Test-Path "$env:APPDATA\airybar\lucent.db" })
    Start-Sleep 20
    Check "Airybar 1.0.0 runs" (@(Main-Process "airybar").Count -eq 1)
    Check "it left Lucent Obsidian's data" (Test-Path "$env:APPDATA\lucent-obsidian\lucent.db")
}
if ($From -eq "1.0.1") {
    $old = "$env:LOCALAPPDATA\Old place\Airybar\airybar.exe"
    Get-Setup "$airybar/v1.0.1/Airybar_1.0.1_x64-setup.exe" older.exe "9b08530241dd0203c21d25374a3afd077b5eec8b6ca7218d6ac42c77c4b2d8c8"
    Start-Process .\older.exe "/S /D=$env:LOCALAPPDATA\Old place\Airybar" -Wait
    Check "Airybar 1.0.1 is installed in another folder" (Test-Path $old)
    Start-Process $old "--hide-taskbar"
    Check "it makes its database" (Wait-For 60 { Test-Path "$env:APPDATA\airybar\lucent.db" })
    Start-Sleep 10
    Start-Process $old "--quit" -Wait
    Seed "airybar" "launchAtLogin=True, dockRadius=21"
    $link = (New-Object -ComObject WScript.Shell).CreateShortcut("$desk\Airybar.lnk")
    $link.TargetPath = $old; $link.Save()
    Start-Process $old "--hide-taskbar"
    Start-Sleep 20
    Check "Airybar 1.0.1 runs, the Windows taskbar hidden" ((@(Main-Process "airybar").Count -eq 1) -and -not [Tray]::Visible())
    # The guardian first, or it repairs the taskbar.
    Get-CimInstance Win32_Process -Filter "Name='airybar.exe'" | Sort-Object { $_.CommandLine -notmatch "--lucent-guardian" } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
    Start-Sleep 3
    Check "ended by force, it leaves what the Windows taskbar was like" (Test-Path "$env:APPDATA\lucent\taskbar_state.json")
}
if ($From -in "nsis", "msi") {
    if ($From -eq "nsis") {
        $old = "$env:LOCALAPPDATA\Lucent\lucent.exe"
        Get-Setup "$author/Lucent/releases/download/v2.1.6/Lucent_2.1.6_x64-setup.exe" old.exe
        Start-Process .\old.exe "/S" -Wait
        # What its updater downloaded.
        New-Item -ItemType Directory -Force "$env:TEMP\Lucent-2.1.6-updater-aB3xYz" | Out-Null
        Set-Content "$env:TEMP\Lucent-2.1.6-updater-aB3xYz\Lucent-2.1.6-installer.exe" "x"
    } else {
        $old = "$env:ProgramFiles\Lucent\lucent.exe"
        Get-Setup "$author/Lucent/releases/download/v2.1.6/Lucent_2.1.6_x64_en-US.msi" old.msi
        Start-Process msiexec "/i old.msi /qn /norestart" -Wait
    }
    Check "Lucent 2.1.6 is installed" (Test-Path $old)
    Start-Process $old
    Check "Lucent 2.1.6 makes its database" (Wait-For 60 { Test-Path "$env:APPDATA\lucent\lucent.db" })
    Start-Sleep 25
    # Forced: on a first start its setup window is open and ignores a polite request.
    cmd /c "taskkill /F /IM lucent.exe >nul 2>&1"
    Check "Lucent 2.1.6 closes" (Wait-For 20 { @(Get-Process lucent -ErrorAction SilentlyContinue).Count -eq 0 })
    Seed "lucent" "autoHideDock=False, trayPinned=['explorer'], disabledModules=[]"
    Start-Process $old
    Start-Sleep 20
    Save-Screen "1-lucent"
    Get-Process lucent -ErrorAction SilentlyContinue | Format-Table Id, Path | Out-String | Write-Host
    if ($From -eq "nsis") {
        $link = (New-Object -ComObject WScript.Shell).CreateShortcut("$desk\Lucent.lnk")
        $link.TargetPath = $old; $link.Save()
    }
}
if ($From -in "obsidian", "nsis", "msi", "1.0.0") {
    $before = @(Traces)
    Check "the search for traces sees them ($($before.Count))" ($before.Count -gt 3)
    $before | Set-Content upgrade-log\traces-before.txt
}

$setup = (Get-ChildItem $SetupDir -Recurse -Filter "Airybar_*_x64-setup.exe" | Select-Object -First 1).FullName
# Lucent 2.x's own updater started an installer like this.
$arguments = if ($From -in "nsis", "msi") { "/P /R /UPDATE /ARGS" } elseif ($From -eq "1.0.1") { "/S /D=$env:LOCALAPPDATA\Airybar" } else { "/S /RELAUNCH" }
$p = Start-Process $setup $arguments -PassThru
Check "the installer ends" ($p.WaitForExit(180000))
if ($From -eq "1.0.1") {
    # Not opened by the installer: what starts it must not wait for its first start.
    Check "it starts with the session from the new folder" ((Get-ItemProperty $run).Airybar -eq "`"$new`"")
    Check "the desktop shortcut opens the new one" ((New-Object -ComObject WScript.Shell).CreateShortcut("$desk\Airybar.lnk").TargetPath -eq $new)
    Start-Process "$desk\Airybar.lnk"
}
Start-Sleep 25
Save-Screen "2-airybar"

Check "Airybar is installed" (Test-Path $new)
Check "one copy of Airybar runs" (@(Main-Process "airybar").Count -eq 1)
Check "no former version left running" (@(Get-Process lucent, lucent-obsidian, lucent-obsidian-keys -ErrorAction SilentlyContinue).Count -eq 0)
Check "the Windows taskbar is hidden" (-not [Tray]::Visible())
Check "its Start menu shortcut exists" (Test-Path "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Airybar.lnk")
Check "it is in Windows' installed apps" ((Get-ItemProperty "HKCU:\$uninstall\Airybar").InstallLocation -eq "$env:LOCALAPPDATA\Airybar")
Check "its data folder exists" (Test-Path "$env:APPDATA\airybar\lucent.db")
Check "it starts with the session" ((Get-ItemProperty $run).Airybar -eq "`"$new`"")

if ($From -ne "none") {
    $look = Read-Settings "airybar"
    $kept = '"theme": ?"cobalt"', '"language": ?"zh"', '"hasCompletedSetup": ?true', "Kept pin", "'upgrade_test', 'kept'"
    if ($From -notin "nsis", "msi") { $kept += '"dockRadius": ?21' }
    foreach ($it in $kept) { Check "kept: $it" ([bool]($look -match $it)) }
    Check "kept: the pictures" ((Get-Content "$env:APPDATA\airybar\widget_media\frame-17.gif" -ErrorAction SilentlyContinue) -eq "kept")
}
if ($From -in "obsidian", "1.0.0") {
    $choice = Get-ItemProperty $approved
    Check "kept: Task Manager's choice" ($choice.Airybar[0] -eq 3)
}
if ($From -in "obsidian", "1.0.0", "nsis") { Check "kept: the desktop shortcut" (Test-Path "$desk\Airybar.lnk") }
if ($From -eq "1.0.1") { Check "the other folder is gone" (-not (Test-Path (Split-Path $old))) }
if ($From -eq "obsidian") {
    # A silent install may not ask for administrator rights: the app does it later, with this.
    Start-Process $new "--lucent-admin-keys on" -Wait
    Check "the new key helper is in Program Files" (Test-Path "$env:ProgramFiles\Airybar Keys\airybar-keys.exe")
    Start-Process $new "--lucent-admin-keys off" -Wait
    Check "and is gone when turned off" (-not (Test-Path "$env:ProgramFiles\Airybar Keys"))
}
$left = @(Traces)
Check "nothing of a former version is left" ($left.Count -eq 0)
$left | ForEach-Object { Write-Host "      $_" }

if ($From -eq "obsidian") {
    # The next update: the same installer over the running copy.
    $p = Start-Process $setup "/S /RELAUNCH" -PassThru
    Check "a second install ends" ($p.WaitForExit(180000))
    Start-Sleep 20
    Check "still one copy" (@(Main-Process "airybar").Count -eq 1)
    Check "the settings are still there" ([bool]((Read-Settings "airybar") -match '"dockRadius": ?21'))
    Check "the Windows taskbar is hidden again" (-not [Tray]::Visible())

    # Ended by force: the guardian gives the Windows taskbar back.
    Stop-Process -Id @(Main-Process "airybar")[0].ProcessId -Force
    Check "the Windows taskbar comes back after a crash" (Wait-For 15 { [Tray]::Visible() })
    Start-Process $new "--hide-taskbar"
    Start-Sleep 15
    Check "it starts again" ((@(Main-Process "airybar").Count -eq 1) -and -not [Tray]::Visible())
}

Start-Process "$env:LOCALAPPDATA\Airybar\uninstall.exe" "/S" -Wait
Check "uninstalling closes it" (Wait-For 40 { @(Get-Process airybar -ErrorAction SilentlyContinue).Count -eq 0 })
Check "the Windows taskbar is back as it was" (Wait-For 10 { [Tray]::Visible() -and ([Tray]::AutoHides() -eq $autoHid) })
Check "nothing starts with the session any more" (-not ((Get-Item $run).Property -like "Airybar"))
Save-Screen "3-uninstalled"
Copy-Item "$env:APPDATA\airybar\exit.log" upgrade-log\ -ErrorAction SilentlyContinue
if (Test-Path upgrade-log\exit.log) { Get-Content upgrade-log\exit.log }
if ($script:failed) { throw "$($script:failed) check(s) failed" }
