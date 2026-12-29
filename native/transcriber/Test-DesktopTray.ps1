# Run on an interactive Windows desktop, with AMP closed. This test starts
# only the supplied local build and redirects its data into a fresh profile.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$AppPath,
    [switch]$Taskbar,
    [ValidateRange(1, 100)][int]$Cycles = 1
)

$ErrorActionPreference = 'Stop'
if (!$IsWindows -or $PSVersionTable.PSVersion -lt [version]'7.4') { throw 'Use PowerShell 7.4 or later on Windows.' }
$exe = Get-Item -LiteralPath $AppPath
if ($exe.Name -ne 'Auto MIDI Player.exe' -or $exe.PSIsContainer) { throw 'Pass the extracted desktop executable.' }
# An older executable would claim the user's URL handler on launch.
if (![Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($exe.FullName)).Contains('AMP_SKIP_PROTOCOL_REGISTRATION')) {
    throw 'Rebuild the desktop package with isolated launch support.'
}
if (Get-Process -Name 'Auto MIDI Player', 'Auto MIDI Player Portable', 'auto-midi-player' -ErrorAction SilentlyContinue) {
    throw 'Close the running instance first.'
}

Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class AmpTrayProbe {
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string name, string title);
    [DllImport("user32.dll")]
    public static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")]
    public static extern bool IsIconic(IntPtr hwnd);
    [DllImport("user32.dll")]
    static extern bool PostMessageW(IntPtr hwnd, uint message, IntPtr wParam, IntPtr lParam);
    // WM_SYSCOMMAND / SC_RESTORE sent exclusively to this test's main window.
    public static bool Restore(IntPtr hwnd) => PostMessageW(hwnd, 0x112, (IntPtr)0xf120, IntPtr.Zero);
    [DllImport("user32.dll")]
    static extern int GetWindowLong(IntPtr hwnd, int index);
    // IsWindowVisible(child) also checks the parent and masks the regression.
    public static bool ChildVisible(IntPtr child) => (GetWindowLong(child, -16) & 0x10000000) != 0;
}
'@

function Wait-AmpCondition([scriptblock]$Test, [string]$ErrorMessage) {
    $timeout = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited) { throw 'The test instance exited.' }
        if (& $Test) { return }
        Start-Sleep -Milliseconds 200
    } while ($timeout.Elapsed.TotalSeconds -lt 25)
    throw $ErrorMessage
}

