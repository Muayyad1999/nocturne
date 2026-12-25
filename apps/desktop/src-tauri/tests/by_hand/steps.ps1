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
Say "the screen $([Win]::Resize(1920, 1080))"; Start-Sleep 4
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
# As the window's own button does it.
function Minimise { [void][Win]::PostMessageW((Main-Window), 0x112, [IntPtr]0xF020, [IntPtr]::Zero); Start-Sleep 1 }
# The person clicks on something else, and the window stays where it is.
function Elsewhere { [Win]::Click(($screen.Width - 30), 300); Start-Sleep 1 }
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
    Shot "$when-centre" ($screen.Width - 464) 0 464 $screen.Height
    if (-not $centre) { return }
    Say "  ${when}: the centre says $(Everything $centre)"
    $text = Inside $centre $words
    if ($text) { Say "  ${when}: clicked its text there: $(Click-On $text)" } else { Say "  ${when}: not found in the centre" }
    Start-Sleep 4; Say "  $(State)"; Shot "$when-centre-clicked" ($screen.Width - 464) 0 464 $screen.Height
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
  if ($switch) { Say "  the switch '$($switch.Current.Name)': clicked $(Click-On $switch)" } else { Say '  no switch found: clicking where it was seen'; [Win]::Click(($screen.Width - 41), ($screen.Height - 379)) }
  Start-Sleep 2; Say "  and now $(Everything (Core 'Notification Center'))"
}
Shot 'quiet-off' ($screen.Width - 464) 0 464 $screen.Height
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

# What the button on the taskbar looks like through some seconds: R asks for
# attention, B is the window in front, g is neither.
function Our-Button {
  foreach ($top in (Tops 'Shell_TrayWnd')) { $b = Inside $top '^Nocturne - '; if ($b) { return $b } }
}
function Watch-Button([string]$when, [double]$seconds) {
  try {
    $every = 300; $count = [int]($seconds * 1000 / $every); $clock = [System.Diagnostics.Stopwatch]::StartNew()
    $button = $null
    while (-not $button -and $clock.ElapsedMilliseconds -lt 3000) { $button = Our-Button }
    if (-not $button) { Say "  button ${when}: there is none; $(State)"; return }
    Start-Sleep -Milliseconds 250
    $place = $button.Current.BoundingRectangle; $found = $clock.ElapsedMilliseconds
    $x = [int]$place.X - 4; $y = [int]$place.Y; $w = [int]$place.Width + 8; $h = [int]$place.Height
    $strip = New-Object System.Drawing.Bitmap ($w * $count), $h
    $graphics = [System.Drawing.Graphics]::FromImage($strip)
    $size = New-Object System.Drawing.Size $w, $h
    $said = ''
    for ($i = 0; $i -lt $count; $i++) {
      $graphics.CopyFromScreen($x, $y, $w * $i, 0, $size)
      $colour = 'g'
      for ($d = 5; $d -le 9; $d++) {
        $p = $strip.GetPixel($w * $i + [int]($w / 2), $h - $d)
        if ($p.R -gt 170 -and $p.G -lt 90) { $colour = 'R' } elseif ($p.B -gt 170 -and $p.R -lt 90) { $colour = 'B' }
      }
      $said += $colour
      $next = $found + ($i + 1) * $every - $clock.ElapsedMilliseconds; if ($next -gt 0) { Start-Sleep -Milliseconds $next }
    }
    Say "  button ${when}, every 0.3 s from $found ms on, for $($clock.ElapsedMilliseconds) ms: $said; $($button.Current.Name); flashes $([Flashes]::Since()); $(State)"
    $memory = New-Object System.IO.MemoryStream
    $strip.Save($memory, [System.Drawing.Imaging.ImageFormat]::Png)
    $text = [Convert]::ToBase64String($memory.ToArray())
    for ($i = 0; $i -lt $text.Length; $i += 3000) { $out.WriteLine(("SHOT {0} {1}" -f "$($when -replace '\W+','-')-strip", $text.Substring($i, [Math]::Min(3000, $text.Length - $i)))) }
  } catch { Say "  button ${when}: could not watch: $_" }
}
$raised = Get-Date
# Until an alert has its own words again.
function Gap { $left = 11.5 - ((Get-Date) - $script:raised).TotalSeconds; if ($left -gt 0) { Start-Sleep -Milliseconds ([int]($left * 1000)) } }
function Now([string]$severity) { [void][Flashes]::Since(); $script:raised = Get-Date; Raise $severity 'Device down' }
function Hide { if ((State) -match 'visible True') { Close-It } }
function Come-Front { if ((State) -notmatch 'in front is Nocturne') { Again } }
function Press-Button { $button = Our-Button; if ($button) { Say "  the taskbar button pressed: $(Click-On $button), $([int]((Get-Date) - $script:raised).TotalMilliseconds) ms after the alert" } else { Say '  no button to press' } }

