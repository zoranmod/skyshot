# winget

`make-winget.ps1` writes the three manifests for the version in Cargo.toml into
`target\winget\<version>`, with the checksum of `dist\Skyshot-Setup.exe`. That file must be the
same one that is published as the release asset `Skyshot-Setup.exe`.

The installer takes `/S` (or `--silent`): it installs into Program Files with no window. When it
is not run as administrator, only Windows' consent prompt appears. Starting with Windows is
switched on for a new install and stays as it was for an update. Only releases from the first one
with `/S` onwards can go to winget.

To publish:
1. `winget validate target\winget\<version>`
2. `winget install --manifest target\winget\<version>` on a test machine.
3. Open a pull request to microsoft/winget-pkgs, under
   `manifests/z/zoranmod/Skyshot/<version>/`. Do this only with the owner's yes.

The Microsoft Store version needs none of this. Once it is published it is in winget's
`msstore` source as `winget install 9PN854VZW66S`.
