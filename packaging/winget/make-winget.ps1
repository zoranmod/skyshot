# Writes the winget manifests for this version of Skyshot into target\winget\<version>:
# the version from Cargo.toml, the checksum of dist\Skyshot-Setup.exe (the file published as
# the release asset of the same name). Check them with `winget validate`, try them with
# `winget install --manifest target\winget\<version>`, then send them as a pull request to
# microsoft/winget-pkgs under manifests\z\zoranmod\Skyshot\<version> (only with the owner's yes).
$ErrorActionPreference = 'Stop'
$root = Resolve-Path "$PSScriptRoot\..\.."
$version = (Select-String -Path "$root\Cargo.toml" -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$setup = "$root\dist\Skyshot-Setup.exe"
$sha = (Get-FileHash $setup -Algorithm SHA256).Hash
$out = "$root\target\winget\$version"
New-Item -ItemType Directory -Force $out | Out-Null
$id = 'zoranmod.Skyshot'
$schema = '1.6.0'
# (UTF-8 without a byte order mark, as winget-pkgs wants)
function Write-Manifest($text, $file) { [IO.File]::WriteAllText($file, $text + "`n", (New-Object Text.UTF8Encoding $false)) }

@"
# yaml-language-server: `$schema=https://aka.ms/winget-manifest.version.$schema.schema.json
PackageIdentifier: $id
PackageVersion: $version
DefaultLocale: en-US
ManifestType: version
ManifestVersion: $schema
"@ | ForEach-Object { Write-Manifest $_ "$out\$id.yaml" }

@"
# yaml-language-server: `$schema=https://aka.ms/winget-manifest.installer.$schema.schema.json
PackageIdentifier: $id
PackageVersion: $version
MinimumOSVersion: 10.0.17763.0
InstallerType: exe
Scope: machine
ElevationRequirement: elevationRequired
InstallModes:
- silent
- silentWithProgress
InstallerSwitches:
  Silent: /S
  SilentWithProgress: /S
UpgradeBehavior: install
AppsAndFeaturesEntries:
- DisplayName: Skyshot
  Publisher: Skyshot (open source)
  DisplayVersion: $version
  ProductCode: Skyshot
Installers:
- Architecture: x64
  InstallerUrl: https://github.com/zoranmod/skyshot/releases/download/v$version/Skyshot-Setup.exe
  InstallerSha256: $sha
ManifestType: installer
ManifestVersion: $schema
"@ | ForEach-Object { Write-Manifest $_ "$out\$id.installer.yaml" }

@"
# yaml-language-server: `$schema=https://aka.ms/winget-manifest.defaultLocale.$schema.schema.json
PackageIdentifier: $id
PackageVersion: $version
PackageLocale: en-US
Publisher: zoranmod
PublisherUrl: https://github.com/zoranmod
PublisherSupportUrl: https://github.com/zoranmod/skyshot/issues
PrivacyUrl: https://zoranmod.github.io/skyshot/#privacy
PackageName: Skyshot
PackageUrl: https://zoranmod.github.io/skyshot/
License: GPL-3.0
LicenseUrl: https://github.com/zoranmod/skyshot/blob/main/LICENSE
ShortDescription: Fast screenshots and screen recording from the tray.
Description: Press Print Screen, drag over what you want, mark it up, and copy or save. Freeform areas, scrolling capture, text from an area, pinned screenshots, MP4 and GIF recording with trimming, clipboard history. No account, no upload.
Moniker: skyshot
Tags:
- screenshot
- screen-recorder
- screen-capture
- snipping-tool
- annotate
- gif
- ocr
ReleaseNotesUrl: https://github.com/zoranmod/skyshot/releases/tag/v$version
ManifestType: defaultLocale
ManifestVersion: $schema
"@ | ForEach-Object { Write-Manifest $_ "$out\$id.locale.en-US.yaml" }

Write-Output "winget manifests for $version in $out (Skyshot-Setup.exe $sha)"
