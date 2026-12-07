# Packages the Windows build as an MSIX for the Microsoft Store.
#
# Usage (from the repository root, after `cargo build --release`):
#   powershell -File scripts/package_msix.ps1 [-Binary target/release/groove_pomodoro.exe] [-OutDir dist]
#
# Needs the Windows SDK (makeappx.exe, makepri.exe), which comes with the Visual Studio
# Build Tools C++ workload and with the GitHub Windows runners.
# The package is not signed: the Store signs it when you submit it.

param(
    [string]$Binary = "target/release/groove_pomodoro.exe",
    [string]$OutDir = "dist"
)

$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")

# The Store wants four numbers, and the last one must be 0.
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches.Groups[1].Value
$msixVersion = "$version.0"

# Newest Windows SDK tools.
$sdkBin = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin" -Directory |
    Where-Object { Test-Path (Join-Path $_.FullName "x64\makeappx.exe") } |
    Sort-Object { [version]$_.Name } | Select-Object -Last 1
if (-not $sdkBin) { throw "Windows SDK not found (makeappx.exe)" }
$makeappx = Join-Path $sdkBin.FullName "x64\makeappx.exe"
$makepri = Join-Path $sdkBin.FullName "x64\makepri.exe"

# Package layout: the exe, the manifest and the logos.
$stage = Join-Path $OutDir "msix"
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory -Force (Join-Path $stage "Assets") | Out-Null
Copy-Item $Binary (Join-Path $stage "groove-pomodoro.exe")
Copy-Item "packaging/windows/Assets/*" (Join-Path $stage "Assets")
(Get-Content "packaging/windows/AppxManifest.xml" -Raw).Replace('$VERSION$', $msixVersion) |
    Set-Content (Join-Path $stage "AppxManifest.xml") -Encoding utf8

# resources.pri lets Windows pick the right logo size (scale-200, targetsize-24, …).
$priConfig = Join-Path $OutDir "priconfig.xml"
& $makepri createconfig /cf $priConfig /dq en-US /pv 10.0.0 /o | Out-Null
if ($LASTEXITCODE) { throw "makepri createconfig failed" }
& $makepri new /pr $stage /cf $priConfig /mn (Join-Path $stage "AppxManifest.xml") /of (Join-Path $stage "resources.pri") /o | Out-Null
if ($LASTEXITCODE) { throw "makepri new failed" }

$msix = Join-Path $OutDir "groove-pomodoro-$version-x64.msix"
& $makeappx pack /d $stage /p $msix /o | Out-Null
if ($LASTEXITCODE) { throw "makeappx pack failed" }

Remove-Item $priConfig
Write-Host "Created $msix (version $msixVersion)"
