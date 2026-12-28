<#
.SYNOPSIS
    Installs Bolo for the current user. Needs no administrator rights.

.DESCRIPTION
    Puts the program into %LOCALAPPDATA%\Programs\Bolo, downloads the speech and
    language models that suit this computer, checks everything and starts Bolo.
    Running it again updates the program and keeps settings, history and models.

.EXAMPLE
    irm https://raw.githubusercontent.com/therajpoots/bolo/main/install.ps1 | iex

.EXAMPLE
    .\install.ps1 -Commercial
#>
param(
    # Only use models whose licence allows commercial work.
    [switch]$Commercial,
    # Leave out the language model: exact words only, 1.3 GB less to download.
    [switch]$NoRewriting,
    # Build this checkout with Cargo instead of downloading the release.
    [switch]$FromSource,
    [string]$Folder = (Join-Path $env:LOCALAPPDATA 'Programs\Bolo'),
    # Keep models, settings and history in a "data" folder next to the program.
    [switch]$Portable,
    [switch]$NoShortcut,
    [switch]$NoStart,
    # Remove the program. Settings, history and models stay.
    [switch]$Uninstall
)

$ErrorActionPreference = 'Stop'
# The progress bar makes downloads in Windows PowerShell many times slower.
$ProgressPreference = 'SilentlyContinue'
$release = 'https://github.com/therajpoots/bolo/releases/latest/download'
$programFiles = 'bolo.exe', 'bolo-cli.exe', 'WebView2Loader.dll', 'LICENSE', 'LICENCES.md'
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'Bolo.lnk'

function Say([string]$text) { Write-Host "`n$text" -ForegroundColor Cyan }

function Stop-Bolo {
    Get-Process -Name bolo, bolo-cli -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -and $_.Path.StartsWith($Folder, 'OrdinalIgnoreCase') } |
        ForEach-Object {
            Write-Host "Closing Bolo ($($_.Id))"
            Stop-Process -Id $_.Id -Force
            $_.WaitForExit(5000) | Out-Null
        }
}

function Remove-Bolo {
    Stop-Bolo
    foreach ($name in $programFiles) {
        Remove-Item -LiteralPath (Join-Path $Folder $name) -Force -ErrorAction SilentlyContinue
    }
    if ((Test-Path $Folder) -and -not (Get-ChildItem -LiteralPath $Folder -Force)) {
        Remove-Item -LiteralPath $Folder
    }
    Remove-Item -LiteralPath $shortcut -Force -ErrorAction SilentlyContinue
    Remove-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name Bolo -ErrorAction SilentlyContinue
    $data = if (Test-Path (Join-Path $Folder 'data')) { Join-Path $Folder 'data' } else { Join-Path $env:LOCALAPPDATA 'Bolo' }
    Write-Host "Bolo is removed. Settings, history and models are still in $data"
}

function Get-Release([string]$target) {
    $zip = Join-Path $target 'bolo-windows-x64.zip'
    Invoke-WebRequest -UseBasicParsing "$release/bolo-windows-x64.zip" -OutFile $zip
    Invoke-WebRequest -UseBasicParsing "$release/bolo-windows-x64.zip.sha256" -OutFile "$zip.sha256"
    $expected = ((Get-Content "$zip.sha256" -Raw).Trim() -split '\s+')[0]
    $actual = (Get-FileHash $zip -Algorithm SHA256).Hash
    if ($actual -ne $expected) { throw 'The download is damaged: its checksum does not match. Please run the installer again.' }
    Expand-Archive $zip -DestinationPath $target -Force
    Remove-Item $zip, "$zip.sha256"
}

