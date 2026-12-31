# Starts the overlay, exercises tabs and hotkeys, and measures idle cost.
# CI runs the three parts at the same time, each on a machine of its own.
param(
    [Parameter(Mandatory)][string]$Exe,
    [string]$Out = "screenshots",
    [ValidateSet("all", "pages", "game", "rest")][string]$Part = "all"
)
$ErrorActionPreference = "Stop"
$Exe = (Resolve-Path $Exe).Path
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class Native {
  public struct Rect { public int Left, Top, Right, Bottom; }
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out Rect r);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out Rect r);
  [DllImport("user32.dll")] public static extern int MapWindowPoints(IntPtr from, IntPtr to, ref Rect r, int count);
  [DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint x, uint y, uint data, UIntPtr extra);
  [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
  [DllImport("user32.dll", EntryPoint="GetWindowLongPtrW")] public static extern IntPtr GetWindowLongPtr(IntPtr h, int i);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowW(string type, string title);
  [DllImport("user32.dll")] static extern int ChangeDisplaySettingsW(byte[] mode, uint flags);
  // DEVMODEW: its size, which fields count, width and height.
  public static int SetResolution(int width, int height) {
    var mode = new byte[220];
    BitConverter.GetBytes((ushort)220).CopyTo(mode, 68);
    BitConverter.GetBytes(0x180000u).CopyTo(mode, 72);
    BitConverter.GetBytes(width).CopyTo(mode, 172);
    BitConverter.GetBytes(height).CopyTo(mode, 176);
    return ChangeDisplaySettingsW(mode, 0);
  }
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int ht, uint flags);
}
"@

# Keeps the test form responsive: Windows paints a hung window white.
function Wait-Pumping([int]$Milliseconds) {
    $until = [DateTime]::Now.AddMilliseconds($Milliseconds)
    while ([DateTime]::Now -lt $until) {
        [System.Windows.Forms.Application]::DoEvents()
        Start-Sleep -Milliseconds 50
    }
}

function Send-Key([byte]$Key) {
    [Native]::keybd_event($Key, 0, 0, [UIntPtr]::Zero)
    [Native]::keybd_event($Key, 0, 2, [UIntPtr]::Zero)
    Wait-Pumping 1500
}

function Get-Left([IntPtr]$Handle) {
    $rect = New-Object Native+Rect
    [void][Native]::GetWindowRect($Handle, [ref]$rect)
    $rect.Left
}

function Get-Size([IntPtr]$Handle) {
    $rect = New-Object Native+Rect
    [void][Native]::GetWindowRect($Handle, [ref]$rect)
    "$($rect.Right - $rect.Left) x $($rect.Bottom - $rect.Top)"
}

function Save-Screen([string]$Name) {
    $area = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $image = New-Object System.Drawing.Bitmap $area.Width, $area.Height
    $graphics = [System.Drawing.Graphics]::FromImage($image)
    $graphics.CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
    $image.Save((Join-Path $Out "$Name.png"))
    $graphics.Dispose(); $image.Dispose()
}

# The overlay must stay see-through: over a dark form its background is dark.
function Assert-Transparent([string]$When) {
    [System.Windows.Forms.Application]::DoEvents()
    $image = New-Object System.Drawing.Bitmap 900, 1
    $graphics = [System.Drawing.Graphics]::FromImage($image)
    $graphics.CopyFromScreen(0, 200, 0, 0, $image.Size)
    $color = $image.GetPixel(4, 0); $behind = $image.GetPixel(899, 0)
    $graphics.Dispose(); $image.Dispose()
    "Background $When`: $color, test form: $behind"
    if ($behind.R -gt 30) { throw "The test form is not painted" }
    if ($color.R -gt 24) { throw "Window lost its transparency $When" }
}

# Position relative to the overlay's top left corner.
function Send-Click([int]$X, [int]$Y) {
    $rect = New-Object Native+Rect
    [void][Native]::GetWindowRect($process.MainWindowHandle, [ref]$rect)
    [System.Windows.Forms.Cursor]::Position = New-Object System.Drawing.Point ($rect.Left + $X), ($rect.Top + $Y)
    Start-Sleep -Milliseconds 200
    [Native]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 80
    [Native]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 300
}

