<#
.SYNOPSIS
Generates WinGet schema 1.6.0 manifests for Ferox Browser.
#>
[CmdletBinding()]
param(
    [string]$Version,
    [string]$Sha256
)

$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path -Parent $PSScriptRoot

if ([string]::IsNullOrWhiteSpace($Version)) {
    $cargoToml = Get-Content -LiteralPath (Join-Path $repoRoot 'Cargo.toml') -Raw -Encoding UTF8
    if ($cargoToml -match '(?m)^version\s*=\s*"([^"]+)"') {
        $Version = $Matches[1].Trim()
    } else {
        throw "Could not parse package version from Cargo.toml"
    }
}

$installerName = "FeroxBrowser-Setup-$Version-windows-x64.exe"
if ([string]::IsNullOrWhiteSpace($Sha256)) {
    $sumsPath = Join-Path $repoRoot 'target\dist\SHA256SUMS.txt'
    if (Test-Path -LiteralPath $sumsPath) {
        $lines = Get-Content -LiteralPath $sumsPath -Encoding UTF8
        foreach ($line in $lines) {
            if ($line -match '^\s*([0-9a-fA-F]{64})\s+\*?(.+?)\s*$') {
                $hash = $Matches[1].ToUpperInvariant()
                $file = $Matches[2].Trim()
                if ($file -eq $installerName) {
                    $Sha256 = $hash
                    break
                }
            }
        }
    }
    if ([string]::IsNullOrWhiteSpace($Sha256)) {
        $installerPath = Join-Path $repoRoot "target\dist\$installerName"
        if (Test-Path -LiteralPath $installerPath) {
            $Sha256 = (Get-FileHash -LiteralPath $installerPath -Algorithm SHA256).Hash.ToUpperInvariant()
        } else {
            throw "Could not determine SHA-256 for $installerName; pass -Sha256 explicitly."
        }
    }
} else {
    $Sha256 = $Sha256.Trim().ToUpperInvariant()
    if ($Sha256 -notmatch '^[0-9A-F]{64}$') {
        throw "Invalid SHA-256 hash format: $Sha256"
    }
}

$manifestDir = Join-Path $repoRoot "packaging\winget\manifests\b\bbnahihi\FeroxBrowser\$Version"
New-Item -ItemType Directory -Path $manifestDir -Force | Out-Null

$utf8NoBom = New-Object System.Text.UTF8Encoding($false)

$versionYaml = @"
# Created with scripts/generate_winget_manifests.ps1
# yaml-language-server: `$schema=https://aka.ms/winget-manifest.version.1.6.0.schema.json

PackageIdentifier: bbnahihi.FeroxBrowser
PackageVersion: $Version
DefaultLocale: en-US
ManifestType: version
ManifestVersion: 1.6.0
"@

$installerYaml = @"
# Created with scripts/generate_winget_manifests.ps1
# yaml-language-server: `$schema=https://aka.ms/winget-manifest.installer.1.6.0.schema.json

PackageIdentifier: bbnahihi.FeroxBrowser
PackageVersion: $Version
Platform:
  - Windows.Desktop
MinimumOSVersion: 10.0.17763.0
InstallerType: inno
Scope: user
InstallModes:
  - interactive
  - silent
  - silentWithProgress
InstallerSwitches:
  Silent: /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS
  SilentWithProgress: /SILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS
UpgradeBehavior: install
Protocols:
  - http
  - https
FileExtensions:
  - htm
  - html
  - pdf
  - svg
  - webp
  - xhtml
Installers:
  - Architecture: x64
    InstallerUrl: https://github.com/bbnahihi/ferox-browser/releases/download/v$Version/$installerName
    InstallerSha256: $Sha256
    AppsAndFeaturesEntries:
      - DisplayName: Ferox Browser
        Publisher: Ferox Browser
        ProductCode: '{B9F2B74E-6E41-4A1E-9C35-8D2B74E1F001}_is1'
ManifestType: installer
ManifestVersion: 1.6.0
"@

$localeYaml = @"
# Created with scripts/generate_winget_manifests.ps1
# yaml-language-server: `$schema=https://aka.ms/winget-manifest.defaultLocale.1.6.0.schema.json

PackageIdentifier: bbnahihi.FeroxBrowser
PackageVersion: $Version
PackageLocale: en-US
Publisher: Ferox Browser
PublisherUrl: https://github.com/bbnahihi/ferox-browser
PublisherSupportUrl: https://github.com/bbnahihi/ferox-browser/issues
PackageName: Ferox Browser
PackageUrl: https://github.com/bbnahihi/ferox-browser
License: MIT
LicenseUrl: https://github.com/bbnahihi/ferox-browser/blob/main/LICENSE
ShortDescription: Windows desktop web browser in Rust on Edge WebView2 with native adblock-rust, MV3 extensions, TPM 2.0 password vault, and live RAM control.
Description: >-
  Ferox Browser is a fast Windows 10/11 web browser written in Rust on top of
  Microsoft Edge WebView2. It ships with native adblock-rust filtering (8
  auto-updating filter lists + YouTube ad stripping), Chrome/Edge Manifest V3
  extensions, a hardware-backed Password Vault (AES-256-GCM DEK + Windows CNG
  TPM 2.0 + DPAPI + real PIN/passphrase lock), Workspaces, Split View, a live
  multi-process RAM monitor with auto-sleep memory ceiling, encrypted folder
  sync, frameless video Miniplayer, and silent SHA-256 verified updates.
Moniker: ferox-browser
Tags:
  - adblock
  - browser
  - chromium
  - privacy
  - rust
  - web-browser
  - webview2
  - windows
ReleaseNotesUrl: https://github.com/bbnahihi/ferox-browser/releases/tag/v$Version
ManifestType: defaultLocale
ManifestVersion: 1.6.0
"@

[System.IO.File]::WriteAllText((Join-Path $manifestDir 'bbnahihi.FeroxBrowser.yaml'), ($versionYaml -replace "`r`n", "`n"), $utf8NoBom)
[System.IO.File]::WriteAllText((Join-Path $manifestDir 'bbnahihi.FeroxBrowser.installer.yaml'), ($installerYaml -replace "`r`n", "`n"), $utf8NoBom)
[System.IO.File]::WriteAllText((Join-Path $manifestDir 'bbnahihi.FeroxBrowser.locale.en-US.yaml'), ($localeYaml -replace "`r`n", "`n"), $utf8NoBom)

Write-Output "Generated WinGet 1.6.0 manifests in: $manifestDir"
Write-Output "InstallerSha256: $Sha256"
Write-Output "Next steps:"
Write-Output "  winget validate --manifest `"$manifestDir`""
Write-Output "  wingetcreate submit `"$manifestDir`""
