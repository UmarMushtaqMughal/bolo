<#
.SYNOPSIS
    Packs bolo.exe and bolo-cli.exe into an MSIX file and signs it.

.DESCRIPTION
    Needs the Windows SDK, or its BuildTools package from NuGet with -Tools.
    Without a certificate the package stays unsigned, and Windows refuses to
    install it.

.EXAMPLE
    .\packaging\build.ps1 -Version 0.2.0 -Out dist\bolo-windows-x64.msix -Thumbprint AB12…
#>
param(
    [Parameter(Mandatory)][string]$Version,
    [Parameter(Mandatory)][string]$Out,
    # Folder with the two programs (default: target\release).
    [string]$Programs,
    # Certificate in the user's own store, or a file and its password.
    [string]$Thumbprint,
    [string]$Pfx,
    [string]$Password,
    # Folder with makeappx.exe, makepri.exe and signtool.exe.
    [string]$Tools
)

$ErrorActionPreference = 'Stop'

if (-not $Programs) { $Programs = Join-Path $PSScriptRoot '..\target\release' }
if (-not $Tools) {
    $Tools = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\makeappx.exe" -ErrorAction SilentlyContinue |
        Sort-Object { [version]$_.Directory.Parent.Name } |
        Select-Object -Last 1 -ExpandProperty DirectoryName
    if (-not $Tools) { throw 'The Windows SDK is not installed. Pass the folder of its tools with -Tools.' }
}

# Returns what went wrong, or nothing.
function Test-Tool([string]$name) {
    # Windows PowerShell takes anything a program writes to stderr for an error.
    $ErrorActionPreference = 'Continue'
    $output = & (Join-Path $Tools $name) @args 2>&1
    if ($LASTEXITCODE -ne 0) { "$name failed:`n$($output -join "`n")" }
}

function Invoke-Tool {
    $problem = Test-Tool @args
    if ($problem) { throw $problem }
}

$staging = Join-Path ([IO.Path]::GetTempPath()) "bolo-msix-$PID"
New-Item -ItemType Directory -Force $staging | Out-Null
try {
    $content = Join-Path $staging 'content'
    New-Item -ItemType Directory -Force $content | Out-Null
    foreach ($name in 'bolo.exe', 'bolo-cli.exe') { Copy-Item (Join-Path $Programs $name) $content }
    # Only builds with the GNU toolchain have this one.
    $loader = Join-Path $Programs 'WebView2Loader.dll'
    if (Test-Path $loader) { Copy-Item $loader $content }
    Copy-Item (Join-Path $PSScriptRoot '..\LICENSE'), (Join-Path $PSScriptRoot '..\docs\LICENCES.md') $content
    Copy-Item (Join-Path $PSScriptRoot 'images') $content -Recurse

    # A package has four numbers in its version. The last one is always 0.
    $manifest = [xml](Get-Content (Join-Path $PSScriptRoot 'AppxManifest.xml') -Raw -Encoding UTF8)
    $manifest.Package.Identity.Version = "$Version.0"
    $manifest.Save((Join-Path $content 'AppxManifest.xml'))

    # The index that finds the right size of a picture.
    $config = Join-Path $staging 'priconfig.xml'
    Invoke-Tool makepri.exe createconfig /cf $config /dq en-US /o
    $settings = [xml](Get-Content $config -Raw)
    # Otherwise the sizes are split into packages of their own.
    $split = $settings.resources.SelectSingleNode('packaging')
    if ($split) { $settings.resources.RemoveChild($split) | Out-Null }
    $settings.Save($config)
    Invoke-Tool makepri.exe new /pr $content /cf $config /of (Join-Path $content 'resources.pri') /o

    $package = Join-Path $staging 'bolo.msix'
    Invoke-Tool makeappx.exe pack /d $content /p $package /o

    if ($Thumbprint -or $Pfx) {
        $certificate = if ($Pfx) { '/f', $Pfx, '/p', $Password } else { '/sha1', $Thumbprint }
        # The time stamp keeps the signature valid after the certificate ends.
        $servers = 'http://timestamp.digicert.com', 'http://timestamp.acs.microsoft.com', 'http://timestamp.sectigo.com'
        foreach ($server in $servers) {
            $problem = Test-Tool signtool.exe sign /fd SHA256 /td SHA256 /tr $server @certificate $package
            if (-not $problem) { break }
        }
        if ($problem) { throw $problem }
    }

    $target = [IO.Path]::GetFullPath([IO.Path]::Combine((Get-Location).Path, $Out))
    New-Item -ItemType Directory -Force (Split-Path $target) | Out-Null
    Move-Item $package $target -Force
    Write-Host "$target ($([math]::Round((Get-Item $target).Length / 1MB, 1)) MB)"
} finally {
    Remove-Item $staging -Recurse -Force -ErrorAction SilentlyContinue
}