function Get-Marks { [Native]::FindWindowW([NullString]::Value, "TFT Lite Overlay marks") }

[Drawing.Icon]::ExtractAssociatedIcon($Exe).ToBitmap().Save((Join-Path $Out "exe-icon.png"))

function Start-Overlay([string]$Tab) {
    $process = Start-Process $Exe -ArgumentList "--tab=$Tab" -PassThru -RedirectStandardError (Join-Path $Out "$Tab.log")
    for ($i = 0; $i -lt 40; $i++) {
        Start-Sleep -Milliseconds 250
        $process.Refresh()
        if ($process.HasExited) { throw "Overlay exited with $($process.ExitCode): $(Get-Content (Join-Path $Out "$Tab.log") -Raw)" }
        if ($process.MainWindowHandle -ne 0) { Start-Sleep 2; return $process }
    }
    throw "No window after 10 s"
}

# The first start also downloads the tier lists and icons.
$cache = Join-Path $env:APPDATA "tft-lite-overlay/sources.json"
$process = Start-Overlay "settings"
$icons = Join-Path $env:APPDATA "tft-lite-overlay/icons.json"
for ($i = 0; $i -lt 150 -and -not ((Test-Path $cache) -and (Test-Path $icons)); $i++) { Start-Sleep 1 }
"Downloads took about $i s"
Start-Sleep 1
Save-Screen "settings"
Stop-Process $process
$process.WaitForExit()
if (Test-Path $cache) {
    $synced = Get-Content $cache -Raw | ConvertFrom-Json -AsHashtable
    "Synced: TFTAcademy {0}, MetaTFT {1}, comps {2}, stats {3} / {4}" -f $synced.academy.Count, $synced.metatft.Count, $synced.comps.Count, $synced.ranked.Count, $synced.double_up.Count
    "Patch: '{0}', pro guides: {1}" -f $synced.patch, $synced.pro.Count
}
else {
    # Third-party sites may block CI, so this is not a failure of the app.
    Write-Warning "Tier lists were not downloaded"
}

if (Test-Path $icons) { "Icons: $((Get-Content $icons -Raw | ConvertFrom-Json).ids.Count)" }
else { Write-Warning "Icons were not downloaded" }

$settings = Join-Path $env:APPDATA "tft-lite-overlay/user.json"

