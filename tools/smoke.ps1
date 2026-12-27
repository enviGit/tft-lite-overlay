# Starts the overlay, exercises tabs and hotkeys, and measures idle cost.
param([Parameter(Mandatory)][string]$Exe, [string]$Out = "screenshots")
$ErrorActionPreference = "Stop"
$Exe = (Resolve-Path $Exe).Path
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class Native {
  [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
  [DllImport("user32.dll", EntryPoint="GetWindowLongPtrW")] public static extern IntPtr GetWindowLongPtr(IntPtr h, int i);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int ht, uint flags);
}
"@

function Send-Key([byte]$Key) {
    [Native]::keybd_event($Key, 0, 0, [UIntPtr]::Zero)
    [Native]::keybd_event($Key, 0, 2, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 1500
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
    $image = New-Object System.Drawing.Bitmap 1, 1
    $graphics = [System.Drawing.Graphics]::FromImage($image)
    $graphics.CopyFromScreen(4, 200, 0, 0, $image.Size)
    $color = $image.GetPixel(0, 0)
    $graphics.Dispose(); $image.Dispose()
    "Background $When`: $color"
    if ($color.R -gt 28) { throw "Window lost its transparency $When" }
}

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

# The first start also downloads the tier lists.
$cache = Join-Path $env:APPDATA "tft-lite-overlay/sources.json"
$process = Start-Overlay "settings"
for ($i = 0; $i -lt 30 -and -not (Test-Path $cache); $i++) { Start-Sleep 1 }
Start-Sleep 1
Save-Screen "settings"
Stop-Process $process
$process.WaitForExit()
if (Test-Path $cache) {
    $synced = Get-Content $cache -Raw | ConvertFrom-Json -AsHashtable
    "Synced: TFTAcademy {0}, MetaTFT {1}, comps {2}" -f $synced.academy.Count, $synced.metatft.Count, $synced.comps.Count
}
else {
    # Third-party sites may block CI, so this is not a failure of the app.
    Write-Warning "Tier lists were not downloaded"
}

foreach ($tab in "board", "tempo") {
    $process = Start-Overlay $tab
    Save-Screen $tab
    Stop-Process $process
    $process.WaitForExit()
}

$process = Start-Overlay "augments"
$window = $process.MainWindowHandle
try {
    Save-Screen "augments"

    $style = [int64][Native]::GetWindowLongPtr($window, -20)
    if (-not ($style -band 0x8)) { throw "Window is not topmost" }
    if ($style -band 0x20) { throw "Click-through is on at start" }
    Send-Key 0x77 # F8
    $style = [int64][Native]::GetWindowLongPtr($window, -20)
    if (($style -band 0x80020) -ne 0x80020) { throw "F8 did not set WS_EX_LAYERED | WS_EX_TRANSPARENT" }
    Send-Key 0x77
    if ([int64][Native]::GetWindowLongPtr($window, -20) -band 0x20) { throw "F8 did not switch click-through off" }

    # Three cards with augment names, drawn where the game shows them.
    $form = New-Object System.Windows.Forms.Form
    $form.FormBorderStyle = "None"; $form.WindowState = "Maximized"
    $form.BackColor = [System.Drawing.Color]::FromArgb(24, 32, 48)
    $area = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $slot = 0
    foreach ($name in "Latent Forge", "Branching Out", "Portable Forge") {
        $label = New-Object System.Windows.Forms.Label
        $label.Text = $name; $label.TextAlign = "MiddleCenter"
        $label.ForeColor = [System.Drawing.Color]::White
        $label.Font = New-Object System.Drawing.Font "Segoe UI", 14
        $label.SetBounds($area.Width * (0.18 + 0.2133 * $slot), $area.Height * 0.67, $area.Width * 0.2133, 40)
        $form.Controls.Add($label); $slot++
    }
    $form.Show(); $form.Activate()
    [System.Windows.Forms.Application]::DoEvents()
    Start-Sleep 1
    [System.Windows.Forms.Application]::DoEvents()
    # Keep the overlay off the cards.
    [void][Native]::SetWindowPos($window, [IntPtr]::Zero, 0, -100, 0, 0, 0x15)
    Start-Sleep 1
    Assert-Transparent "after F8 on and off"
    Send-Key 0x77
    Assert-Transparent "in click-through mode"
    Send-Key 0x77
    Send-Key 0x76 # F7
    if ([Native]::IsWindowVisible($window)) { throw "F7 did not hide the window" }
    Send-Key 0x76
    if (-not [Native]::IsWindowVisible($window)) { throw "F7 did not bring the window back" }
    Assert-Transparent "after F7 off and on"
    Send-Key 0x78 # F9
    Start-Sleep 2
    Save-Screen "f9"
    $form.Close()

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
}
finally {
    if (-not $process.HasExited) { Stop-Process $process }
}
