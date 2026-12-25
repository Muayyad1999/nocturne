# What a person sees on Windows, written down: the tray, the taskbar button,
# notifications and flashing. The program runs as installed: from a folder of
# its own, with the Start menu entry the installer makes.
param([string]$Exe, [string]$Work)
$ErrorActionPreference = 'Continue'
$ProgressPreference = 'SilentlyContinue'
$out = New-Object System.IO.StreamWriter("$Work\said.txt", $false, (New-Object System.Text.UTF8Encoding $false))
$out.AutoFlush = $true
$t0 = Get-Date
function Say([string]$text) { $out.WriteLine(("[{0,6:n1}] {1}" -f ((Get-Date) - $t0).TotalSeconds, $text)) }
trap { Say "TRAPPED at line $($_.InvocationInfo.ScriptLineNumber): $_"; continue }

Add-Type -AssemblyName System.Drawing, System.Windows.Forms, UIAutomationClient, UIAutomationTypes, WindowsBase
Add-Type -ReferencedAssemblies System.Windows.Forms, System.Drawing -TypeDefinition ([IO.File]::ReadAllText("$Work\win.cs"))
[void][Win]::SetProcessDPIAware()
[Flashes]::Start()

$screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$free = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
function Shot([string]$name, [int]$x, [int]$y, [int]$w, [int]$h) {
  try {
    $bitmap = New-Object System.Drawing.Bitmap $w, $h
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $graphics.CopyFromScreen($x, $y, 0, 0, $bitmap.Size)
    $memory = New-Object System.IO.MemoryStream
    $bitmap.Save($memory, [System.Drawing.Imaging.ImageFormat]::Png)
    $text = [Convert]::ToBase64String($memory.ToArray())
    for ($i = 0; $i -lt $text.Length; $i += 3000) { $out.WriteLine(("SHOT {0} {1}" -f $name, $text.Substring($i, [Math]::Min(3000, $text.Length - $i)))) }
  } catch { Say "no picture ${name}: $_" }
}
function Taskbar([string]$name) { $top = [Math]::Min($free.Height, $screen.Height - 48); Shot "$name-taskbar" 0 $top $screen.Width ($screen.Height - $top) }
function Corner([string]$name) { Shot "$name-corner" ($screen.Width - 460) ($screen.Height - 480) 460 480 }