if ($Part -in "all", "pages") {
# Pick the first key on the list for show / hide; it has to work right away.
# Tall enough for all of Options.
Set-Content $settings '{"lang":"en","opacity":1.0,"window":{"full":[20,10],"size":[530,730]}}'
$process = Start-Overlay "settings"
[System.Windows.Forms.Cursor]::Position = New-Object System.Drawing.Point 5, 760
$rect = New-Object Native+Rect
[void][Native]::GetWindowRect($process.MainWindowHandle, [ref]$rect)
# A row or column outside the drawn area would show up as a black line.
$drawn = New-Object Native+Rect
[void][Native]::GetClientRect($process.MainWindowHandle, [ref]$drawn)
[void][Native]::MapWindowPoints($process.MainWindowHandle, [IntPtr]::Zero, [ref]$drawn, 2)
$edges = "$($rect.Left) $($rect.Top) $($rect.Right) $($rect.Bottom)"
$inside = "$($drawn.Left) $($drawn.Top) $($drawn.Right) $($drawn.Bottom)"
if ($edges -ne $inside) { throw "The window is $edges, but only $inside is drawn" }
"Drawn area covers the window: $edges"
[System.Windows.Forms.Cursor]::Position = New-Object System.Drawing.Point ($rect.Left + 120), ($rect.Top + 28)
Start-Sleep -Milliseconds 300
[Native]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 40
[Native]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 60
Save-Screen "effect-1"; Save-Screen "effect-2"
Start-Sleep 1
Send-Click 478 28 # the gear: back to Options
Start-Sleep 1
Send-Click 450 639 # the scan regions, drawn on the screen
Start-Sleep 1
Save-Screen "regions"
Send-Click 465 422
Start-Sleep -Milliseconds 500
Save-Screen "keys"
Send-Click 465 450
Start-Sleep 1
$keys = (Get-Content $settings -Raw | ConvertFrom-Json).keys
"Keys after the change: $($keys | ConvertTo-Json -Compress)"
Send-Key 0x70 # F1
if ((Get-Left $process.MainWindowHandle) -gt -10000) { throw "The new key does not hide the window" }
Send-Key 0x70
if ((Get-Left $process.MainWindowHandle) -lt -10000) { throw "The new key does not show the window" }
Stop-Process $process
$process.WaitForExit()

# Arrows after a new patch: the saved data pretends to be from an older one.
if (Test-Path $cache) {
    $original = Get-Content $cache -Raw
    $old = $original | ConvertFrom-Json -AsHashtable
    $old.patch = "19.1"; $old.fetched = 0
    $shift = 0
    foreach ($id in @($old.academy.Keys)) {
        $old.academy[$id] = [Math]::Clamp($old.academy[$id] + @(-1, 0, 1)[$shift++ % 3], 1, 5)
    }
    foreach ($stat in $old.ranked) { $stat.average += @(-0.3, 0, 0.3)[$shift++ % 3] }
    $old | ConvertTo-Json -Depth 20 | Set-Content $cache
    $process = Start-Overlay "augments"
    for ($i = 0; $i -lt 40 -and (Get-Content $cache -Raw | ConvertFrom-Json -AsHashtable).fetched -eq 0; $i++) { Start-Sleep 1 }
    Start-Sleep 1
    Save-Screen "trend-augments"
    Send-Click 120 28; Start-Sleep 1
    Save-Screen "trend-comps"
    Stop-Process $process
    $process.WaitForExit()
    $after = Get-Content $cache -Raw | ConvertFrom-Json -AsHashtable
    "Compared with patch: '$($after.before.patch)', $($after.before.augments.Count) augments, $($after.before.comps[0].Count) comps"
    Set-Content $cache $original
}

# Two B.F. Swords and a unit on the start tab, drawn with real clicks.
Set-Content $settings '{"lang":"en","opacity":1.0}'
$process = Start-Overlay "now"
Save-Screen "now-empty"
"Start screen: $(Get-Size $process.MainWindowHandle)"
Send-Click 26 84; Send-Click 26 84
Send-Click 62 84
Save-Screen "now-choose"
Send-Click 70 120 # champions and items, in place
Start-Sleep 1
"Champions unfolded: $(Get-Size $process.MainWindowHandle)"
Send-Click 26 194; Send-Click 5 5
Save-Screen "now-held"
Send-Click 70 120; Start-Sleep 1
Send-Click 200 120; Start-Sleep 1
Save-Screen "now-encounters"
Send-Click 60 162; Start-Sleep 1
Save-Screen "now-encounter"
Send-Click 60 350; Start-Sleep 1
Save-Screen "now-more"
"More comps: $(Get-Size $process.MainWindowHandle)"
Stop-Process $process; $process.WaitForExit()
$process = Start-Overlay "held"
Send-Click 28 100; Send-Click 28 100; Send-Click 66 100
Send-Click 320 63
Save-Screen "encounter-list"
Send-Click 320 319
Save-Screen "held"
Stop-Process $process; $process.WaitForExit()
$process = Start-Overlay "comps"
Save-Screen "comps"
# Drag by the very top edge, above the tabs.
$before = Get-Left $process.MainWindowHandle
$rect = New-Object Native+Rect
[void][Native]::GetWindowRect($process.MainWindowHandle, [ref]$rect)
$point = New-Object System.Drawing.Point ($rect.Left + 200), ($rect.Top + 3)
[System.Windows.Forms.Cursor]::Position = $point
Start-Sleep -Milliseconds 200
[Native]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero)
for ($i = 0; $i -lt 8; $i++) {
    Start-Sleep -Milliseconds 60
    $point.X += 10
    [System.Windows.Forms.Cursor]::Position = $point
    [Native]::mouse_event(1, 0, 0, 0, [UIntPtr]::Zero)
}
[Native]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
Start-Sleep -Milliseconds 300
$moved = (Get-Left $process.MainWindowHandle) - $before
"Dragged by the top edge: $moved px"
if ($moved -lt 20) { throw "The top edge does not drag the window" }
Stop-Process $process
$process.WaitForExit()

