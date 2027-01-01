# The finished setup: installing, updating, removing, with its window and without. Only in the throwaway Windows. Last line: "0 bad".
if ($env:USERNAME -ne 'WDAGUtilityAccount') { 'only in the throwaway Windows'; exit 1 }
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Text;
public static class W { delegate bool Each(IntPtr h, IntPtr l); [DllImport("user32")] static extern bool EnumWindows(Each e, IntPtr l); [DllImport("user32", CharSet = CharSet.Unicode)] static extern int InternalGetWindowText(IntPtr h, StringBuilder s, int n); [DllImport("user32")] static extern bool IsWindowVisible(IntPtr h);
public static IntPtr Find(string t) { IntPtr r = IntPtr.Zero; EnumWindows((h, l) => { var a = new StringBuilder(200); InternalGetWindowText(h, a, 200); if (a.ToString() == t && IsWindowVisible(h)) { r = h; return false; } return true; }, IntPtr.Zero); return r; }
[DllImport("user32")] public static extern bool SetForegroundWindow(IntPtr h); [DllImport("user32")] public static extern bool SetCursorPos(int x, int y); [DllImport("user32")] public static extern void mouse_event(uint f, int x, int y, int d, UIntPtr e); [DllImport("user32")] public static extern bool ClientToScreen(IntPtr h, ref P p); [DllImport("user32")] public static extern bool GetWindowRect(IntPtr h, out R r);
[DllImport("user32")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l); [DllImport("user32")] public static extern bool SetProcessDPIAware(); [DllImport("user32")] public static extern uint GetDpiForWindow(IntPtr h); [DllImport("user32")] public static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, IntPtr l); public struct R { public int l, t, r, b; } public struct P { public int x, y; } }
'@
[void][W]::SetProcessDPIAware(); $script:bad = 0
function Say($ok, $s) { if ($ok) { "ok   $s" } else { "BAD  $s"; $script:bad++ } }
function Until($s, $f) { $w = [Diagnostics.Stopwatch]::StartNew(); while ($w.Elapsed.TotalSeconds -lt $s) { if (& $f) { return $true }; Start-Sleep -m 100 }; $false }
function Shot($n, $t) { $h = [W]::Find($t); $r = New-Object W+R; [void][W]::GetWindowRect($h, [ref]$r); $b = New-Object Drawing.Bitmap ($r.r - $r.l), ($r.b - $r.t); $g = [Drawing.Graphics]::FromImage($b); $g.CopyFromScreen($r.l, $r.t, 0, 0, $b.Size); $b.Save("C:\out\akari-$n.png"); $g.Dispose(); $b.Dispose() }
function Icons($t) { $h = [W]::Find($t); [W]::SendMessageW($h, 0x7f, [IntPtr]0, [IntPtr]0) -ne 0 -and [W]::SendMessageW($h, 0x7f, [IntPtr]1, [IntPtr]0) -ne 0 }
function Click($t, $x, $y) { $h = [W]::Find($t); [void][W]::SetForegroundWindow($h); $f = [W]::GetDpiForWindow($h) / 96; $p = New-Object W+P; $p.x = [int]($x * $f); $p.y = [int]($y * $f); [void][W]::ClientToScreen($h, [ref]$p); [void][W]::SetCursorPos($p.x, $p.y); Start-Sleep -m 150; [W]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -m 60; [W]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -m 250 }
$setup = (Get-Item C:\mine\Akari-Setup.exe).FullName; $dir = 'C:\Program Files\Akari'; $exe = "$dir\akari.exe"; $T = 'Akari Setup'
$uninst = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Akari'; $run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
# Without Windows' shell, which would ask about a downloaded file and wait for ever.
function Go($f, $a = '') { $i = New-Object Diagnostics.ProcessStartInfo $f, $a; $i.UseShellExecute = $false; [Diagnostics.Process]::Start($i) }
function Quiet($f, $a) { $p = Go $f $a; if (-not $p.WaitForExit(30000)) { $n = ++$script:hung; $b = New-Object Drawing.Bitmap 1920, 1080; $g = [Drawing.Graphics]::FromImage($b); $g.CopyFromScreen(0, 0, 0, 0, $b.Size); $b.Save("C:\out\akari-hangs$n.png"); $p.Kill(); return 'hangs' }; $p.ExitCode }
function Helper { Get-CimInstance Win32_Process -Filter "Name='akari.exe'" | Where-Object { $_.CommandLine -match '--(logon|helper)' } }
function Svc { Get-CimInstance Win32_Service -Filter "Name='AkariHardware'" }
function RunLine { (Get-ItemProperty $run -EA 0).Akari }
$script:asker = {
  param($q) try { $c = New-Object IO.Pipes.NamedPipeClientStream '.', 'Akari.Hardware', ([IO.Pipes.PipeAccessRights]'ReadWrite, Synchronize'), ([IO.Pipes.PipeOptions]::None), ([Security.Principal.TokenImpersonationLevel]::Identification), ([IO.HandleInheritability]::None)
    $c.Connect(3000); $b = [Text.Encoding]::UTF8.GetBytes("$q`n"); $c.Write($b, 0, $b.Length); (New-Object IO.StreamReader $c).ReadLine(); $c.Dispose() } catch { "refused: $($_.Exception.Message)" } }
