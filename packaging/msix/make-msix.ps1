# Makes Skyshot's Microsoft Store package from the release build:
#   cargo build --release; powershell -File packaging\msix\make-msix.ps1
# Out: dist\Skyshot.msix (unsigned: the Store signs what it publishes). To try it on this PC
# without signing, -Register installs the staged folder instead (Developer Mode must be on).
param([switch]$Register)
$ErrorActionPreference = 'Stop'
$root = Resolve-Path "$PSScriptRoot\..\.."
$here = $PSScriptRoot

# The newest Windows SDK's tools.
$kit = Get-ChildItem 'C:\Program Files (x86)\Windows Kits\10\bin' -Directory |
    Where-Object { Test-Path "$($_.FullName)\x64\makeappx.exe" } | Sort-Object Name | Select-Object -Last 1
if (-not $kit) { throw 'The Windows SDK (makeappx.exe) was not found.' }
$makeappx = "$($kit.FullName)\x64\makeappx.exe"
$makepri = "$($kit.FullName)\x64\makepri.exe"

# The version from Cargo.toml, as the Store wants it: four numbers, the last one 0.
$version = (Select-String -Path "$root\Cargo.toml" -Pattern '^version = "(\d+\.\d+\.\d+)"').Matches[0].Groups[1].Value + '.0'

$stage = "$root\target\msix"
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory -Force "$stage\Assets" | Out-Null
Copy-Item "$root\target\release\skyshot.exe" $stage
Copy-Item "$here\Assets\*" "$stage\Assets"
(Get-Content "$here\AppxManifest.xml" -Raw -Encoding utf8).Replace('{VERSION}', $version) |
    Set-Content "$stage\AppxManifest.xml" -Encoding utf8

# The resource index, so that Windows picks the icon of the right size and scale.
Push-Location $stage
& $makepri createconfig /cf priconfig.xml /dq en-US /o | Out-Null
& $makepri new /pr . /cf priconfig.xml /of resources.pri /o | Out-Null
Remove-Item priconfig.xml
Pop-Location

if ($Register) {
    Get-AppxPackage Adaptiva.Skyshot-ScreenshotRecorder | Remove-AppxPackage
    Add-AppxPackage -Register "$stage\AppxManifest.xml"
    Write-Output "Registered Skyshot $version from $stage"
    return
}

New-Item -ItemType Directory -Force "$root\dist" | Out-Null
& $makeappx pack /d $stage /p "$root\dist\Skyshot.msix" /o | Out-Null
if ($LASTEXITCODE -ne 0) { throw "makeappx failed ($LASTEXITCODE)" }
Write-Output "dist\Skyshot.msix: Skyshot $version"