foreach ($shot in @(
        @{ Name = "board"; Tab = "board"; Settings = '{"lang":"en","opacity":1.0}' },
        @{ Name = "board-pl"; Tab = "board"; Settings = '{"lang":"pl","mode":"double_up"}' },
        # A comp with a 7-cost champion: as a favourite it is first on the list.
        @{ Name = "board-prism"; Tab = "board"; Settings = '{"lang":"en","opacity":1.0,"favourites":["https://tftacademy.com/tierlist/comps/set-19-xayah-flex#Xayah Flex"]}' },
        # A comp with two guides.
        @{ Name = "variants"; Tab = "board"; Settings = '{"lang":"en","opacity":1.0,"favourites":["https://tftacademy.com/tierlist/comps/set-19-draven-kaisa#Draven Kai''Sa"]}' },
        @{ Name = "extras"; Tab = "extras"; Settings = '{"lang":"en","opacity":1.0}' },
        @{ Name = "extras-pl"; Tab = "extras"; Settings = '{"lang":"pl","opacity":1.0,"mode":"double_up"}' },
        @{ Name = "tempo-pl"; Tab = "tempo"; Settings = '{"lang":"pl"}' },
        @{ Name = "now-pl"; Tab = "now"; Settings = '{"lang":"pl","opacity":1.0}' })) {
    Set-Content $settings $shot.Settings
    $process = Start-Overlay $shot.Tab
    Save-Screen $shot.Name
    if ($shot.Name -eq "variants") {
        Send-Click 146 133; Send-Click 5 200; Save-Screen "variants-2"
    }
    if ($shot.Name -eq "extras") {
        Send-Click 258 60; Send-Click 5 200; Save-Screen "extras-payouts"
        Send-Click 448 92; Send-Click 5 200; Save-Screen "extras-fate"
        Send-Click 358 60; Save-Screen "extras-pool"
        Send-Click 458 60; Save-Screen "extras-eggs"
    }
    Stop-Process $process
    $process.WaitForExit()
}
Remove-Item $settings
}

