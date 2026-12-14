# Measures how long the Rust app and the Electron app take to show a
# window and how much memory each holds after it has settled. Run by the
# "Rust measurements" workflow on a Windows build machine.
#
# Neither app is connected to Beeper there, so both are measured on the
# connect screen. That compares the cost of each app as such. It says
# nothing about memory with many chats loaded.
#
#   pwsh tools/rust-measure.ps1 -Rust <exe> -Electron <electron.exe> -ElectronApp <repo> -Out <file.md>
param(
    [Parameter(Mandatory = $true)][string]$Rust,
    [Parameter(Mandatory = $true)][string]$Electron,
    [Parameter(Mandatory = $true)][string]$ElectronApp,
    [Parameter(Mandatory = $true)][string]$Out,
    [int]$Runs = 5,
    [int]$SettleSeconds = 20
)
$ErrorActionPreference = 'Stop'

# Every process of an app: Electron runs several from one program file.
function AppProcesses([string]$file) {
    Get-Process | Where-Object { $_.Path -eq $file }
}

function Measure-App([string]$name, [string]$file, [string]$arguments) {
    $info = New-Object Diagnostics.ProcessStartInfo
    $info.FileName = $file
    $info.Arguments = $arguments
    $info.UseShellExecute = $false
    $processName = [IO.Path]::GetFileNameWithoutExtension($file)
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $first = [Diagnostics.Process]::Start($info)
    $window = $null
    while ($clock.ElapsedMilliseconds -lt 60000) {
        # The processes are found by name. Asking every process on the
        # machine for its program file takes longer than the start that is
        # being measured.
        $shown = [Diagnostics.Process]::GetProcessesByName($processName) |
            Where-Object { $_.MainWindowHandle -ne 0 }
        if ($shown) { $window = $clock.ElapsedMilliseconds; break }
        Start-Sleep -Milliseconds 5
    }
    if ($null -eq $window) {
        AppProcesses $file | Stop-Process -Force -ErrorAction SilentlyContinue
        throw "$name showed no window within a minute"
    }
    Start-Sleep -Seconds $SettleSeconds
    $all = @(AppProcesses $file)
    if ($all.Count -eq 0) { throw "$name was gone after $SettleSeconds seconds" }
    $result = [pscustomobject]@{
        Name      = $name
        WindowMs  = $window
        Processes = $all.Count
        WorkingMb = [math]::Round((($all | Measure-Object WorkingSet64 -Sum).Sum) / 1MB, 1)
        PrivateMb = [math]::Round((($all | Measure-Object PrivateMemorySize64 -Sum).Sum) / 1MB, 1)
    }
    $all | Stop-Process -Force -ErrorAction SilentlyContinue
    foreach ($try in 1..100) {
        if (-not (AppProcesses $file)) { break }
        Start-Sleep -Milliseconds 100
    }
    Start-Sleep -Seconds 2
    return $result
}

function Median($values) {
    $sorted = @($values | Sort-Object)
    return $sorted[[int][math]::Floor(($sorted.Count - 1) / 2)]
}

$apps = @(
    @{ Name = 'Rust'; File = (Resolve-Path $Rust).Path; Arguments = '' },
    @{ Name = 'Electron'; File = (Resolve-Path $Electron).Path; Arguments = "`"$((Resolve-Path $ElectronApp).Path)`"" }
)
$lines = @(
    '# Start-up time and memory, Rust and Electron',
    '',
    "Measured on a GitHub Windows build machine, $Runs runs each, on the connect screen (no Beeper there).",
    "Window: milliseconds from starting the program until it has a main window. Memory: all of the app's processes, $SettleSeconds seconds after the window. Working set counts shared pages once per process, so it overstates Electron somewhat; private bytes do not.",
    '',
    '| App | Run | Window (ms) | Processes | Working set (MB) | Private bytes (MB) |',
    '|---|---|---|---|---|---|'
)
$medians = @()
foreach ($app in $apps) {
    # One run that is not counted, so that neither app pays for a cold disk.
    Measure-App $app.Name $app.File $app.Arguments | Out-Null
    $results = @()
    foreach ($run in 1..$Runs) {
        $r = Measure-App $app.Name $app.File $app.Arguments
        $results += $r
        $lines += "| $($r.Name) | $run | $($r.WindowMs) | $($r.Processes) | $($r.WorkingMb) | $($r.PrivateMb) |"
        Write-Host "$($r.Name) run ${run}: window $($r.WindowMs) ms, $($r.Processes) processes, working $($r.WorkingMb) MB, private $($r.PrivateMb) MB"
    }
    $medians += [pscustomobject]@{
        Name      = $app.Name
        WindowMs  = Median ($results | ForEach-Object WindowMs)
        Processes = Median ($results | ForEach-Object Processes)
        WorkingMb = Median ($results | ForEach-Object WorkingMb)
        PrivateMb = Median ($results | ForEach-Object PrivateMb)
    }
}
$lines += ''
$lines += '| App | Median window (ms) | Processes | Median working set (MB) | Median private bytes (MB) |'
$lines += '|---|---|---|---|---|'
foreach ($m in $medians) {
    $lines += "| $($m.Name) | $($m.WindowMs) | $($m.Processes) | $($m.WorkingMb) | $($m.PrivateMb) |"
}
# Where the Rust app's start goes: the app writes the milliseconds at
# each step when BB_STARTUP_LOG names a file.
$lines += ''
$lines += '## Steps of the start of the Rust app (ms since the process began its work)'
$lines += ''
$log = Join-Path ([IO.Path]::GetTempPath()) 'bb-startup.txt'
foreach ($run in 1..3) {
    Remove-Item $log -ErrorAction SilentlyContinue
    $env:BB_STARTUP_LOG = $log
    Measure-App 'Rust' $apps[0].File '' | Out-Null
    Remove-Item Env:BB_STARTUP_LOG
    $steps = (Get-Content $log | ForEach-Object { $p = $_ -split "`t"; "$($p[1]) $($p[0])" }) -join ', '
    $lines += "- Run ${run}: $steps"
}
$lines | Set-Content -Path $Out -Encoding utf8
$lines | ForEach-Object { Write-Host $_ }
