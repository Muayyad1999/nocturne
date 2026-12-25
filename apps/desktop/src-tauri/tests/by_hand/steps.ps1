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

# One of Windows' own popups, by its title, and what is inside it.
function Core([string]$title) {
  $h = [Win]::Core($title)
  if ($h -ne [IntPtr]::Zero -and [Win]::IsWindowVisible($h)) { $AE::FromHandle($h) }
}
function Inside($window, [string]$words, [string]$kind = '') {
  if (-not $window) { return }
  foreach ($one in $window.FindAll($Below, $Any)) {
    if ($one.Current.Name -match $words -and $one.Current.ControlType.ProgrammaticName -match $kind) { return $one }
  }
}
function Everything($window) {
  if (-not $window) { return 'no such window' }
  @($window.FindAll($Below, $Any) | Where-Object { $_.Current.Name } | ForEach-Object { "$($_.Current.ControlType.ProgrammaticName -replace 'ControlType\.','') '$(One-Line $_.Current.Name)' at $($_.Current.BoundingRectangle)" }) -join ' ## '
}
function Centre {
  for ($i = 0; $i -lt 3; $i++) {
    [Win]::Keys(@(0x5B, 0x4E)); Start-Sleep 2
    $h = [Win]::GetForegroundWindow()
    if ([Win]::Class($h) -match 'CoreWindow' -and [Win]::Text($h) -match 'Notification') { return $AE::FromHandle($h) }
    Say "  the notification centre did not come: in front is '$([Win]::Text($h))' ($([Win]::Class($h)))"
  }
}
# What comes up on the screen for an alert, and a click on it.
function Banner([string]$when, [string]$words) {
  try {
    $popup = $null
    for ($i = 0; $i -lt 30 -and -not $popup; $i++) { $popup = Core 'New notification'; if (-not $popup) { Start-Sleep -Milliseconds 100 } }
    Start-Sleep -Milliseconds 700
    Shot "$when-banner" ($screen.Width - 460) ($screen.Height - 480) 460 480
    if (-not $popup) { Say "  ${when}: no banner; Windows' own windows: $([Win]::Cores())"; return }
    Say "  ${when}: the banner says $(Everything $popup)"
    $text = Inside $popup $words
    if ($text) { Say "  ${when}: clicked its text: $(Click-On $text)" }
    else { $box = $popup.Current.BoundingRectangle; [Win]::Click([int]($box.X + $box.Width / 2), [int]($box.Y + $box.Height / 2)); Say "  ${when}: clicked the middle of $box" }
  } catch { Say "  ${when}: could not click the banner: $_" }
}
function In-Centre([string]$when, [string]$words) {
  try {
    $centre = Centre
    Shot "$when-centre" 560 0 464 $screen.Height
    if (-not $centre) { return }
    Say "  ${when}: the centre says $(Everything $centre)"
    $text = Inside $centre $words
    if ($text) { Say "  ${when}: clicked its text there: $(Click-On $text)" } else { Say "  ${when}: not found in the centre" }
    Start-Sleep 4; Say "  $(State)"; Shot "$when-centre-clicked" 560 0 464 $screen.Height
    [Win]::Keys(@(0x1B)); Start-Sleep 1
  } catch { Say "  ${when}: could not click in the centre: $_" }
}

$system = Get-CimInstance Win32_OperatingSystem
Say "$($system.Caption) $($system.Version); screen $screen, free $free; explorer: $(@(Get-Process explorer -ErrorAction SilentlyContinue).Count)"
Say '0. installed, as the installer would, and Do Not Disturb off'
[void](New-Item -ItemType Directory "$Work\app")
$installed = "$Work\app\nocturne.exe"
Copy-Item $Exe $installed
$entry = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Nocturne.lnk"
[Shortcut]::Make($entry, $installed, $id)
$centre = Centre
if ($centre) {
  Say "  the centre says $(Everything $centre)"
  $switch = Inside $centre 'disturb' 'Button'
  if ($switch) { Say "  the switch '$($switch.Current.Name)': clicked $(Click-On $switch)" } else { Say '  no switch found: clicking where it was seen'; [Win]::Click(983, 389) }
  Start-Sleep 2; Say "  and now $(Everything (Core 'Notification Center'))"
}
Shot 'quiet-off' 560 0 464 $screen.Height
[Win]::Keys(@(0x1B)); Start-Sleep 1

Say '1. started, kept running in the tray, and closed, which hides it'
Say "  $(Start-First)"
[void](Ask 'settings.set' '{"section":"general","value":{"keep_running_in_tray":true}}')
# The first window takes this machine long: until it is there, nothing else
# is done on the main thread, and the tray icon is one of those things.
for ($i = 0; $i -lt 120; $i++) {
  if (@(Get-ChildItem "$Work\data\logs" -ErrorAction SilentlyContinue | ForEach-Object { Get-Content $_.FullName -Encoding UTF8 } | Where-Object { $_ -match 'tray icon is up' }).Count) { break }
  Start-Sleep -Milliseconds 500
}
Say "  the tray icon is up after $($i / 2) seconds more"; Start-Sleep 2
Say "  $(State)"
Close-It; Say "  $(State)"