function Tell([string]$severity, [string]$rule) { $script:raised = Get-Date; Raise $severity $rule }
# Whether a banner is on the screen, told by the pixels where it comes: asking
# Windows about a popup that is just closing takes twenty seconds.
$eye = New-Object System.Drawing.Bitmap 1, 1
$hand = [System.Drawing.Graphics]::FromImage($eye)
function There {
  foreach ($x in 1650, 1800) {
    $hand.CopyFromScreen($x, ($screen.Height - 75), 0, 0, $eye.Size); $p = $eye.GetPixel(0, 0)
    if ($p.R -lt 225 -or $p.G -lt 225 -or $p.B -lt 225) { return $false }
  }
  $true
}
function In-The-Centre([string]$when) {
  [void][Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime]
  $all = @([Windows.UI.Notifications.ToastNotificationManager]::History.GetHistory($id) | ForEach-Object { $_.Content.GetElementsByTagName('text').Item(2).InnerText })
  Say "  ${when}: in the notification centre: $(if ($all.Count) { $all -join ', ' } else { 'nothing' })"
}
function Clear-Centre { [void][Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime]; [Windows.UI.Notifications.ToastNotificationManager]::History.Clear($id) }
function Words {
  try {
    $popup = Core 'New notification'
    if ($popup) { @($popup.FindAll($Below, $Any) | Where-Object { $_.Current.ControlType.ProgrammaticName -match 'Text' } | ForEach-Object { $_.Current.Name }) -join ' / ' } else { 'no popup of that name' }
  } catch { "could not be read: $_" }
}
# What is on the screen for some seconds, and what it says when that changes.
# Something can be done in the middle of it.
function Watch([string]$when, [double]$seconds, [double]$at = 0, [scriptblock]$then = $null) {
  $clock = [System.Diagnostics.Stopwatch]::StartNew(); $was = $null; $said = ''; $next = [double]::MaxValue
  while ($clock.ElapsedMilliseconds -lt $seconds * 1000) {
    if ($then -and $clock.ElapsedMilliseconds -ge $at * 1000) { & $then; $then = $null }
    $now = There
    if ($now -ne $was) {
      Say ("  {0} +{1:n1} s, {2:n1} s after the alert before it: {3}" -f $when, ($clock.ElapsedMilliseconds / 1000), ((Get-Date) - $script:raised).TotalSeconds, $(if ($now) { 'a banner' } else { 'nothing on the screen' }))
      $was = $now; $said = ''; $next = $(if ($now) { $clock.ElapsedMilliseconds + 700 } else { [double]::MaxValue })
    }
    if ($now -and $clock.ElapsedMilliseconds -ge $next) {
      $words = Words
      if ($words -ne $said) { Say ("  {0} +{1:n1} s: it says {2}" -f $when, ($clock.ElapsedMilliseconds / 1000), $words); $said = $words }
      $next = $clock.ElapsedMilliseconds + 3000
    }
    Start-Sleep -Milliseconds 100
  }
  Say ("  {0}: watched for {1:n1} s; the pointer is at {2}" -f $when, ($clock.ElapsedMilliseconds / 1000), [Win]::Pointer())
}
function Work-On { [Win]::Glide(700, 500) }
function Click-The-Banner {
  $popup = Core 'New notification'; if (-not $popup) { Say '  no banner to click'; return }
  $box = $popup.Current.BoundingRectangle
  [Win]::Glide([int]($box.X + 150), [int]($box.Y + 75)); [Win]::Press()
  Say "  the banner clicked at $([Win]::Pointer()), $([int]((Get-Date) - $script:raised).TotalMilliseconds) ms after the alert"
  Start-Sleep -Milliseconds 1200; Say "  $(State)"
}
function Ready { Come-Front; Work-On; Minimise; Gap }

