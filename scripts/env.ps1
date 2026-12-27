# Dot-source this to get a working Rust GNU build environment on Windows:
#   . .\scripts\env.ps1
#
# The GNU toolchain needs a 64-bit MinGW (WinLibs) for C dependencies and for
# windres. Old Dev-C++ installs put a 32-bit gcc on PATH that breaks linking,
# so it is removed for this session only.
$repo = Split-Path -Parent $PSScriptRoot
$winlibs = Get-ChildItem "$env:LOCALAPPDATA\Microsoft\WinGet\Packages" -Directory -ErrorAction SilentlyContinue |
    Where-Object { $_.Name -like 'BrechtSanders.WinLibs*' } |
    ForEach-Object { Join-Path $_.FullName 'mingw64\bin' } |
    Where-Object { Test-Path $_ } |
    Select-Object -First 1

$cleanPath = ($env:Path -split ';' | Where-Object { $_ -and ($_ -notmatch 'Dev-Cpp|bolo-shim') }) -join ';'
$cargoBin = "$env:USERPROFILE\.cargo\bin"
$env:Path = if ($winlibs) { "$cargoBin;$winlibs;$cleanPath" } else { "$cargoBin;$cleanPath" }

# windres cannot handle spaces in paths; see scripts/windres-shim.rs.
if ($winlibs -and $repo -match '\s') {
    $shimFolder = Join-Path $repo 'target\bolo-shim'
    $shim = Join-Path $shimFolder 'windres.exe'
    $env:BOLO_REAL_WINDRES = Join-Path $winlibs 'windres.exe'
    if (-not (Test-Path $shim)) {
        New-Item -ItemType Directory -Force $shimFolder | Out-Null
        rustc --edition 2021 -O -C link-self-contained=yes -o $shim (Join-Path $PSScriptRoot 'windres-shim.rs')
    }
    $env:Path = "$shimFolder;$env:Path"
}

# Leave room for other work on the machine while compiling.
if (-not $env:CARGO_BUILD_JOBS) {
    $env:CARGO_BUILD_JOBS = [Math]::Max(2, [int]([Environment]::ProcessorCount / 2) - 2)
}
