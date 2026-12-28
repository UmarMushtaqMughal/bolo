<#
.SYNOPSIS
    Installs the MSIX package, looks whether it works, and removes it again.

.DESCRIPTION
    For a computer that nobody uses, such as the one that builds releases. Needs
    administrator rights to trust the certificate for the time of the test.
#>
param(
    [Parameter(Mandatory)][string]$Package,
    [Parameter(Mandatory)][string]$Certificate
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$name = 'therajpoots.Bolo'
if ($PSVersionTable.PSEdition -eq 'Core') { Import-Module Appx -UseWindowsPowerShell -WarningAction SilentlyContinue }

function Assert([string]$what, [scriptblock]$condition) {
    if (-not (& $condition)) { throw "Failed: $what" }
    Write-Host "ok  $what"
}

if (Get-AppxPackage $name) { throw 'Bolo is installed on this computer. This test would remove it.' }
$trusted = Import-Certificate -FilePath $Certificate -CertStoreLocation Cert:\LocalMachine\TrustedPeople
try {
    Add-AppxPackage (Resolve-Path $Package).Path
    $installed = Get-AppxPackage $name
    $family = $installed.PackageFamilyName
    Write-Host "$($installed.PackageFullName), signed: $($installed.SignatureKind)"
    $data = Join-Path $env:LOCALAPPDATA "Packages\$family\LocalState"
    $aliases = Join-Path $env:LOCALAPPDATA "Microsoft\WindowsApps\$family"

    $cli = Join-Path $aliases 'bolo-cli.exe'
    $doctor = (& $cli doctor 2>&1) -join "`n"
    Write-Host $doctor
    Assert 'the command line works and uses the folder of the package' { $doctor.Contains($data) }

    # The same as a click in the Start menu.
    Start-Process "shell:AppsFolder\$family!Bolo"
    $deadline = (Get-Date).AddSeconds(90)
    do {
        Start-Sleep 2
        $app = Get-Process bolo -ErrorAction SilentlyContinue | Where-Object MainWindowTitle -eq 'Bolo'
    } until ($app -or (Get-Date) -gt $deadline)
    Assert 'the window opens' { [bool]$app }
    Assert 'it runs from the package' { $app.Path.StartsWith($installed.InstallLocation) }
    Start-Sleep 10
    Assert 'it is still there after ten seconds' { -not $app.HasExited }
    Assert 'it draws its window' { Test-Path (Join-Path $data 'webview\EBWebView') }
    Assert 'its history is in the folder of the package' { Test-Path (Join-Path $data 'history.db') }
    Assert 'no data is anywhere else' { -not (Test-Path (Join-Path $env:LOCALAPPDATA 'Bolo')) }

    # The key works without a window, until somebody quits Bolo.
    $app.CloseMainWindow() | Out-Null
    Start-Sleep 3
    Assert 'closing the window does not end it' { -not $app.HasExited }
} finally {
    Get-Process bolo -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep 2
    Get-AppxPackage $name | Remove-AppxPackage
    $trusted | Remove-Item
}
Assert 'removing it leaves nothing behind' { -not (Test-Path $data) }
# Without models, `doctor` ends with 1, and that would be the result of this script.
exit 0