$AE = [System.Windows.Automation.AutomationElement]
$Children = [System.Windows.Automation.TreeScope]::Children
$Below = [System.Windows.Automation.TreeScope]::Descendants
$Any = [System.Windows.Automation.Condition]::TrueCondition
function Tops([string]$class) { $AE::RootElement.FindAll($Children, (New-Object System.Windows.Automation.PropertyCondition($AE::ClassNameProperty, $class))) }
function One-Line([string]$text) { $text.Replace("`r", ' ').Replace("`n", ' / ') }
function Named([string]$class) {
  foreach ($top in (Tops $class)) {
    foreach ($one in $top.FindAll($Below, $Any)) {
      $name = $one.Current.Name
      if ($name) { "{0}|{1}|{2}" -f $one.Current.ClassName, (One-Line $name), $one.Current.BoundingRectangle }
    }
  }
}
function Click-On($element) {
  $box = $element.Current.BoundingRectangle
  if ($box.Width -gt 0 -and -not [double]::IsInfinity($box.Width)) { [Win]::Click([int]($box.X + $box.Width / 2), [int]($box.Y + $box.Height / 2)); return $true }
  $false
}
function Open-Hidden {
  foreach ($top in (Tops 'Shell_TrayWnd')) {
    foreach ($one in $top.FindAll($Below, $Any)) {
      if ($one.Current.Name -match 'hidden icons|Chevron') { $done = Click-On $one; Start-Sleep -Milliseconds 900; return $done }
    }
  }
  $false
}
function Signs([string]$when) {
  try {
    $bar = @(Named 'Shell_TrayWnd')
    $opened = Open-Hidden
    $over = @(Named 'TopLevelWindowForOverflowXamlIsland') + @(Named 'NotifyIconOverflowWindow')
    $ours = @($bar + $over | Where-Object { $_ -match 'Nocturne' })
    if ($ours.Count) { $ours | ForEach-Object { Say "  sign ${when}: $_" } } else { Say "  signs ${when}: none with our name; in the bar $($bar -join ' ## '); hidden ones $($over -join ' ## ')" }
    if ($opened) { Corner "$when-hidden-icons"; [Win]::Keys(@(0x1B)); Start-Sleep -Milliseconds 400 }
  } catch { Say "  signs ${when}: could not look: $_" }
}
$id = 'app.nocturne.desktop'
function Toasts([string]$when, [bool]$clear = $true) {
  try {
    [void][Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime]
    $history = [Windows.UI.Notifications.ToastNotificationManager]::History
    $all = @($history.GetHistory($id))
    Say "  notifications ${when}: $($all.Count)"
    foreach ($toast in $all) { Say "    $($toast.Content.GetXml())" }
    if ($clear) { $history.Clear($id) }
  } catch { Say "  notifications ${when}: could not look: $_" }
}
# The top windows whose text has the words, but not our own window or a console.
function With-Words([string]$words) {
  foreach ($top in $AE::RootElement.FindAll($Children, $Any)) {
    if ($top.Current.ClassName -notmatch 'CoreWindow|Xaml|ControlCenter') { continue }
    foreach ($one in $top.FindAll($Below, $Any)) {
      if ($one.Current.Name -match $words) { Say "    found in '$($top.Current.Name)' ($($top.Current.ClassName)): $($one.Current.ClassName) '$(One-Line $one.Current.Name)' at $($one.Current.BoundingRectangle)"; return $one }
    }
  }
}
function Tops-Now { @($AE::RootElement.FindAll($Children, $Any) | ForEach-Object { "'$($_.Current.Name)' ($($_.Current.ClassName))" }) -join '; ' }

$launch = 0
function Launch {
  $script:launch++
  Start-Process -FilePath $installed -ArgumentList '--data-dir', "$Work\data" -PassThru -NoNewWindow -RedirectStandardOutput "$Work\out$script:launch.txt" -RedirectStandardError "$Work\err$script:launch.txt"
}
function Ask([string]$method, [string]$params, [int]$seconds = 20) {
  $script:asked++
  $ask = "$script:door\do-$script:asked.json"; $done = "$script:door\done-$script:asked.json"
  [IO.File]::WriteAllText("$ask.tmp", '{"method":"' + $method + '","params":' + $params + '}')
  Move-Item "$ask.tmp" $ask
  for ($i = 0; $i -lt $seconds * 20; $i++) {
    if (Test-Path $done) { $answer = [IO.File]::ReadAllText($done); if ($answer -notmatch '^\{"ok"') { Say "  $method -> $answer" }; return $answer }
    Start-Sleep -Milliseconds 50
  }
  Say "  $method -> no answer in $seconds seconds"
}
function Start-First {
  $script:door = "$Work\door$script:launch"; $script:asked = 0
  [void](New-Item -ItemType Directory $script:door)
  $env:NOCTURNE_BY_HAND = $script:door
  $script:app = Launch
  $answer = Ask 'alerts.summary' '{}' 90
  Start-Sleep -Milliseconds 1500
  "answers $answer"
}
function Again {
  $second = Launch
  if (-not $second.WaitForExit(30000)) { Say '  the second launch did not end'; $second.Kill() }
  Start-Sleep -Milliseconds 1200
}
$n = 0
function Raise([string]$severity, [string]$rule) {
  $script:n++
  [void](Ask 'alerts.raise' ('{"severity":"' + $severity + '","rule":"' + $rule + '","title":"CORE-SW1 is not answering","dedup_key":"by-hand-' + $script:n + '"}'))
}
function Main-Window { [Win]::Find([uint32]$script:app.Id, 'Nocturne') }
function State {
  $h = Main-Window
  $front = [Win]::GetForegroundWindow()
  "window at $([Win]::Place($h)), visible $([Win]::IsWindowVisible($h)), minimised $([Win]::IsIconic($h)); in front is $(if ($front -eq $h) { 'Nocturne' } else { "'$([Win]::Text($front))' ($([Win]::Class($front)))" }); the program runs: $(-not $script:app.HasExited)"
}
function Minimise { [void][Win]::ShowWindow((Main-Window), 6); Start-Sleep 1 }
function Close-It { [void][Win]::PostMessageW((Main-Window), 0x10, [IntPtr]::Zero, [IntPtr]::Zero); Start-Sleep 2 }

