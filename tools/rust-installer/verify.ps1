# Installs the freshly built installer on the build machine, checks what it
# left there, installs it again over the top as an update does, and removes
# it. Run by the release workflow before anything is published.
#
#   pwsh tools/rust-installer/verify.ps1 -Setup <setup.exe> -Version <version>
param(
    [Parameter(Mandatory = $true)][string]$Setup,
    [Parameter(Mandatory = $true)][string]$Version
)
$ErrorActionPreference = 'Stop'

$product = 'Better Beeper Rust'
$appId = 'com.yates.better-beeper.rust'
$dir = Join-Path $env:RUNNER_TEMP 'better-beeper-rust-install'
$exe = Join-Path $dir "$product.exe"
$uninstaller = Join-Path $dir "Uninstall $product.exe"
$startMenu = Join-Path ([Environment]::GetFolderPath('Programs')) "$product.lnk"
$desktop = Join-Path ([Environment]::GetFolderPath('DesktopDirectory')) "$product.lnk"
$key = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$appId"

function Check([bool]$ok, [string]$what) {
    if ($ok) { Write-Host "ok    $what" } else { throw "FAILED $what" }
}

# Runs a program and waits for it alone. Start-Process -Wait also waits for
# every program the first one started, and the installer starts the app.
function Run([string]$file, [string]$arguments) {
    $info = New-Object Diagnostics.ProcessStartInfo
    $info.FileName = $file
    $info.Arguments = $arguments
    $info.UseShellExecute = $false
    $process = [Diagnostics.Process]::Start($info)
    if (-not $process.WaitForExit(300000)) {
        $process.Kill()
        throw "FAILED $file $arguments did not end within five minutes"
    }
    return $process.ExitCode
}

function Install([string]$label) {
    # /D must be last and takes no quotes, also for a path with spaces.
    $code = Run $Setup "/S /D=$dir"
    Check ($code -eq 0) "${label}: the installer ended with 0 (was $code)"
}

function AppIdOf([string]$shortcut) {
    $shell = New-Object -ComObject Shell.Application
    $folder = $shell.NameSpace((Split-Path $shortcut))
    $item = $folder.ParseName((Split-Path $shortcut -Leaf))
    if ($null -eq $item) { return $null }
    return $item.ExtendedProperty('System.AppUserModel.ID')
}

Install 'first install'
Check (Test-Path $exe) 'the program is in the folder asked for'
Check (Test-Path $uninstaller) 'the uninstaller is beside it'
$info = (Get-Item $exe).VersionInfo
Check ($info.ProductName -eq $product) "the program is named $product (was '$($info.ProductName)')"

foreach ($shortcut in @($startMenu, $desktop)) {
    Check (Test-Path $shortcut) "shortcut: $shortcut"
    $target = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut).TargetPath
    Check ($target -eq $exe) "it starts the program (was '$target')"
    $id = AppIdOf $shortcut
    Check ($id -eq $appId) "it carries the app's id (was '$id')"
}

$entry = Get-ItemProperty $key
Check ($entry.DisplayName -eq $product) 'Installed apps: the name'
Check ($entry.DisplayVersion -eq $Version) "Installed apps: version $Version (was '$($entry.DisplayVersion)')"
Check ($entry.InstallLocation -eq $dir) 'Installed apps: the folder'
Check ($entry.EstimatedSize -gt 1000) "Installed apps: a size ($($entry.EstimatedSize) KB)"

# While the program's file is held, as it is while the app runs, a silent
# install waits and then gives up with 2. The updater relies on that code.
$held = [IO.File]::Open($exe, 'Open', 'Read', 'None')
try {
    $blocked = Run $Setup '/S'
} finally {
    $held.Close()
}
Check ($blocked -eq 2) "app running: the installer gave up with 2 (was $blocked)"
Check (Test-Path $exe) 'app running: the program was left as it was'

# An update: the same installer again, with no folder named. It must find
# the folder itself and leave one copy of everything. The desktop shortcut
# was deleted first, and an update must not bring it back. /RUN starts the
# app when the install is done, as the updater asks.
Remove-Item $desktop
$again = Run $Setup '/S /RUN'
Check ($again -eq 0) "update: the installer ended with 0 (was $again)"
$started = $null
foreach ($try in 1..40) {
    $started = Get-Process | Where-Object { $_.Path -eq $exe }
    if ($started) { break }
    Start-Sleep -Milliseconds 250
}
Check ($null -ne $started) 'update: /RUN started the app'
$started | Stop-Process -Force
$started | Wait-Process -Timeout 30
Check (-not (Test-Path $desktop)) 'update: the deleted desktop shortcut stayed deleted'
Check (Test-Path $exe) 'update: the program is still in the same folder'
Check (-not (Test-Path (Join-Path $env:LOCALAPPDATA "Programs\$product\$product.exe"))) 'update: no second copy in the default folder'
Check ((AppIdOf $startMenu) -eq $appId) 'update: the shortcut still carries the id'

# Removal. "_?=" keeps the uninstaller from copying itself away, so it can
# be waited for.
$gone = Run $uninstaller "/S _?=$dir"
Check ($gone -eq 0) "uninstall: ended with 0 (was $gone)"
Check (-not (Test-Path $exe)) 'uninstall: the program is gone'
Check (-not (Test-Path $startMenu)) 'uninstall: the Start menu shortcut is gone'
Check (-not (Test-Path $key)) 'uninstall: the entry in Installed apps is gone'
Write-Host 'The installer does what it should.'