Set-Content "$setup" -Stream Zone.Identifier -Value "[ZoneTransfer]`r`nZoneId=3"

"-- a folder that leads somewhere else"
md C:\elsewhere -Force | Out-Null; cmd /c mklink /J "$dir" C:\elsewhere | Out-Null
$c = Quiet $setup '--quiet'; Say ($c -eq 13 -and -not (Get-ChildItem C:\elsewhere) -and -not (Test-Path $uninst) -and -not (Svc)) "a linked folder is refused and nothing changed (ended with $c)"
cmd /c rmdir "$dir"

"-- the first time, with its window"
[void](Go $setup); Say (Until 20 { [W]::Find($T) -ne 0 }) 'the setup opens'; Start-Sleep -m 900
Say (Icons $T) "Akari's icon is in its title bar and on the taskbar"
Click $T 48 419; Shot 1-asks $T                    # "Temperatures and fans", off here as there is no PawnIO
Click $T 617 515; Start-Sleep -m 700; Shot 2-works $T
Say (Until 40 { (Helper) -and (Svc) -and (Svc).State -eq 'Running' }) 'the helper and the service run'; Start-Sleep -m 2500; Shot 3-done $T
Say ((Get-FileHash $exe).Hash -eq (Get-FileHash $setup).Hash) 'the program in Program Files is this file'
Say (-not (Get-Item $exe -Stream Zone.Identifier -EA 0)) 'the mark of a download stayed behind'
Say (@(Get-ChildItem $dir).Count -eq 1) 'nothing else lies beside it'
$e = Get-ItemProperty $uninst; Say ($e.DisplayName -eq 'Akari' -and $e.DisplayVersion -eq (Get-Item $exe).VersionInfo.ProductVersion -and (Test-Path ($e.UninstallString -replace '^"([^"]+)".*', '$1'))) "Windows lists it: $($e.DisplayName) $($e.DisplayVersion)"
Say ((RunLine) -eq "`"$exe`" --logon") "it starts with Windows: $(RunLine)"
$lnk = "$env:ProgramData\Microsoft\Windows\Start Menu\Programs\Akari.lnk"; Say ((Test-Path $lnk) -and (New-Object -ComObject WScript.Shell).CreateShortcut($lnk).TargetPath -eq $exe -and -not (Test-Path "$env:PUBLIC\Desktop\Akari.lnk")) 'it stands in the Start menu, and not on the desktop, which was not asked for'
$s = Svc; Say ($s.StartName -eq 'LocalSystem' -and $s.StartMode -eq 'Auto' -and $s.PathName -eq "`"$exe`" --service") "the service: $($s.PathName), $($s.StartMode)"

"-- the service, asked by somebody without rights"
$pw = -join ((65..90) + (97..122) + (48..57) | Get-Random -Count 10 | % { [char]$_ }) ; $pw = "$pw!aA1"; net user guest2 $pw /add /y | Out-Null   # over 14 characters it asks back
$cred = New-Object Management.Automation.PSCredential 'guest2', (ConvertTo-SecureString $pw -AsPlainText -Force); md C:\g -Force | Out-Null; icacls C:\g /grant 'guest2:(OI)(CI)F' | Out-Null
@"
`$ask = { $asker }
"cpu: " + (& `$ask '{"ask":"cpu"}')
"other: " + (& `$ask '{"ask":"write","port":1}')
"junk: " + (& `$ask 'x')
try { `$n = New-Object IO.Pipes.NamedPipeServerStream 'Akari.Hardware'; "pipe: taken" } catch { "pipe: refused" }
try { [IO.File]::WriteAllText('$dir\x.dll', 'x'); "folder: written" } catch { "folder: refused" }
try { [IO.File]::OpenWrite('$exe').Close(); "exe: open" } catch { "exe: refused" }
"stop: " + ((sc.exe stop AkariHardware) -join ' ')
"config: " + ((sc.exe config AkariHardware binPath= C:\g\x.exe) -join ' ')
"@ | Set-Content C:\g\ask.ps1 -Encoding UTF8
Start-Process powershell -Credential $cred -WorkingDirectory C:\g -WindowStyle Hidden -Wait -ArgumentList '-NoProfile -ExecutionPolicy Bypass -Command "& C:\g\ask.ps1 *> C:\g\said.txt"'
$said = Get-Content C:\g\said.txt -EA 0; $said | % { "     $_" }
Say ($said -match '^cpu: \{"cpu":null\}') 'it answers an ordinary person (no PawnIO here, so no temperature)'
Say (($said -match '^other: .*unknown question') -and ($said -match '^junk: .*bad request')) 'it knows its questions and nothing else'
Say (($said -match '^pipe: refused') -and ($said -match '^folder: refused') -and ($said -match '^exe: refused')) 'its name, its folder and its file are closed to them'
Say (($said -match '^stop: .*FAILED 5') -and ($said -match '^config: .*FAILED 5')) 'so are stopping and changing it'
$old = (Svc).ProcessId; Stop-Process -Id $old -Force; Say (Until 15 { $n = (Svc).ProcessId; $n -and $n -ne $old }) 'ended from outside, the service comes back by itself'
Say ((Quiet $exe '--service') -eq 0) 'started by hand as a service it just ends'

"-- the window"
Click $T 600 515; Say (Until 20 { [W]::Find('Akari') -ne 0 }) '"Open Akari" opens it'; Say (Until 5 { [W]::Find($T) -eq 0 }) 'and the setup goes'; Start-Sleep 4; Shot 4-akari 'Akari'; Say (Icons 'Akari') 'and in those of its window'
$log = Get-Content "$env:LOCALAPPDATA\Akari\akari.log" -Raw; Say ($log -match 'Akari starting') 'the helper writes its log'

"-- the problem log"
# Everything in here runs as an administrator, and there Akari keeps none. So the second person, an ordinary one, has a helper and a window too.
$mine = "$env:LOCALAPPDATA\Akari\Problems"; Say (-not (Test-Path $mine)) 'an administrator''s helper keeps no log'
$pl = 'C:\g\local\Akari\Problems'; md C:\g\local, C:\g\roaming -Force | Out-Null
function Stopped { Get-CimInstance Win32_Process -Filter "Name='akari.exe'" | ? { $_.CommandLine -notmatch '--service' } | % { Stop-Process -Id $_.ProcessId -Force }; Until 5 { -not (Helper) } | Out-Null }
function Theirs($a) { "@set LOCALAPPDATA=C:\g\local`r`n@set APPDATA=C:\g\roaming`r`n@start `"`" `"$exe`" $a" | Set-Content C:\g\go.cmd -Encoding ASCII; Start-Process cmd -Credential $cred -WorkingDirectory C:\g -WindowStyle Hidden -ArgumentList '/c C:\g\go.cmd'; Start-Sleep 2 }   # Not -Wait: that waits for the helper too, which never ends.
Stopped; Theirs '--helper'; Say ((Until 15 { Helper }) -and (Until 10 { Test-Path "$pl\open.txt" })) "an ordinary person's does: $((Get-ChildItem $pl -EA 0).Name -join ', ')"
Stopped; Theirs '--helper'; Say ((Until 15 { Helper }) -and (Until 10 { (Get-Content "$pl\problems.txt" -Raw -EA 0) -match 'code 2 ' })) 'ended from outside, it knows that the next time'
Theirs ''; Say (Until 20 { [W]::Find('Akari') -ne 0 }) 'their window opens'; Start-Sleep 4; Click 'Akari' 70 299; Start-Sleep 1; Shot 7-problems 'Akari'
Set-Clipboard 'before'; Click 'Akari' 1112 51; Start-Sleep 2; Click 'Akari' 1078 321; Start-Sleep 1; $clip = Get-Clipboard -Raw; Shot 8-copied 'Akari'
Say ($clip -match 'code 2,' -and $clip -notmatch "guest2|$([regex]::Escape($env:USERNAME))") "the report reaches the clipboard, without a name: $(($clip -split "`n")[0])"

"-- an update while everything is open"
$h1 = (Helper).ProcessId; $s1 = (Svc).ProcessId; Remove-ItemProperty $run Akari; $set = "$env:APPDATA\Akari\config.json"; md (Split-Path $set) -Force | Out-Null; '{"brightness": 42}' | Set-Content $set
$c = Quiet $setup '--quiet'; Say ($c -eq 0) "it ends with 0 ($c)"
Say (Until 15 { $h = Helper; $h -and $h.ProcessId -ne $h1 -and (Svc).State -eq 'Running' -and (Svc).ProcessId -ne $s1 }) 'the helper and the service are new ones'
Say (-not (Test-Path "$pl\open.txt")) 'the old one closed in order'; Say (@(Select-String -Path "$pl\problems.txt" -Pattern 'code 2 ').Count -eq 1 -and (Get-Content "$pl\problems.txt" -Raw) -match 'code 2 .* 1x') 'an update does not count as a crash'
Say ([W]::Find('Akari') -eq 0) 'the old window closed'
Say (@(Get-ChildItem $dir).Count -eq 1) "no old file is left: $((Get-ChildItem $dir).Name -join ', ')"
Say (-not (RunLine)) 'not starting with Windows stays that way'; Say ((Get-Content $set -Raw) -match '42') 'the settings are still there'
Start-Process $exe; Say (Until 20 { [W]::Find('Akari') -ne 0 }) 'it opens after the update'

"-- the old program starts after Akari, and goes again"
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class Old { [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] struct C { public uint style; public IntPtr proc; public int a, b; public IntPtr inst, icon, cursor, back; public string menu, name; }
[DllImport("user32", CharSet = CharSet.Unicode)] static extern ushort RegisterClassW(ref C c); [DllImport("user32", CharSet = CharSet.Unicode)] static extern IntPtr CreateWindowExW(uint x, string c, string t, uint s, int l, int o, int w, int h, IntPtr p, IntPtr m, IntPtr i, IntPtr q);
[DllImport("user32")] public static extern bool DestroyWindow(IntPtr h); [DllImport("kernel32", CharSet = CharSet.Unicode)] static extern IntPtr GetModuleHandleW(string n); [DllImport("kernel32", CharSet = CharSet.Ansi)] static extern IntPtr GetProcAddress(IntPtr m, string n);
public static IntPtr Start() { var c = new C { name = "RGBLightingSystemTray", inst = GetModuleHandleW(null), proc = GetProcAddress(GetModuleHandleW("user32.dll"), "DefWindowProcW") }; RegisterClassW(ref c); return CreateWindowExW(0, c.name, "", 0, 0, 0, 0, 0, IntPtr.Zero, IntPtr.Zero, c.inst, IntPtr.Zero); } }
"@
function Said($t) { @(Select-String -Path "$env:LOCALAPPDATA\Akari\akari.log" -Pattern $t -EA 0).Count }
$n = Said 'Started \d+ device'; $w = [Old]::Start(); Say ($n -gt 0 -and $w -ne 0 -and (Until 14 { Said 'was started: leaving lights and fans to it' })) "Akari lets go of lights and fans ($n starts before)"
Start-Sleep 11; Say ((Said 'Started \d+ device') -eq $n -and (Said 'was started: leaving') -eq 1) 'and keeps away while the other one runs'
[void][Old]::DestroyWindow($w); Say (Until 14 { (Said 'Started \d+ device') -eq $n + 1 }) 'it takes them again when the other one has gone'

"-- removing it quietly, as the hub does"
md $mine -Force | Out-Null; 'x' | Set-Content "$mine\problems.txt"
$q = (Get-ItemProperty $uninst).QuietUninstallString; $q -match '^"([^"]+)" (.*)$' | Out-Null; $c = Quiet $matches[1] $matches[2]; Say ($c -eq 0) "it ends with 0 ($c)"
function Gone { -not (Test-Path $dir) -and -not (Test-Path $uninst) -and -not (Svc) -and -not (RunLine) -and -not (Test-Path $lnk) -and -not (Get-Process akari -EA 0) }
Say (Until 15 { Gone }) "folder, list, service, start, Start menu and programs are gone $(if (-not (Gone)) { "($((Test-Path $dir), (Test-Path $uninst), [bool](Svc), (RunLine), (Test-Path $lnk), (Get-Process akari -EA 0).Id -join ' '))" })"
Say (Test-Path $set) 'the settings stay'; Say (-not (Test-Path $mine)) 'the problem log does not'

"-- again, without the service, and out through the window"
$c = Quiet $setup '--quiet'; Say ($c -eq 0 -and (Until 10 { Helper }) -and -not (Svc) -and (RunLine)) "installed without PawnIO: no service ($c)"
Start-Process $exe '--uninstall'; Say (Until 20 { [W]::Find($T) -ne 0 }) 'the uninstaller opens'; Start-Sleep -m 900; Shot 5-remove $T
Click $T 48 355; Click $T 610 515; Say (Until 40 { -not (Test-Path $exe) -and -not (Test-Path $uninst) }) 'it removes Akari'; Start-Sleep 2; Shot 6-removed $T
Say (-not (Test-Path (Split-Path $set)) -and -not (Test-Path "$env:LOCALAPPDATA\Akari")) 'and the settings, as asked'
[void][W]::PostMessageW([W]::Find($T), 0x10, [IntPtr]::Zero, [IntPtr]::Zero); Say (Until 10 { Gone }) 'nothing is left behind'
$x = @(Get-WinEvent -FilterHashtable @{ LogName = 'Application'; Id = 1000, 1001, 1002 } -EA 0 | ? { $_.Message -match 'akari' }); Say (-not $x) "no crash in Windows' own log $($x | select -First 1 | % Message)"
"$script:bad bad"
