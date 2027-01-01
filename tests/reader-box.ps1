# Real keys in a real front window, heard the way a screen reader hears them: Tab goes around every page several times and may never be
# lost. Only in the throwaway Windows, as it takes the keyboard. reader.py has the details; its hidden desktop has no front window.
#   python Security/fast/box.py 灯り/tests/reader-box.ps1 Akari-Setup.exe mock_service.exe        last line: "0 bad"
if ($env:USERNAME -ne 'WDAGUtilityAccount') { 'only in the throwaway Windows'; exit 1 }
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Windows.Forms, System.Drawing
Add-Type 'using System; using System.Runtime.InteropServices; public static class W { [DllImport("user32")] public static extern bool SetForegroundWindow(IntPtr h); [DllImport("user32")] public static extern IntPtr GetForegroundWindow(); [DllImport("user32")] public static extern bool SetProcessDPIAware(); }'
[void][W]::SetProcessDPIAware(); $script:bad = 0
function Say($ok, $s) { if ($ok) { "ok   $s" } else { "BAD  $s"; $script:bad++ } }
function Until($s, $f) { $w = [Diagnostics.Stopwatch]::StartNew(); while ($w.Elapsed.TotalSeconds -lt $s) { if (& $f) { return $true }; Start-Sleep -m 50 }; $false }
function Shot($n) { $b = New-Object Drawing.Bitmap 1920, 1080; $g = [Drawing.Graphics]::FromImage($b); $g.CopyFromScreen(0, 0, 0, 0, $b.Size); $b.Save("C:\out\reader-$n.png"); $g.Dispose(); $b.Dispose() }
md C:\akari -Force | Out-Null; Copy-Item C:\mine\Akari-Setup.exe C:\akari\akari.exe; Copy-Item C:\mine\mock_service.exe C:\akari
$env:AKARI_PIPE = '\\.\pipe\akari-box'; md "$env:APPDATA\Akari" -Force | Out-Null; '{"theme":"dark","page":0,"daily":false}' | Set-Content "$env:APPDATA\Akari\ui.json"
$m = Start-Process C:\akari\mock_service.exe -PassThru -WindowStyle Hidden; Start-Sleep 1; $p = Start-Process C:\akari\akari.exe -PassThru
Say (Until 20 { $p.Refresh(); $p.MainWindowHandle -ne 0 }) 'the window opens'; Start-Sleep 2; $p.Refresh(); $h = $p.MainWindowHandle; [void][W]::SetForegroundWindow($h); Start-Sleep 1
$A = [Windows.Automation.AutomationElement]
function Where-It { try { $e = $A::FocusedElement; if ($e -and [W]::GetForegroundWindow() -eq $h -and $e.Current.Name -and "$($e.Current.ControlType.ProgrammaticName)" -notmatch 'Window|Pane') { "$($e.Current.ControlType.ProgrammaticName -replace '^ControlType\.'): $($e.Current.Name)" } } catch { "threw $_" } }
function Keys($k) { [Windows.Forms.SendKeys]::SendWait($k) }
Keys '{TAB}'; Start-Sleep -m 500; $e = $A::FocusedElement; "     first: $(Where-It) / $($e.Current.Name) / front $([W]::GetForegroundWindow()), ours $h"
foreach ($page in 'Lighting', 'Fans', 'Sensors', 'Devices', 'Settings', 'Problems') {
  $i = [array]::IndexOf(@('Lighting', 'Fans', 'Sensors', 'Devices', 'Settings', 'Problems'), $page)
  $null = for ($n = 0; $n -lt 40 -and (Where-It) -notlike 'TabItem*'; $n++) { Keys '{TAB}'; Start-Sleep -m 60 }
  Keys '{HOME}'; for ($n = 0; $n -lt $i; $n++) { Keys '{DOWN}' }; Keys ' '
  Say (Until 3 { (Where-It) -eq "TabItem: $page" }) "$page is opened with the keyboard alone"
  $way = @(); $lost = 0; $slow = 0; $w = [Diagnostics.Stopwatch]::StartNew()
  for ($n = 0; $n -lt 45 -and $w.Elapsed.TotalSeconds -lt 12; $n++) {
    $before = $script:at; Keys '{TAB}'; $t = [Diagnostics.Stopwatch]::StartNew(); $ok = Until 2 { $script:at = Where-It; $script:at -and $script:at -ne $before }
    if (-not $ok -and -not $script:at) { $lost++ }; $slow = [Math]::Max($slow, $t.ElapsedMilliseconds); $way += $script:at }
  Say ($lost -eq 0) "${page}: $n steps, $(($way | Select-Object -Unique | Sort-Object -Unique).Count) stops, lost $lost times, heard after at most $slow ms"
  Shot $page; "       $(($way | Select-Object -Unique) -join ' | ')"; if ($bad -gt 3) { break }
}
# Ctrl can't be told to a window that isn't in front, so the curve's temperature is tried here.
$null = for ($n = 0; $n -lt 40 -and (Where-It) -notlike 'TabItem*'; $n++) { Keys '{TAB}'; Start-Sleep -m 60 }
Keys '{HOME}'; Keys '{DOWN}'; Keys ' '; Start-Sleep -m 600; $null = for ($n = 0; $n -lt 9 -and (Where-It) -notlike 'Slider*°C'; $n++) { Keys '{TAB}'; Start-Sleep -m 300 }
Keys '{RIGHT}'; Start-Sleep -m 400; $was = Where-It; Keys '^{RIGHT}'; Say (Until 3 { $script:now = Where-It; $now -and $now -ne $was }) "Ctrl and an arrow make a point warmer: $was, then $now"
Say ($was -match '(\d+) °C' -and ($t = [int]$Matches[1]) -and $now -match '(\d+) °C' -and [int]$Matches[1] -eq $t + 1) 'by one degree'; Shot 'curve'
Stop-Process -Id $p.Id, $m.Id -Force; "$script:bad bad"
