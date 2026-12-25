# What a person sees on Windows, written down: the tray, the taskbar button,
# notifications and flashing, with the real program driven through its page.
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
function Named([string]$class) {
  foreach ($top in (Tops $class)) {
    foreach ($one in $top.FindAll($Below, $Any)) {
      $name = $one.Current.Name
      if ($name) { "{0}|{1}|{2}" -f $one.Current.ClassName, $name.Replace("`r", ' ').Replace("`n", ' / '), $one.Current.BoundingRectangle }
    }
  }
}
function Open-Hidden {
  foreach ($top in (Tops 'Shell_TrayWnd')) {
    foreach ($one in $top.FindAll($Below, $Any)) {
      if ($one.Current.Name -match 'hidden icons|Chevron') {
        $box = $one.Current.BoundingRectangle
        [Win]::Click([int]($box.X + $box.Width / 2), [int]($box.Y + $box.Height / 2))
        Start-Sleep -Milliseconds 900
        return $true
      }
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
    if ($opened) { Corner "$when-hidden-icons"; [Win]::Escape(); Start-Sleep -Milliseconds 400 }
  } catch { Say "  signs ${when}: could not look: $_" }
}
$shell = '{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe'
function Toasts([string]$when) {
  try {
    [void][Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime]
    $history = [Windows.UI.Notifications.ToastNotificationManager]::History
    $all = @($history.GetHistory($shell))
    Say "  notifications ${when}: $($all.Count)"
    foreach ($toast in $all) { Say "    $($toast.Content.GetXml())" }
    $history.Clear($shell)
  } catch { Say "  notifications ${when}: could not look: $_" }
}
function Page([string]$expression) {
  $pages = (Invoke-WebRequest -UseBasicParsing 'http://127.0.0.1:9222/json' -TimeoutSec 5).Content | ConvertFrom-Json
  $url = @($pages | ForEach-Object { $_ } | Where-Object { $_.type -eq 'page' })[0].webSocketDebuggerUrl
  $socket = New-Object System.Net.WebSockets.ClientWebSocket
  $none = [System.Threading.CancellationToken]::None
  try {
    if (-not $socket.ConnectAsync([Uri]$url, $none).Wait(10000)) { throw 'the page took no connection' }
    $message = @{ id = 1; method = 'Runtime.evaluate'; params = @{ expression = $expression; awaitPromise = $true; returnByValue = $true } } | ConvertTo-Json -Depth 5 -Compress
    $bytes = [System.Text.Encoding]::UTF8.GetBytes($message)
    $piece = New-Object 'System.ArraySegment[byte]' (, $bytes)
    [void]$socket.SendAsync($piece, [System.Net.WebSockets.WebSocketMessageType]::Text, $true, $none).Wait(10000)
    $buffer = New-Object byte[] 262144
    $room = New-Object 'System.ArraySegment[byte]' (, $buffer)
    $text = New-Object System.Text.StringBuilder
    do {
      $part = $socket.ReceiveAsync($room, $none)
      if (-not $part.Wait(20000)) { throw 'the page did not answer' }
      [void]$text.Append([System.Text.Encoding]::UTF8.GetString($buffer, 0, $part.Result.Count))
    } until ($part.Result.EndOfMessage)
    $text.ToString()
  } finally { $socket.Dispose() }
}
function Rpc([string]$method, [string]$params) {
  $answer = Page "window.__TAURI_INTERNALS__.invoke('rpc', {method: '$method', params: $params}).then(() => 'ok', (e) => 'refused: ' + JSON.stringify(e))"
  if ($answer -notmatch '"value":"ok"') { Say "  RPC $method -> $answer" }
}
$n = 0
function Raise([string]$severity, [string]$rule) {
  $script:n++
  Rpc 'alerts.raise' "{severity: '$severity', rule: '$rule', title: 'CORE-SW1 is not answering', dedup_key: 'by-hand-$script:n'}"
}
function Main-Window { [Win]::Find([uint32]$script:app.Id, 'Nocturne') }
function State {
  $h = Main-Window
  $front = [Win]::GetForegroundWindow()
  "window at $([Win]::Place($h)), visible $([Win]::IsWindowVisible($h)), minimised $([Win]::IsIconic($h)); in front is $(if ($front -eq $h) { 'Nocturne' } else { "'$([Win]::Text($front))' ($([Win]::Class($front)))" }); the program runs: $(-not $script:app.HasExited)"
}
$launch = 0
function Launch {
  $script:launch++
  Start-Process -FilePath $Exe -ArgumentList '--data-dir', "$Work\data" -PassThru -NoNewWindow -RedirectStandardOutput "$Work\out$script:launch.txt" -RedirectStandardError "$Work\err$script:launch.txt"
}
function Again {
  $second = Launch
  if (-not $second.WaitForExit(30000)) { Say '  the second launch did not end'; $second.Kill() }
  Start-Sleep -Milliseconds 1200
}
function Start-First {
  $script:app = Launch
  for ($i = 0; $i -lt 180; $i++) { Start-Sleep -Milliseconds 500; try { if ((Page '1+1') -match '"value":2') { return $true } } catch { } }
  $false
}

$system = Get-CimInstance Win32_OperatingSystem
Say "$($system.Caption) $($system.Version); screen $screen, free $free; session $((Get-Process -Id $PID).SessionId); explorer: $(@(Get-Process explorer -ErrorAction SilentlyContinue).Count)"
Toasts 'before anything'
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--remote-debugging-port=9222'
Say '1. started'
Say "  the page answers: $(Start-First)"
Start-Sleep 2; Again
Say "  $(State)"
Shot 'started' 0 0 $screen.Width $screen.Height

Say '2. Keep running in the tray is turned on'
Rpc 'settings.set' "{section: 'general', value: {keep_running_in_tray: true}}"
Start-Sleep 2; Signs 'quiet'; Taskbar 'quiet'

Say '3. a critical alert with the window in front'
Again; Say "  $(State)"; [void][Flashes]::Since()
Raise 'critical' 'Device down'; Start-Sleep 3
Say "  flashes: $([Flashes]::Since())"; Toasts 'in front'; Taskbar 'one-in-front'; Signs 'one-in-front'

Say '4. minimised, then a critical alert'
[void][Win]::ShowWindow((Main-Window), 6); Start-Sleep 1; Say "  $(State)"; [void][Flashes]::Since()
Raise 'critical' 'Device down'; Start-Sleep 2; Corner 'away'; Start-Sleep 1
Say "  flashes in three seconds: $([Flashes]::Since())"; Toasts 'away'; Taskbar 'away'
Start-Sleep 12; Say "  flashes in the next twelve: $([Flashes]::Since())"; Taskbar 'away-later'; Signs 'two-away'

Say '5. brought forward'
Again; Say "  $(State)"; [void][Flashes]::Since(); Start-Sleep 4; Say "  flashes in four seconds: $([Flashes]::Since())"; Taskbar 'back'

Say '6. closed, which hides it, and a high alert; its notification is clicked'
[void][Win]::PostMessageW((Main-Window), 0x10, [IntPtr]::Zero, [IntPtr]::Zero); Start-Sleep 2; Say "  $(State)"
Raise 'high' 'Interface down'; Start-Sleep 2; Corner 'hidden'
try {
  $clicked = $false
  foreach ($top in $AE::RootElement.FindAll($Children, $Any)) {
    if ($top.Current.Name -match 'notification' -and -not $clicked) {
      $box = $top.Current.BoundingRectangle
      Say "  on the screen: '$($top.Current.Name)' ($($top.Current.ClassName)) at $box"
      foreach ($one in $top.FindAll($Below, $Any)) { if ($one.Current.Name) { Say "    $($one.Current.ClassName): $($one.Current.Name)" } }
      if ($box.Width -gt 0) { [Win]::Click([int]($box.X + $box.Width / 2), [int]($box.Y + $box.Height * 0.6)); $clicked = $true }
    }
  }
  Say "  clicked: $clicked"
} catch { Say "  could not click: $_" }
Start-Sleep 2; Say "  $(State)"; Taskbar 'after-click'; Corner 'after-click'
Toasts 'after the click'; Signs 'three'

Say '7. hidden and started again: a new button on the taskbar'
[void][Win]::PostMessageW((Main-Window), 0x10, [IntPtr]::Zero, [IntPtr]::Zero); Start-Sleep 2; Taskbar 'hidden'
Again; Start-Sleep 1; Say "  $(State)"; Taskbar 'returned'
[void][Win]::ShowWindow((Main-Window), 6); Start-Sleep 1; Taskbar 'returned-minimised'

Say '8. a burst of four, minimised, after the gap'
Start-Sleep 9; Toasts 'left over'; [void][Flashes]::Since()
1..4 | ForEach-Object { Raise 'high' 'Interface down' }
Start-Sleep 2; Say "  flashes: $([Flashes]::Since())"; Toasts 'first of the burst'
Start-Sleep 11; Corner 'burst'; Toasts 'end of the gap'; Signs 'seven'; Taskbar 'burst'

Say '9. a test of the screen channel, in front'
Again; Say "  $(State)"
Rpc 'notify.channels.test' "{id: 'builtin.screens'}"
Start-Sleep 2; Corner 'test'; Toasts 'test'

Say '10. everything resolved'
[void](Page "window.__TAURI_INTERNALS__.invoke('rpc', {method: 'alerts.list', params: {}}).then(async (all) => { for (const a of (all.items ?? all)) if (a.state !== 'resolved') await window.__TAURI_INTERNALS__.invoke('rpc', {method: 'alerts.resolve', params: {id: a.id}}); return 'done'; })")
Start-Sleep 3; Signs 'resolved'; Taskbar 'resolved'

Say '11. one alert, and the program is started anew'
Raise 'critical' 'Device down'; Start-Sleep 2
Stop-Process -Id $app.Id -Force; Start-Sleep 3
Say "  the page answers: $(Start-First)"; Start-Sleep 3
Say "  $(State)"; Taskbar 'anew'; Signs 'anew'

Say '12. the setting off: no icon, the dot stays on the button'
Rpc 'settings.set' "{section: 'general', value: {keep_running_in_tray: false}}"; Start-Sleep 2; Signs 'off'; Taskbar 'off'

Say 'what the program wrote'
Get-ChildItem "$Work\data\logs" -ErrorAction SilentlyContinue | ForEach-Object { Get-Content $_.FullName -Encoding UTF8 } | Where-Object { $_ -match 'WARN|ERROR|tray|panick' } | Select-Object -First 60 | ForEach-Object { Say "  $_" }
Get-ChildItem "$Work\err*.txt" -ErrorAction SilentlyContinue | ForEach-Object { Get-Content $_.FullName -Encoding UTF8 } | Where-Object { $_ -match 'panick' } | Select-Object -First 20 | ForEach-Object { Say "  $_" }
Stop-Process -Id $app.Id -Force -ErrorAction SilentlyContinue
Say 'done'