$system = Get-CimInstance Win32_OperatingSystem
Say "$($system.Caption) $($system.Version); screen $screen, free $free; explorer: $(@(Get-Process explorer -ErrorAction SilentlyContinue).Count)"
Say '0. installed, as the installer would, and Do Not Disturb off'
[void](New-Item -ItemType Directory "$Work\app")
$installed = "$Work\app\nocturne.exe"
Copy-Item $Exe $installed
$entry = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Nocturne.lnk"
[Shortcut]::Make($entry, $installed, $id)
Say "  the Start menu entry is there: $(Test-Path $entry)"
[Win]::Keys(@(0x5B, 0x4E)); Start-Sleep 3
Say "  with the notification centre open: $(Tops-Now)"
Shot 'centre-before' 0 0 $screen.Width $screen.Height
try {
  $quiet = With-Words 'disturb'
  if ($quiet) {
    $toggle = $null
    if ($quiet.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$toggle)) {
      Say "  Do Not Disturb is $($toggle.Current.ToggleState)"
      if ($toggle.Current.ToggleState -eq 'On') { $toggle.Toggle(); Start-Sleep 1; Say "  and now $($toggle.Current.ToggleState)" }
    } else { Say "  no toggle: clicked $(Click-On $quiet)"; Start-Sleep 1 }
  } else { Say '  nothing there speaks of disturbing' }
} catch { Say "  Do Not Disturb could not be looked at: $_" }
Corner 'centre-after'
[Win]::Keys(@(0x1B)); Start-Sleep 1

Say '1. started'
Say "  $(Start-First)"
Say "  $(State)"
Say '2. Keep running in the tray is turned on'
[void](Ask 'settings.set' '{"section":"general","value":{"keep_running_in_tray":true}}')
Start-Sleep 2; Signs 'quiet'; Taskbar 'quiet'

Say '3. a critical alert with the window in front'
Again; Say "  $(State)"; [void][Flashes]::Since()
Raise 'critical' 'Device down'; Start-Sleep 3
Say "  flashes: $([Flashes]::Since())"; Toasts 'in front'; Taskbar 'one-in-front'; Signs 'one-in-front'

Say '4. minimised, then a critical alert'
Minimise; Say "  $(State)"; [void][Flashes]::Since()
Raise 'critical' 'Device down'; Start-Sleep 2; Corner 'away'; Taskbar 'away'; [void](With-Words 'Critical alert'); Start-Sleep 1
Say "  flashes in three seconds: $([Flashes]::Since())"; Toasts 'away'
Start-Sleep 12; Say "  flashes in the next twelve: $([Flashes]::Since())"; Taskbar 'away-later'; Signs 'two-away'

Say '5. brought forward'
Again; Say "  $(State)"; [void][Flashes]::Since(); Start-Sleep 4; Say "  flashes in four seconds: $([Flashes]::Since())"; Taskbar 'back'