Say '2. a high alert while hidden, and a click on its banner'
Raise 'high' 'Interface down'; Banner 'plugin' 'High alert'
Start-Sleep 2; Say "  $(State)"; Toasts 'after the click on the banner'; Taskbar 'after-banner'

Say '3. hidden again; the banner of the next goes by, and it is clicked in the notification centre'
Close-It; Start-Sleep 9
Raise 'high' 'Fan failed'; Start-Sleep 9
Say "  $(State)"; Toasts 'gone by' $false
In-Centre 'plugin' 'High alert|Fan failed'; Toasts 'left in the centre'

Say '4. the same two with a notification that is kept'
[void](Ask 'by_hand.keep' '{}')
if ((State) -match 'visible True') { Close-It }; Start-Sleep 9
Raise 'high' 'Interface down'; Banner 'kept' 'High alert'
Start-Sleep 2; Say "  $(State)"; Toasts 'after the click on the kept banner'
Close-It; Start-Sleep 9
Raise 'high' 'Fan failed'; Start-Sleep 9
Say "  $(State)"; Toasts 'gone by, kept' $false
In-Centre 'kept' 'High alert|Fan failed'; Toasts 'left in the centre, kept'

Say '5. the tray icon: its menu, and a click on it'
if ((State) -match 'visible True') { Close-It }
try {
  if (Open-Hidden) {
    $over = @(Tops 'TopLevelWindowForOverflowXamlIsland')
    $icon = $null; foreach ($top in $over) { if (-not $icon) { $icon = Inside $top 'Nocturne' } }
    if ($icon) {
      $box = $icon.Current.BoundingRectangle
      [Win]::ClickRight([int]($box.X + $box.Width / 2), [int]($box.Y + $box.Height / 2)); Start-Sleep 1
      Corner 'tray-menu'
      foreach ($top in (Tops '#32768')) { Say "  the menu says $(Everything $top)" }
      [Win]::Keys(@(0x1B)); Start-Sleep -Milliseconds 500
      Say "  after the menu: $(State)"
      [void](Open-Hidden)
      $icon = $null; foreach ($top in @(Tops 'TopLevelWindowForOverflowXamlIsland')) { if (-not $icon) { $icon = Inside $top 'Nocturne' } }
      if ($icon) { Say "  a click on the icon: $(Click-On $icon)"; Start-Sleep 2; Say "  $(State)" } else { Say '  the icon is not there a second time' }
    } else { Say "  no icon of ours: $(@($over | ForEach-Object { Everything $_ }) -join ' // ')" }
  }
} catch { Say "  the tray icon could not be used: $_" }

Say '6. everything resolved'
Start-Sleep 9
$open = (Ask 'alerts.list' '{"state":"open"}') | ConvertFrom-Json
foreach ($alert in $open.ok) { [void](Ask 'alerts.resolve' ('{"id":"' + $alert.id + '"}')) }
Start-Sleep 3; Signs 'resolved'; Taskbar 'resolved'
Say "  $(Ask 'alerts.summary' '{}')"

Say '7. a notification that outlives the program, clicked in the notification centre'
if ((State) -match 'visible True') { Close-It }
Raise 'critical' 'Device down'; Start-Sleep 9; Toasts 'before the end' $false
Stop-Process -Id $app.Id -Force; Start-Sleep 2
$env:NOCTURNE_BY_HAND = ''
In-Centre 'outlived' 'Critical alert|Device down'
Start-Sleep 6
$again = @(Get-Process nocturne -ErrorAction SilentlyContinue)
Say "  Nocturnes running now: $($again.Count) $(@($again | ForEach-Object { $_.Path }) -join '; ')"
$again | Stop-Process -Force -ErrorAction SilentlyContinue

Say 'what the program wrote'
Get-ChildItem "$Work\data\logs" -ErrorAction SilentlyContinue | ForEach-Object { Get-Content $_.FullName -Encoding UTF8 } | Where-Object { $_ -match 'WARN|ERROR|tray|started again|panick|by hand' } | Select-Object -First 80 | ForEach-Object { Say "  $_" }
Get-ChildItem "$Work\err*.txt" -ErrorAction SilentlyContinue | ForEach-Object { Get-Content $_.FullName -Encoding UTF8 } | Where-Object { $_ -match 'panick' } | Select-Object -First 20 | ForEach-Object { Say "  $_" }
Remove-Item $entry -ErrorAction SilentlyContinue
Say 'done'