if ($Part -in "all", "rest") {
# A roll-down outside the game: D starts it and rolls, a press buys.
Set-Content $settings '{"lang":"en","opacity":1.0}'
$process = Start-Overlay "practice"
Save-Screen "practice-start"
Send-Click 500 600
Send-Key 0x44
for ($i = 0; $i -lt 2; $i++) { Send-Key 0x44 }
$process.Refresh()
$before = $process.TotalProcessorTime.TotalMilliseconds
Start-Sleep 5
$process.Refresh()
"The clock of a practice: {0:N1}% of one core" -f (($process.TotalProcessorTime.TotalMilliseconds - $before) / 50)
Save-Screen "practice"
Send-Click 60 250
Save-Screen "practice-bought"
for ($i = 0; $i -lt 26; $i++) {
    [Native]::keybd_event(0x44, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 30
    [Native]::keybd_event(0x44, 0, 2, [UIntPtr]::Zero); Start-Sleep -Milliseconds 70
}
Start-Sleep 25 # the clock runs out, if the gold did not
Save-Screen "practice-result"
Stop-Process $process
$process.WaitForExit()
Remove-Item $settings
}

if ($Part -in "all", "game") {
# The usual screen of a player, if the machine has it.
"Resolution change: $([Native]::SetResolution(1920, 1080)) (0 = done)"
Start-Sleep 2
$process = Start-Overlay "augments"
# By title: MainWindowHandle may pick a helper window of the same process.
$window = [Native]::FindWindowW([NullString]::Value, "TFT Lite Overlay")
"Window by title: $window, by process: $($process.MainWindowHandle)"
try {
    Save-Screen "augments"

    $style = [int64][Native]::GetWindowLongPtr($window, -20)
    if (-not ($style -band 0x8)) { throw "Window is not topmost: style $style" }

    # Three cards with augment names, drawn where the game shows them.
    $form = New-Object System.Windows.Forms.Form
    $form.FormBorderStyle = "None"; $form.WindowState = "Maximized"
    $form.BackColor = [System.Drawing.Color]::FromArgb(24, 32, 48)
    $area = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    "Screen: $($area.Width) x $($area.Height)"
    $points = $area.Height / 768 # font sizes grow with the screen
    $slot = 0
    foreach ($name in "Latent Forge", "Branching Out", "Portable Forge") {
        $label = New-Object System.Windows.Forms.Label
        $label.Text = $name; $label.TextAlign = "MiddleCenter"
        $label.ForeColor = [System.Drawing.Color]::White
        $label.Font = New-Object System.Drawing.Font "Segoe UI", (14 * $points)
        $label.SetBounds($area.Width * (0.18 + 0.2133 * $slot), $area.Height * 0.67, $area.Width * 0.2133, 40 * $points)
        $form.Controls.Add($label); $slot++
    }
    $form.Show(); $form.Activate()
    [System.Windows.Forms.Application]::DoEvents()
    Start-Sleep 1
    [System.Windows.Forms.Application]::DoEvents()
    # Keep the overlay off the cards.
    [void][Native]::SetWindowPos($window, [IntPtr]::Zero, 0, -100, 0, 0, 0x15)
    Wait-Pumping 1000
    Assert-Transparent "at start"
    Send-Key 0x77 # F8
    if ((Get-Left $window) -gt -10000) { throw "F8 did not hide the window" }
    Send-Key 0x77
    if ((Get-Left $window) -ne 0) { throw "F8 did not bring the window back" }
    Assert-Transparent "after F8 off and on"
    [void][Native]::SetWindowPos($window, [IntPtr]::Zero, 10, 10, 0, 0, 0x15)
    Send-Key 0x78 # F9
    Wait-Pumping 2000
    Save-Screen "f9"
    # The same over another colour, which tells how see-through the grades are.
    $form.BackColor = [System.Drawing.Color]::FromArgb(24, 160, 48)
    Wait-Pumping 200
    Save-Screen "f9-other"
    if ((Get-Marks) -eq [IntPtr]::Zero) { throw "No grades on the cards" }
    $form.BackColor = [System.Drawing.Color]::FromArgb(24, 32, 48)
    # A reroll: the middle card changes, no key is pressed.
    $process.Refresh()
    $before = $process.TotalProcessorTime.TotalMilliseconds
    $form.Controls[1].Text = "Cheat Code"
    Wait-Pumping 5000
    $process.Refresh()
    "Following rerolls: {0:N1}% of one core" -f (($process.TotalProcessorTime.TotalMilliseconds - $before) / 50)
    Save-Screen "f9-reroll"
    # The overlay lies over the cards: they are read from behind it.
    [void][Native]::SetWindowPos($window, [IntPtr]::Zero, [int]($area.Width * 0.2), [int]($area.Height * 0.55), 0, 0, 0x15)
    Send-Key 0x78
    Wait-Pumping 2000
    Save-Screen "f9-covered"
    # Items on the bench: the real icons at the size the game uses.
    $version = (Get-Content $icons -Raw | ConvertFrom-Json).version.Split("+")[0]
    $form.Controls.Clear()
    $side = [int]($area.Height * 0.044); $row = 0
    foreach ($id in "Component_BFSword", "Component_GiantsBelt", "Artifact_Dawncore", "BlueBuffRadiant", "KDA19_Emblem", "Consumable_LesserChampionDuplicator") {
        $file = Join-Path $env:TEMP "$id.png"
        if (-not (Test-Path $file)) {
            Invoke-WebRequest "https://ddragon.leagueoflegends.com/cdn/$version/img/tft-item/DA_$id.png" -OutFile $file
        }
        $box = New-Object System.Windows.Forms.PictureBox
        $box.SizeMode = "StretchImage"; $box.Image = [System.Drawing.Image]::FromFile($file)
        $box.SetBounds($area.Width * 0.007, $area.Height * 0.24 + $row * $area.Height * 0.05, $side, $side)
        $form.Controls.Add($box); $row++
    }
    # A champion on the board: a green health bar with two items under it.
    $bar = New-Object System.Windows.Forms.Panel
    $bar.BackColor = [System.Drawing.Color]::FromArgb(60, 215, 70)
    $barLeft = [int]($area.Width * 0.547); $barTop = [int]($area.Height * 0.547)
    $bar.SetBounds($barLeft, $barTop, [int]($area.Height * 0.066), 5)
    $form.Controls.Add($bar)
    $side = [int]($area.Height * 0.0235); $slot = 0
    foreach ($id in "GuinsoosRageblade", "LastWhisper") {
        $file = Join-Path $env:TEMP "$id.png"
        Invoke-WebRequest "https://ddragon.leagueoflegends.com/cdn/$version/img/tft-item/DA_$id.png" -OutFile $file
        $box = New-Object System.Windows.Forms.PictureBox
        $box.SizeMode = "StretchImage"; $box.Image = [System.Drawing.Image]::FromFile($file)
        $box.SetBounds($barLeft - [int]($area.Height * 0.0095) + $slot * $side, $barTop + [int]($area.Height * 0.0095), $side, $side)
        $form.Controls.Add($box); $slot++
    }
    # The trait panel of a recorded game, plus three champions in the shop.
    # Expected on the board: Evelynn, Gragas, Lillia, Neeko, Seraphine.
    function Add-Text([string]$Text, [double]$X, [double]$Y) {
        $label = New-Object System.Windows.Forms.Label
        $label.Text = $Text; $label.AutoSize = $true
        $label.ForeColor = [System.Drawing.Color]::White
        $label.Font = New-Object System.Drawing.Font "Segoe UI", (10 * $points)
        $label.Location = New-Object System.Drawing.Point ([int]$X), ([int]$Y)
        $label.Padding = 0; $label.Margin = 0
        $form.Controls.Add($label)
    }
    $row = 0
    foreach ($name in "Rising Star", "K/DA", "Encore", "Prodigy", "Juggernaut", "Bodyguard", "Renegade") {
        $left = if ($row -lt 2) { 0.145 } else { 0.121 }
        Add-Text $name ($area.Height * $left - 4) ($area.Height * (0.24 + 0.05 * $row)); $row++
    }
    $row = 0
    foreach ($name in "Jax", "Kai'Sa", "Ezreal") { Add-Text $name ($area.Width * (0.27 + 0.12 * $row)) ($area.Height * 0.96); $row++ }
    # Level, XP and gold above the shop.
    Add-Text "Lvl. 7" ($area.Width * 0.146) ($area.Height * 0.818)
    Add-Text "6/60" ($area.Width * 0.205) ($area.Height * 0.818)
    Add-Text "50" ($area.Width * 0.490) ($area.Height * 0.818)
    # The round, at the top where the game shows it; the window stays below it.
    Add-Text "3-3" ($area.Width * 0.393) ($area.Height * 0.008)
    [void][Native]::SetWindowPos($window, [IntPtr]::Zero, 300, 50, 0, 0, 0x15)
    Wait-Pumping 6000 # following the augments ends by itself
    $process.Refresh()
    $before = $process.TotalProcessorTime.TotalMilliseconds
    Send-Key 0x79 # F10
    Wait-Pumping 2500
    $process.Refresh()
    "F10 scan: {0:N0} ms of CPU time" -f ($process.TotalProcessorTime.TotalMilliseconds - $before)
    Save-Screen "f10-items"
    "After F10: $(Get-Size $window)"
    # The first option becomes the plan; the advice follows from the scan.
    Send-Click 120 226
    Wait-Pumping 900
    Save-Screen "plan"
    "With a plan: $(Get-Size $window)"
    Send-Key 0x79
    Wait-Pumping 1500
    Save-Screen "plan-f10"
    # Later in the game: a level short of the plan, with 40 gold.
    foreach ($old in @($form.Controls | Where-Object { $_.Text -in "3-3", "Lvl. 7", "6/60", "50" })) { $form.Controls.Remove($old) }
    Add-Text "4-3" ($area.Width * 0.393) ($area.Height * 0.008)
    Add-Text "Lvl. 6" ($area.Width * 0.146) ($area.Height * 0.818)
    Add-Text "6/36" ($area.Width * 0.205) ($area.Height * 0.818)
    Add-Text "40" ($area.Width * 0.490) ($area.Height * 0.818)
    Wait-Pumping 300
    Send-Key 0x79
    Wait-Pumping 1500
    Save-Screen "plan-level"
    foreach ($old in @($form.Controls | Where-Object { $_.Text -in "Lvl. 6", "6/36", "40" })) { $form.Controls.Remove($old) }
    Add-Text "Lvl. 7" ($area.Width * 0.146) ($area.Height * 0.818)
    Add-Text "6/60" ($area.Width * 0.205) ($area.Height * 0.818)
    Add-Text "72" ($area.Width * 0.490) ($area.Height * 0.818)
    Wait-Pumping 300
    Send-Key 0x79
    Wait-Pumping 1500
    Save-Screen "plan-roll"
    # The plan on the board of the game: once more over another colour.
    if ((Get-Marks) -ne [IntPtr]::Zero) { throw "Something is drawn on the game already" }
    $process.Refresh()
    $before = $process.TotalProcessorTime.TotalMilliseconds
    Send-Key 0x7A # F11
    $process.Refresh()
    "Drawing the plan: {0:N0} ms of CPU time" -f ($process.TotalProcessorTime.TotalMilliseconds - $before)
    [void][Native]::SetWindowPos($window, [IntPtr]::Zero, [int]($area.Width * 0.775), [int]($area.Height * 0.3), 0, 0, 0x15)
    Wait-Pumping 300
    Save-Screen "marks"
    $form.BackColor = [System.Drawing.Color]::FromArgb(24, 160, 48)
    Wait-Pumping 300
    Save-Screen "marks-other"
    $form.BackColor = [System.Drawing.Color]::FromArgb(24, 32, 48)
    $marks = Get-Marks
    if ($marks -eq [IntPtr]::Zero) { throw "F11 did not draw the plan" }
    $style = [int64][Native]::GetWindowLongPtr($marks, -20)
    if (-not ($style -band 0x20)) { throw "The drawing catches clicks: style $style" }
    Send-Key 0x7A
    if ((Get-Marks) -ne [IntPtr]::Zero) { throw "F11 did not remove the plan" }
    Send-Key 0x7A
    Send-Key 0x79 # a scan must not see the drawing
    if ((Get-Marks) -ne [IntPtr]::Zero) { throw "The plan is still drawn during a scan" }
    [void][Native]::SetWindowPos($window, [IntPtr]::Zero, 300, 50, 0, 0, 0x15)
    Wait-Pumping 500
    Send-Click 280 28 # only the advice
    Wait-Pumping 900
    Save-Screen "folded"
    "Folded: $(Get-Size $window)"
    $rect = New-Object Native+Rect
    [void][Native]::GetWindowRect($window, [ref]$rect)
    if ($rect.Bottom - $rect.Top -gt 250) { throw "The window did not fold down to the advice" }
    # An augment round: the same key reads the cards.
    $form.Controls.Clear()
    $slot = 0
    foreach ($name in "Latent Forge", "Branching Out", "Cheat Code") {
        Add-Text $name ($area.Width * (0.22 + 0.2133 * $slot)) ($area.Height * 0.67); $slot++
    }
    Add-Text "3-2" ($area.Width * 0.393) ($area.Height * 0.008)
    Send-Key 0x79
    Wait-Pumping 2000
    Save-Screen "one-key"
    $form.Controls.Clear()
    Wait-Pumping 6000 # following ends by itself
    Save-Screen "after-augments"
    # Twisted Fate on the board and four Jhins in the shop.
    Add-Text "Tango" ($area.Height * 0.121 - 4) ($area.Height * 0.24)
    Add-Text "Trickshot" ($area.Height * 0.121 - 4) ($area.Height * 0.29)
    Add-Text "Lvl. 11" ($area.Width * 0.146) ($area.Height * 0.818)
    Add-Text "6/60" ($area.Width * 0.205) ($area.Height * 0.818)
    Add-Text "72" ($area.Width * 0.490) ($area.Height * 0.818)
    $row = 0
    foreach ($name in "Jhin", "Jhin", "Ashe", "Jhin", "Jhin") { Add-Text $name ($area.Width * (0.255 + 0.105 * $row)) ($area.Height * 0.96); $row++ }
    Send-Key 0x79
    Wait-Pumping 2000
    Save-Screen "hint"
    Send-Click 280 28 # the whole plan again
    Wait-Pumping 900
    Save-Screen "hint-plan"
    $form.Close()
    Send-Key 0x7A # the plan stays on show while the cost is measured
    if ((Get-Marks) -eq [IntPtr]::Zero) { throw "F11 did not draw the plan again" }

    [System.Windows.Forms.Cursor]::Position = New-Object System.Drawing.Point ($area.Width - 1), ($area.Height - 1)
    Start-Sleep 2
    $process.Refresh()
    $before = $process.TotalProcessorTime.TotalMilliseconds
    Start-Sleep 20
    $process.Refresh()
    $busy = $process.TotalProcessorTime.TotalMilliseconds - $before
    "Idle CPU: {0:N0} ms over 20 s ({1:N2}% of one core)" -f $busy, ($busy / 200)
    "Private memory: {0:N0} MB, working set: {1:N0} MB (includes Mesa's software renderer)" -f ($process.PrivateMemorySize64 / 1MB), ($process.WorkingSet64 / 1MB)
    if ($busy -gt 400) { throw "Overlay is not idle" }
    for ($i = 0; $i -lt 15 -and (Get-Marks) -ne [IntPtr]::Zero; $i++) { Start-Sleep 1 }
    if ((Get-Marks) -ne [IntPtr]::Zero) { throw "The plan does not go away by itself" }
    $art = @(Get-ChildItem (Join-Path $env:APPDATA "tft-lite-overlay/art") -Recurse -File)
    "Splash art on disk: $($art.Count) pictures, {0:N1} MB" -f (($art | Measure-Object Length -Sum).Sum / 1MB)
}
finally {
    if (-not $process.HasExited) { Stop-Process $process }
}
}

if ($Part -in "all", "rest") {
# An older version offers the latest release and replaces itself with it.
$copy = Join-Path $env:TEMP "tft-lite-old"
Remove-Item $copy -Recurse -Force -ErrorAction SilentlyContinue
Copy-Item (Split-Path $Exe) $copy -Recurse
$old = Join-Path $copy (Split-Path $Exe -Leaf)
$before = (Get-FileHash $old).Hash
$process = Start-Process $old -ArgumentList "--tab=settings", "--pretend-version=0.1.0" -PassThru
Start-Sleep 8
$process.Refresh()
Save-Screen "update"
Send-Click 470 93
for ($i = 0; $i -lt 60 -and -not $process.HasExited; $i++) { Start-Sleep 1 }
if (-not $process.HasExited) { Save-Screen "update-failed"; Stop-Process $process; throw "The update did not finish" }
Start-Sleep 4
$new = Get-Process "tft-lite-overlay" -ErrorAction SilentlyContinue
if (-not $new) { throw "The new version did not start" }
Save-Screen "updated"
"Updated to $((Get-Item $old).VersionInfo.FileVersion), leftovers: $((Get-ChildItem $copy).Name -join ', ')"
Stop-Process $new
if ((Get-FileHash $old).Hash -eq $before) { throw "The program was not replaced" }
}