Say '6. closed, which hides it, and a high alert; its notification is clicked while it is on the screen'
Close-It; Say "  $(State)"; Taskbar 'hidden'
Raise 'high' 'Interface down'; Start-Sleep 2; Corner 'hidden'
try { $toast = With-Words 'High alert'; if ($toast) { Say "  clicked: $(Click-On $toast)" } else { Say "  no notification on the screen; windows: $(Tops-Now)" } } catch { Say "  could not click: $_" }
Start-Sleep 2; Say "  $(State)"; Taskbar 'after-click'
Toasts 'after the click'; Signs 'three'

Say '7. closed again, and an alert whose notification has gone to the notification centre before it is clicked'
Close-It; Start-Sleep 9
Raise 'high' 'Fan failed'; Start-Sleep 9; Corner 'gone-by'
Toasts 'gone by' $false
[Win]::Keys(@(0x5B, 0x4E)); Start-Sleep 3; Shot 'centre' 0 0 $screen.Width $screen.Height
try { $toast = With-Words 'Fan failed|High alert'; if ($toast) { Say "  clicked: $(Click-On $toast)" } else { Say "  not found in the notification centre; windows: $(Tops-Now)" } } catch { Say "  could not click: $_" }
Start-Sleep 5; Say "  $(State)"; Shot 'centre-clicked' 0 0 $screen.Width $screen.Height
[Win]::Keys(@(0x1B)); Start-Sleep 1; Toasts 'left in the centre'

Say '8. hidden and started again: a new button on the taskbar'
Close-It; Again; Start-Sleep 1; Say "  $(State)"; Taskbar 'returned'
Minimise; Taskbar 'returned-minimised'

Say '9. a burst of four, minimised, after the gap'
Start-Sleep 9; Toasts 'left over'; [void][Flashes]::Since()
1..4 | ForEach-Object { Raise 'high' 'Interface down' }
Start-Sleep 2; Say "  flashes: $([Flashes]::Since())"; Toasts 'first of the burst'
Start-Sleep 10; Corner 'burst'; Toasts 'end of the gap'; Signs 'eight'; Taskbar 'burst'

Say '10. a test of the screen channel, in front'
Again; Say "  $(State)"
[void](Ask 'notify.channels.test' '{"id":"builtin.screens"}')
Start-Sleep 2; Corner 'test'; Toasts 'test'

Say '11. everything resolved'
$open = (Ask 'alerts.list' '{}') | ConvertFrom-Json
$list = if ($open.ok.items) { $open.ok.items } else { $open.ok }
foreach ($alert in $list) { if ($alert.state -ne 'resolved') { [void](Ask 'alerts.resolve' ('{"id":"' + $alert.id + '"}')) } }
Start-Sleep 3; Signs 'resolved'; Taskbar 'resolved'

Say '12. one alert, and the program is started anew'
Raise 'critical' 'Device down'; Start-Sleep 2
Stop-Process -Id $app.Id -Force; Start-Sleep 3
Say "  $(Start-First)"; Start-Sleep 2
Say "  $(State)"; Taskbar 'anew'; Signs 'anew'
Minimise; Taskbar 'anew-minimised'

Say '13. the setting off: no icon, the dot stays on the button'
[void](Ask 'settings.set' '{"section":"general","value":{"keep_running_in_tray":false}}'); Start-Sleep 2; Signs 'off'; Taskbar 'off'

Say 'what the program wrote'
Get-ChildItem "$Work\data\logs" -ErrorAction SilentlyContinue | ForEach-Object { Get-Content $_.FullName -Encoding UTF8 } | Where-Object { $_ -match 'WARN|ERROR|tray|started again|panick' } | Select-Object -First 80 | ForEach-Object { Say "  $_" }
Get-ChildItem "$Work\err*.txt" -ErrorAction SilentlyContinue | ForEach-Object { Get-Content $_.FullName -Encoding UTF8 } | Where-Object { $_ -match 'panick' } | Select-Object -First 20 | ForEach-Object { Say "  $_" }
Stop-Process -Id $app.Id -Force -ErrorAction SilentlyContinue
Remove-Item $entry -ErrorAction SilentlyContinue
Say 'done'