function Build-Bolo([string]$target) {
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        throw 'Building needs Rust. Install it from https://rustup.rs and run this again.'
    }
    Push-Location $PSScriptRoot
    try {
        if ((rustc -vV) -match 'host: .*-gnu') { . (Join-Path $PSScriptRoot 'scripts\env.ps1') }
        cargo build --release --workspace
        if ($LASTEXITCODE -ne 0) { throw 'The build failed.' }
    } finally {
        Pop-Location
    }
    $built = Join-Path $PSScriptRoot 'target\release'
    foreach ($name in 'bolo.exe', 'bolo-cli.exe', 'WebView2Loader.dll') {
        $file = Join-Path $built $name
        if (Test-Path $file) { Copy-Item $file $target }
    }
    Copy-Item (Join-Path $PSScriptRoot 'LICENSE'), (Join-Path $PSScriptRoot 'docs\LICENCES.md') $target
}

function Install-WebView {
    $client = '{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
    $places = "HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\$client", "HKCU:\Software\Microsoft\EdgeUpdate\Clients\$client"
    if ($places | Where-Object { (Get-ItemProperty $_ -Name pv -ErrorAction SilentlyContinue).pv }) { return }
    Say 'Installing the Microsoft WebView2 runtime, which draws the window'
    $setup = Join-Path $staging 'webview2.exe'
    Invoke-WebRequest -UseBasicParsing 'https://go.microsoft.com/fwlink/p/?LinkId=2124703' -OutFile $setup
    Start-Process $setup -ArgumentList '/silent', '/install' -Wait
}

$Folder = [IO.Path]::GetFullPath($Folder)
if ($Uninstall) {
    Remove-Bolo
    return
}
if ([Environment]::OSVersion.Version.Build -lt 17763) { throw 'Bolo needs Windows 10 version 1809 or newer.' }
$processor = if ($env:PROCESSOR_ARCHITEW6432) { $env:PROCESSOR_ARCHITEW6432 } else { $env:PROCESSOR_ARCHITECTURE }
if ($processor -ne 'AMD64') { throw 'There are only engines for 64-bit Intel and AMD processors so far.' }

$staging = Join-Path ([IO.Path]::GetTempPath()) "bolo-install-$PID"
New-Item -ItemType Directory -Force $staging | Out-Null
try {
    $new = Join-Path $staging 'program'
    New-Item -ItemType Directory -Force $new | Out-Null
    if ($FromSource) {
        if (-not $PSScriptRoot) { throw '-FromSource works only in a copy of the repository.' }
        Say 'Building Bolo'
        Build-Bolo $new
    } else {
        Say 'Downloading Bolo'
        [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
        Get-Release $new
    }

    Stop-Bolo
    New-Item -ItemType Directory -Force $Folder | Out-Null
    if ($Portable) { New-Item -ItemType Directory -Force (Join-Path $Folder 'data') | Out-Null }
    try {
        Get-ChildItem $new -File -Recurse | Copy-Item -Destination $Folder -Force
    } catch [IO.IOException] {
        throw 'Bolo is still running, perhaps as administrator. Quit it with its icon in the notification area, then run this again.'
    }
    Install-WebView
} finally {
    Remove-Item $staging -Recurse -Force -ErrorAction SilentlyContinue
}

$app = Join-Path $Folder 'bolo.exe'
$cli = Join-Path $Folder 'bolo-cli.exe'

Say 'Choosing and downloading the models (once, about 2 GB)'
$options = @()
if ($Commercial) { $options += '--commercial' }
if ($NoRewriting) { $options += '--llm', 'none' }
& $cli setup @options
if ($LASTEXITCODE -ne 0) { throw 'The models could not be downloaded. Run the installer again; it continues where it stopped.' }

Say 'Checking'
& $cli doctor

if (-not $NoShortcut) {
    $link = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut)
    $link.TargetPath = $app
    $link.WorkingDirectory = $Folder
    $link.Description = 'Speak Roman Urdu or English into any app'
    $link.Save()
}

Say 'Done. Hold Right Ctrl in any app, speak, and let go.'
Write-Host "Bolo is in $Folder"
if (-not $NoStart) { Start-Process $app }