$homeDir = [IO.Directory]::CreateTempSubdirectory('amp-tray-').FullName
$info = [Diagnostics.ProcessStartInfo]::new($exe.FullName)
$info.WorkingDirectory = $exe.DirectoryName
$info.UseShellExecute = $false
$info.WindowStyle = 'Hidden'
foreach ($key in 'APPDATA', 'LOCALAPPDATA', 'HOME', 'USERPROFILE') { $info.Environment[$key] = $homeDir }
$info.Environment['WEBVIEW2_USER_DATA_FOLDER'] = Join-Path $homeDir 'webview'
$info.Environment['WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS'] = '--force-renderer-accessibility --disable-background-networking'
$info.Environment['AMP_SKIP_PROTOCOL_REGISTRATION'] = '1'
$info.Environment['__COMPAT_LAYER'] = 'RunAsInvoker'
$info.Environment['HTTPS_PROXY'] = $info.Environment['HTTP_PROXY'] = 'http://127.0.0.1:1'
$profileDir = [IO.Directory]::CreateDirectory((Join-Path $homeDir 'Jed556/AutoMIDIPlayer')).FullName
$settings = @{ system = @{ minimizeToTray = !$Taskbar; closeToTray = $true } } | ConvertTo-Json -Compress
[IO.File]::WriteAllText((Join-Path $profileDir 'settings.json'), $settings)
[IO.File]::WriteAllText((Join-Path $profileDir 'state.json'), '{"onboardingCompleted":true}')
$app = $null
try {
    $app = [Diagnostics.Process]::Start($info)
    $element = [System.Windows.Automation.AutomationElement]
    $scope = [System.Windows.Automation.TreeScope]::Descendants
    function Get-AmpTitleButton([string]$Name) {
        # The bootstrap window can briefly own the main handle.
        $app.Refresh()
        $current = $app.MainWindowHandle
        if ($current -eq [IntPtr]::Zero) { return }
        try {
            $root = $element::FromHandle($current)
            $root.FindAll($scope, [System.Windows.Automation.Condition]::TrueCondition) |
                Where-Object { $_.Current.Name -eq $Name -and $_.Current.IsEnabled } | Select-Object -First 1
        } catch [System.Windows.Automation.ElementNotAvailableException] { return }
    }
    Wait-AmpCondition { Get-AmpTitleButton 'Converter' } 'The main interface did not initialize.'
    $hwnd = $app.MainWindowHandle
    foreach ($action in (@('Minimize', 'Close') * $Cycles)) {
        Wait-AmpCondition { Get-AmpTitleButton $action } "No $action control."
        $child = [AmpTrayProbe]::FindWindowEx($hwnd, 0, 'WRY_WEBVIEW', $null)
        if ($child -eq [IntPtr]::Zero -or ![AmpTrayProbe]::ChildVisible($child)) { throw 'Missing visible WebView.' }
        $button = Get-AmpTitleButton $action
        $button.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
        $minimized = $Taskbar -and $action -eq 'Minimize'
        if ($minimized) {
            Wait-AmpCondition { [AmpTrayProbe]::IsIconic($hwnd) } 'Minimize did not reach the taskbar.'
        } else {
            Wait-AmpCondition { ![AmpTrayProbe]::IsWindowVisible($hwnd) } "$action did not hide to tray."
        }
        Wait-AmpCondition { ![AmpTrayProbe]::ChildVisible($child) } "$action left the WebView visible."

        if ($minimized) {
            if (![AmpTrayProbe]::Restore($hwnd)) { throw 'Could not request taskbar restore.' }
        } else {
            $restore = [Diagnostics.Process]::Start($info)
            try {
                if (!$restore.WaitForExit(20000)) { throw 'Second launch created a second instance.' }
            } finally {
                if (!$restore.HasExited) { $restore.Kill(); $restore.WaitForExit() }
                $restore.Dispose()
            }
        }
        Wait-AmpCondition {
            $app.Refresh()
            $app.MainWindowHandle -eq $hwnd -and ![AmpTrayProbe]::IsIconic($hwnd) -and [AmpTrayProbe]::ChildVisible($child)
        } "Restore after $action did not bring back the original window and WebView."
        Wait-AmpCondition { Get-AmpTitleButton 'Converter' } "Interface not accessible after $action."
        # A delayed session flush used to hide a just-restored window again.
        Start-Sleep -Milliseconds 500
        if (![AmpTrayProbe]::IsWindowVisible($hwnd) -or ![AmpTrayProbe]::ChildVisible($child)) {
            throw "$action hid the window a second time."
        }
        Write-Output "$action and restore passed."
    }
} finally {
    if ($app) {
        if (!$app.HasExited) { $app.Kill(); $app.WaitForExit() }
        $app.Dispose()
    }
    # WebView2 may still be flushing files when the app exits.
    $temporaryRoot = (Resolve-Path -LiteralPath ([IO.Path]::GetTempPath())).Path.TrimEnd('\')
    $testPath = (Resolve-Path -LiteralPath $homeDir).Path
    if ((Split-Path -Parent $testPath) -ne $temporaryRoot -or (Split-Path -Leaf $testPath) -notlike 'amp-tray-*' -or
        (Get-Item -LiteralPath $testPath -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) {
        throw 'Unexpected test directory. Skipping cleanup.'
    }
    for ($i = 0; $i -lt 12 -and [IO.Directory]::Exists($homeDir); $i++) {
        try { [IO.Directory]::Delete($testPath, $true) }
        catch [IO.IOException], [UnauthorizedAccessException] { Start-Sleep -Milliseconds 500 }
    }
    if ([IO.Directory]::Exists($homeDir)) { Write-Warning "Could not finish cleaning the test profile in $homeDir" }
}
