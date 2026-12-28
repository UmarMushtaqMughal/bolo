<#
.SYNOPSIS
    Installs Bolo for the current user. Needs no administrator rights.

.DESCRIPTION
    Puts the program into %LOCALAPPDATA%\Programs\Bolo and starts it. Bolo then
    asks which models to download. Running this again updates the program and keeps
    settings, history and models.

    With -Msix, Bolo becomes a Windows package instead. Windows then asks an
    administrator once whether to trust the certificate of its publisher.

.EXAMPLE
    irm https://raw.githubusercontent.com/therajpoots/bolo/main/install.ps1 | iex

.EXAMPLE
    & ([scriptblock]::Create((irm https://raw.githubusercontent.com/therajpoots/bolo/main/install.ps1))) -Msix

.EXAMPLE
    .\install.ps1 -Commercial
#>
param(
    # Install the Windows package.
    [switch]$Msix,
    # With -Msix: take over settings, history and models from this data folder.
    # Without it, those of the other kind of installation are used.
    [string]$TakeOver,
    # Download the models that suit this computer right away instead of asking.
    [switch]$Suggested,
    # The same, but only models whose licence allows commercial work.
    [switch]$Commercial,
    # The same without a language model: exact words only, 1.3 GB less.
    [switch]$NoRewriting,
    # Build this checkout with Cargo instead of downloading the release.
    [switch]$FromSource,
    [string]$Folder = (Join-Path $env:LOCALAPPDATA 'Programs\Bolo'),
    # Keep models, settings and history in a "data" folder next to the program.
    [switch]$Portable,
    # No entry in the Start menu, through which Windows Search finds Bolo. Bolo
    # then does not make one either.
    [switch]$NoShortcut,
    [switch]$NoStart,
    # Remove the program. Settings, history and models stay, except those of the
    # Windows package.
    [switch]$Uninstall
)

$ErrorActionPreference = 'Stop'
# The progress bar makes downloads in Windows PowerShell many times slower.
$ProgressPreference = 'SilentlyContinue'
$release = 'https://github.com/therajpoots/bolo/releases/latest/download'
$programFiles = 'bolo.exe', 'bolo-cli.exe', 'WebView2Loader.dll', 'LICENSE', 'LICENCES.md'
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'Bolo.lnk'
$packageName = 'therajpoots.Bolo'
# Bolo looks here for NoShortcut.
$settings = 'HKCU:\Software\Bolo'
# Of the certificate in packaging\Bolo.cer. No other one is ever trusted.
$publisher = '1FE9D028BC49242F321C7616C9EB1250738D6C6D'

function Say([string]$text) { Write-Host "`n$text" -ForegroundColor Cyan }

function Get-File([string]$name) {
    $file = Join-Path $staging $name
    Invoke-WebRequest -UseBasicParsing "$release/$name" -OutFile $file
    $file
}

function Stop-Bolo {
    Get-Process -Name bolo, bolo-cli -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -and $_.Path.StartsWith($Folder, 'OrdinalIgnoreCase') } |
        ForEach-Object {
            Write-Host "Closing Bolo ($($_.Id))"
            Stop-Process -Id $_.Id -Force
            $_.WaitForExit(5000) | Out-Null
        }
}

function Remove-Files {
    Stop-Bolo
    foreach ($name in $programFiles) {
        Remove-Item -LiteralPath (Join-Path $Folder $name) -Force -ErrorAction SilentlyContinue
    }
    if ((Test-Path $Folder) -and -not (Get-ChildItem -LiteralPath $Folder -Force)) {
        Remove-Item -LiteralPath $Folder
    }
    Remove-Item -LiteralPath $shortcut -Force -ErrorAction SilentlyContinue
    Remove-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name Bolo -ErrorAction SilentlyContinue
    Remove-Item $settings -Recurse -ErrorAction SilentlyContinue
}

function Get-DataFolder {
    $portable = Join-Path $Folder 'data'
    if (Test-Path $portable) { $portable } else { Join-Path $env:LOCALAPPDATA 'Bolo' }
}

function Import-Packages {
    # PowerShell 7 borrows these commands from Windows PowerShell.
    if ($PSVersionTable.PSEdition -eq 'Core') { Import-Module Appx -UseWindowsPowerShell -WarningAction SilentlyContinue }
}

function Get-Release([string]$target) {
    $zip = Get-File 'bolo-windows-x64.zip'
    $checksum = Get-File 'bolo-windows-x64.zip.sha256'
    $expected = ((Get-Content $checksum -Raw).Trim() -split '\s+')[0]
    $actual = (Get-FileHash $zip -Algorithm SHA256).Hash
    if ($actual -ne $expected) { throw 'The download is damaged: its checksum does not match. Please run the installer again.' }
    Expand-Archive $zip -DestinationPath $target -Force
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

# Puts the program files into $Folder.
function Install-Files {
    $new = Join-Path $staging 'program'
    New-Item -ItemType Directory -Force $new | Out-Null
    if ($FromSource) {
        if (-not $PSScriptRoot) { throw '-FromSource works only in a copy of the repository.' }
        Say 'Building Bolo'
        Build-Bolo $new
    } else {
        Say 'Downloading Bolo'
        Get-Release $new
    }
    Stop-Bolo
    New-Item -ItemType Directory -Force $Folder | Out-Null
    if ($Portable) { New-Item -ItemType Directory -Force (Join-Path $Folder 'data') | Out-Null }
    try {
        Get-ChildItem $new -File -Recurse | Copy-Item -Destination $Folder -Force
    } catch [IO.IOException] {
        throw 'Bolo is still running, perhaps as administrator. Quit it with its icon next to the clock, then run this again.'
    }
}

function Approve-Publisher([string]$certificate) {
    $known = { Get-ChildItem Cert:\LocalMachine\TrustedPeople | Where-Object Thumbprint -eq $publisher }
    if (& $known) { return }
    Say 'Windows now asks an administrator whether to trust the publisher of Bolo'
    try {
        Start-Process certutil.exe -ArgumentList '-addstore', 'TrustedPeople', "`"$certificate`"" -Verb RunAs -WindowStyle Hidden -Wait
    } catch {
        Write-Host $_.Exception.Message
    }
    if (-not (& $known)) { throw 'Without that, Windows does not install the package. Nothing was changed. Without -Msix, no administrator is needed.' }
}

# Settings, history and models, so that nothing has to be downloaded again.
function Copy-Data([string]$from, [string]$to) {
    Say "Taking over settings, history and models from $from"
    foreach ($kind in 'models', 'engines') {
        Get-ChildItem (Join-Path $from $kind) -File -Recurse -ErrorAction SilentlyContinue | ForEach-Object {
            $target = Join-Path $to $_.FullName.Substring($from.Length + 1)
            New-Item -ItemType Directory -Force (Split-Path $target) | Out-Null
            try {
                # Takes no space, but works only on the same drive.
                New-Item -ItemType HardLink -Path $target -Value $_.FullName -ErrorAction Stop | Out-Null
            } catch {
                Copy-Item -LiteralPath $_.FullName -Destination $target
            }
        }
    }
    Get-ChildItem $from | Where-Object Name -match '^(config\.json|memory\.json|history\.db.*|recordings|exports)$' |
        Copy-Item -Destination $to -Recurse
}

function Install-Msix {
    Say 'Downloading Bolo'
    $package = Get-File 'bolo-windows-x64.msix'
    $certificate = Get-File 'Bolo.cer'
    foreach ($signer in (Get-AuthenticodeSignature $package).SignerCertificate, (New-Object Security.Cryptography.X509Certificates.X509Certificate2 $certificate)) {
        if ($signer.Thumbprint -ne $publisher) { throw 'The package was not signed by the publisher of Bolo. Nothing was installed.' }
    }
    Approve-Publisher $certificate
    Say 'Installing'
    Import-Packages
    Add-AppxPackage $package -ForceTargetApplicationShutdown
    $family = (Get-AppxPackage $packageName).PackageFamilyName
    $data = Join-Path $env:LOCALAPPDATA "Packages\$family\LocalState"
    $before = if ($TakeOver) { $TakeOver } else { Get-DataFolder }
    $before = [IO.Path]::GetFullPath($before).TrimEnd('\')
    if ((Test-Path (Join-Path $before 'models')) -and -not (Test-Path (Join-Path $data 'models'))) {
        Stop-Bolo
        Copy-Data $before $data
    }
    if (Test-Path (Join-Path $Folder 'bolo.exe')) {
        Remove-Files
        Write-Host "The package takes the place of the version in $Folder. The old data is still in $before"
    }
}

$Folder = [IO.Path]::GetFullPath($Folder)
if ($Uninstall) {
    if (Test-Path (Join-Path $Folder 'bolo.exe')) {
        $data = Get-DataFolder
        Remove-Files
        Write-Host "Bolo is removed. Settings, history and models are still in $data"
    }
    Import-Packages
    $package = Get-AppxPackage $packageName
    if ($package) {
        $package | Remove-AppxPackage
        Write-Host 'The Windows package of Bolo is removed, with its settings, history and models.'
    }
    return
}
if ([Environment]::OSVersion.Version.Build -lt 17763) { throw 'Bolo needs Windows 10 version 1809 or newer.' }
$processor = if ($env:PROCESSOR_ARCHITEW6432) { $env:PROCESSOR_ARCHITEW6432 } else { $env:PROCESSOR_ARCHITECTURE }
if ($processor -ne 'AMD64') { throw 'There are only engines for 64-bit Intel and AMD processors so far.' }
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$staging = Join-Path ([IO.Path]::GetTempPath()) "bolo-install-$PID"
New-Item -ItemType Directory -Force $staging | Out-Null
try {
    if ($Msix) {
        Install-Msix
        $family = (Get-AppxPackage $packageName).PackageFamilyName
        $app = "shell:AppsFolder\$family!Bolo"
        $cli = Join-Path $env:LOCALAPPDATA "Microsoft\WindowsApps\$family\bolo-cli.exe"
    } else {
        Install-Files
        $app = Join-Path $Folder 'bolo.exe'
        $cli = Join-Path $Folder 'bolo-cli.exe'
    }
    Install-WebView
} finally {
    Remove-Item $staging -Recurse -Force -ErrorAction SilentlyContinue
}

if ($Suggested -or $Commercial -or $NoRewriting) {
    Say 'Downloading the models that suit this computer (once, about 2 GB)'
    $options = @()
    if ($Commercial) { $options += '--commercial' }
    if ($NoRewriting) { $options += '--llm', 'none' }
    & $cli setup @options
    if ($LASTEXITCODE -ne 0) { throw 'The models could not be downloaded. Run the installer again; it continues where it stopped.' }
    Say 'Checking'
    & $cli doctor
}

# Windows gives the package its entry in the Start menu. The files get a shortcut,
# which Bolo keeps in order whenever it starts: it adds its application ID, and
# makes the shortcut again if it is gone.
if ($NoShortcut -and -not $Msix) {
    Remove-Item -LiteralPath $shortcut -Force -ErrorAction SilentlyContinue
    if (-not (Test-Path $settings)) { New-Item $settings | Out-Null }
    Set-ItemProperty $settings NoShortcut 1 -Type DWord
} elseif (-not $Msix) {
    Remove-ItemProperty $settings -Name NoShortcut -ErrorAction SilentlyContinue
    $link = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut)
    $link.TargetPath = $app
    $link.WorkingDirectory = $Folder
    $link.Description = 'Speak Roman Urdu or English into any app'
    $link.Save()
}

Say 'Done. Choose your models in Bolo if it asks. Then hold Right Ctrl in any app, speak, and let go.'
if (-not $NoStart) { Start-Process $app }