Say 'A. nothing clicked yet: how long does one stay'
Ready; Clear-Centre
Tell 'high' 'First'; Watch 'first' 15

Say 'B. somebody clicks one, and the pointer goes back to the work'
Ready
Tell 'high' 'Clicked'; Start-Sleep -Milliseconds 800; Click-The-Banner; Work-On
Say 'C. the next one, and a critical alert twelve seconds after it'
Ready
Tell 'high' 'After'; Watch 'after' 45 12 { Say '  a critical alert now'; Tell 'critical' 'Newest' }
Corner 'after'
Say 'D. the pointer goes over what is there, and away again'
[Win]::Glide(($screen.Width - 200), ($screen.Height - 110)); Start-Sleep -Milliseconds 700; Say "  over it: $(There)"; Work-On
Watch 'left' 25
Say 'E. another one after that'
Gap
Tell 'high' 'Later'; Watch 'later' 20

Say 'F. clicked again, and the pointer stays where it was'
Ready
Tell 'high' 'Clicked again'; Start-Sleep -Milliseconds 800; Click-The-Banner
Minimise; Gap
Tell 'high' 'Under the pointer'; Watch 'under' 15
Work-On; Watch 'under, the pointer gone' 15
Say 'G. and one after that'
Gap
Tell 'high' 'Last'; Watch 'last' 20
In-The-Centre 'at the end'

Say 'H. what could be suggested: notifications that take each other''s place and open an address when clicked'
$scheme = 'HKCU:\Software\Classes\nocturne-by-hand'
[void](New-Item "$scheme\shell\open\command" -Force)
Set-ItemProperty $scheme '(default)' 'URL:Nocturne, by hand'; Set-ItemProperty $scheme 'URL Protocol' ''
Set-ItemProperty "$scheme\shell\open\command" '(default)' "`"$installed`" --data-dir `"$Work\data`""
function Own([string]$title, [string]$body) {
  [void][Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom, ContentType = WindowsRuntime]
  [void][Windows.UI.Notifications.ToastNotification, Windows.UI.Notifications, ContentType = WindowsRuntime]
  $xml = New-Object Windows.Data.Xml.Dom.XmlDocument
  $xml.LoadXml("<toast activationType=`"protocol`" launch=`"nocturne-by-hand:show`"><visual><binding template=`"ToastGeneric`"><text>$title</text><text></text><text>$body</text></binding></visual><audio silent=`"true`"/></toast>")
  $toast = New-Object Windows.UI.Notifications.ToastNotification $xml
  $toast.Tag = 'alert'; $toast.Group = 'nocturne'; $script:raised = Get-Date
  [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($id).Show($toast)
}
Ready; Clear-Centre
Own 'High alert' 'Older'; Watch 'ours, older' 3
Own 'Critical alert' 'Newer'; Watch 'ours, newer' 12
In-The-Centre 'ours'
Ready
Own 'Critical alert' 'Ours on the screen'; Start-Sleep -Milliseconds 800; Click-The-Banner; Work-On; In-The-Centre 'after that click'
Ready
Own 'High alert' 'Ours gone by'; Watch 'ours, gone by' 9
In-Centre 'ours' 'Ours gone by'; In-The-Centre 'after that click'
Say '  and with the program ended'
Stop-Process -Id $app.Id -Force; Start-Sleep 2
Own 'High alert' 'Ours, program ended'; Watch 'ours, ended' 9
In-Centre 'ended' 'Ours, program ended'
Start-Sleep 6
$started = @(Get-Process nocturne -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $installed })
Say "  running after that: $($started.Count); $(($started | ForEach-Object { $h = [Win]::Find([uint32]$_.Id, 'Nocturne'); "window at $([Win]::Place($h)), visible $([Win]::IsWindowVisible($h)), in front $([Win]::GetForegroundWindow() -eq $h)" }) -join '; ')"
$started | Stop-Process -Force -ErrorAction SilentlyContinue
Remove-Item $scheme -Recurse -ErrorAction SilentlyContinue

Say 'what the program wrote'
Get-ChildItem "$Work\data\logs" -ErrorAction SilentlyContinue | ForEach-Object { Get-Content $_.FullName -Encoding UTF8 } | Where-Object { $_ -match 'WARN|ERROR|panick' } | Select-Object -First 40 | ForEach-Object { Say "  $_" }
Remove-Item $entry -ErrorAction SilentlyContinue
Say 'done'
