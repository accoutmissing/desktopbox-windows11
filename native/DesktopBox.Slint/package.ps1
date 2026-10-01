[CmdletBinding()]
param(
    [switch]$SkipBuild,
    [string]$InnoCompiler,
    [string]$VcRuntimeDll,
    [string]$CargoPath
)
$ErrorActionPreference = 'Stop'
$taskRepoRoot = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$taskManifest = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'Cargo.toml') -Raw
$taskVersion = [regex]::Match($taskManifest, '(?m)^version\s*=\s*"([^"]+)"').Groups[1].Value
if (-not $taskVersion) { throw 'No package version in Cargo.toml.' }
$taskReleaseRoot = Join-Path $taskRepoRoot "release\slint-$taskVersion"
$null = New-Item -ItemType Directory -Path $taskReleaseRoot -Force
# Each run stages into a fresh directory; never recursively delete old artifacts.
$taskStage = Join-Path $taskReleaseRoot ('payload-' + [guid]::NewGuid().ToString('N'))
$taskLicenses = Join-Path $taskStage 'THIRD-PARTY-LICENSES'
$null = New-Item -ItemType Directory -Path $taskLicenses -Force

if (Test-Path -LiteralPath (Join-Path $taskRepoRoot '.toolchains\cargo\bin\cargo.exe')) {
    $env:CARGO_HOME = Join-Path $taskRepoRoot '.toolchains\cargo'
    $env:RUSTUP_HOME = Join-Path $taskRepoRoot '.toolchains\rustup'
}
if (-not $CargoPath) {
    $CargoPath = if ($env:CARGO_HOME -and (Test-Path -LiteralPath (Join-Path $env:CARGO_HOME 'bin\cargo.exe'))) {
        Join-Path $env:CARGO_HOME 'bin\cargo.exe'
    } else { (Get-Command cargo -CommandType Application | Select-Object -First 1).Source }
}
if (-not $SkipBuild) { & (Join-Path $PSScriptRoot 'build.ps1') -Release -CargoPath $CargoPath }
$taskBinary = Join-Path $PSScriptRoot 'target\release\desktopbox-slint.exe'
if (-not (Test-Path -LiteralPath $taskBinary)) { throw 'Missing release executable; run build.ps1 -Release first.' }
Copy-Item -LiteralPath $taskBinary -Destination (Join-Path $taskStage 'DesktopBox-Slint-Preview.exe')
Copy-Item -LiteralPath (Join-Path $taskRepoRoot 'LICENSE') -Destination $taskStage
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'INSTALL-NOTES.txt') -Destination $taskStage

if (-not $InnoCompiler) { $InnoCompiler = Join-Path $taskRepoRoot 'tools\innosetup\ISCC.exe' }
if (-not (Test-Path -LiteralPath $InnoCompiler)) { throw 'Specify -InnoCompiler with the Inno Setup 6.7+ ISCC.exe path.' }
if (-not $VcRuntimeDll) {
    $taskVswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
    $taskVsRoot = if (Test-Path -LiteralPath $taskVswhere) {
        & $taskVswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    }
    if (-not $taskVsRoot) { throw 'Specify -VcRuntimeDll with the x64 VC redistributable vcruntime140.dll path.' }
    $taskRedistRoot = Join-Path $taskVsRoot 'VC\Redist\MSVC'
    $VcRuntimeDll = (Get-ChildItem -LiteralPath $taskRedistRoot -Directory | Where-Object Name -Match '^\d+\.' |
        Sort-Object { [version]$_.Name } -Descending | ForEach-Object {
            Join-Path $_.FullName 'x64\Microsoft.VC143.CRT\vcruntime140.dll'
        } | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1)
}
if (-not $VcRuntimeDll -or -not (Test-Path -LiteralPath $VcRuntimeDll)) { throw 'Missing x64 VC redistributable runtime.' }
$taskRuntimeSignature = Get-AuthenticodeSignature -LiteralPath $VcRuntimeDll
if ($taskRuntimeSignature.Status -ne 'Valid' -or $taskRuntimeSignature.SignerCertificate.Subject -notmatch 'Microsoft Corporation') {
    throw 'VC runtime must be the unmodified, Microsoft-signed redistributable file.'
}
Copy-Item -LiteralPath $VcRuntimeDll -Destination (Join-Path $taskStage 'vcruntime140.dll')

$taskMetaRaw = & $CargoPath metadata --locked --format-version 1 --filter-platform x86_64-pc-windows-msvc --no-default-features --features gpu-opengl --manifest-path (Join-Path $PSScriptRoot 'Cargo.toml')
if ($LASTEXITCODE -ne 0) { throw 'Cargo dependency metadata failed.' }
$taskMeta = $taskMetaRaw | ConvertFrom-Json
$taskNotices = [Collections.Generic.List[string]]::new()
$taskNotices.Add('DesktopBox Slint Preview ' + $taskVersion + ' — third-party notices')
$taskNotices.Add('This is an intentionally inclusive Windows dependency inventory (including build tools and optional lockfile packages); not every listed crate is linked into the application.')
$taskNotices.Add('Slint 1.18.1: LicenseRef-Slint-Royalty-free-2.0 is selected. AboutSlint is accessible from the top-level menu. Alternative license texts are retained without relicensing the application.')
$taskNotices.Add('Other crates retain their own SPDX license expressions and original notices. For MIT OR Apache-2.0 dependencies, either permission may be used; included license texts identify the choices.')
$taskNotices.Add('Microsoft Visual C++ runtime: unmodified application-local x64 vcruntime140.dll; copyright Microsoft Corporation. Its separate license terms are included under Microsoft-VC-Runtime.')
$taskNotices.Add('Inno Setup: copyright 1997-2026 Jordan Russell; portions copyright 2000-2026 Martijn Laan. https://jrsoftware.org/')

foreach ($taskPkg in ($taskMeta.packages | Where-Object source | Sort-Object name, version)) {
    $taskPkgRoot = Split-Path -Parent $taskPkg.manifest_path
    $taskDest = Join-Path $taskLicenses "$($taskPkg.name)-$($taskPkg.version)"
    $null = New-Item -ItemType Directory -Path $taskDest -Force
    $taskLicenseFiles = @(Get-ChildItem -LiteralPath $taskPkgRoot -File | Where-Object Name -Match '^(LICENSE|LICENCE|COPYING|NOTICE|COPYRIGHT|AUTHORS)([._-]|$)')
    foreach ($taskFile in $taskLicenseFiles) { Copy-Item -LiteralPath $taskFile.FullName -Destination $taskDest }
    foreach ($taskDirName in @('LICENSES', 'licenses')) {
        $taskLicenseDir = Join-Path $taskPkgRoot $taskDirName
        if (Test-Path -LiteralPath $taskLicenseDir -PathType Container) {
            Copy-Item -LiteralPath $taskLicenseDir -Destination (Join-Path $taskDest $taskDirName) -Recurse -Force
            break # Windows is case-insensitive.
        }
    }
    if ($taskPkg.license_file) {
        $taskDeclaredFile = Join-Path $taskPkgRoot $taskPkg.license_file
        if (-not (Test-Path -LiteralPath $taskDeclaredFile -PathType Leaf)) { throw "Missing declared license: $($taskPkg.name)" }
        Copy-Item -LiteralPath $taskDeclaredFile -Destination $taskDest -Force
    }
    if (@(Get-ChildItem -LiteralPath $taskDest -File -Recurse).Count -eq 0) {
        # Some crate archives omit workspace-root licenses. Fetch only from the
        # package's official repository, pinned to its .cargo_vcs_info commit.
        $taskVcs = Get-Content -LiteralPath (Join-Path $taskPkgRoot '.cargo_vcs_info.json') -Raw | ConvertFrom-Json
        $taskRepoMatch = [regex]::Match($taskPkg.repository, '^https://github\.com/([^/]+)/([^/]+)')
        if (-not $taskRepoMatch.Success -or $taskVcs.git.sha1 -notmatch '^[a-f0-9]{40}$') {
            throw "Cannot locate pinned official license: $($taskPkg.name)"
        }
        $taskPublicRepo = $taskRepoMatch.Groups[1].Value + '/' + $taskRepoMatch.Groups[2].Value.TrimEnd('/').Replace('.git', '')
        $taskFound = $false
        foreach ($taskCandidate in @('LICENSE-MIT', 'LICENSE', 'LICENSE.md', 'LICENSE.txt', 'LICENSE.MIT', 'LICENSE-APACHE', 'LICENSES/MIT.txt')) {
            $taskPublicUrl = "https://raw.githubusercontent.com/$taskPublicRepo/$($taskVcs.git.sha1)/$taskCandidate"
            try {
                Invoke-WebRequest -Uri $taskPublicUrl -OutFile (Join-Path $taskDest (Split-Path -Leaf $taskCandidate)) -TimeoutSec 30
                $taskFound = $true
                break
            } catch {
                if ($_.Exception.Response -and [int]$_.Exception.Response.StatusCode -eq 404) { continue }
                throw "Official license download failed: $($taskPkg.name)"
            }
        }
        if (-not $taskFound) { throw "Official license was not found: $($taskPkg.name)" }
    }
    $taskNotices.Add("`r`n$($taskPkg.name) $($taskPkg.version)`r`nLicense: $($taskPkg.license)`r`nAuthors: $($taskPkg.authors -join '; ')`r`nRepository: $($taskPkg.repository)`r`nLicense files: THIRD-PARTY-LICENSES/$($taskPkg.name)-$($taskPkg.version)/")
}
$taskMicrosoftDir = Join-Path $taskLicenses 'Microsoft-VC-Runtime'
$null = New-Item -ItemType Directory -Path $taskMicrosoftDir -Force
Invoke-WebRequest -Uri 'https://visualstudio.microsoft.com/wp-content/uploads/2021/09/Visual-C-Runtime-2015-2022-License-1.docx' -OutFile (Join-Path $taskMicrosoftDir 'Visual-C-Runtime-2015-2022-License.docx') -TimeoutSec 30
Copy-Item -LiteralPath (Join-Path (Split-Path -Parent $InnoCompiler) 'license.txt') -Destination (Join-Path $taskLicenses 'Inno-Setup-License.txt')
# Mechanical generated notices/checksums are package artifacts, not source edits.
$taskNotices | Set-Content -LiteralPath (Join-Path $taskStage 'THIRD-PARTY-NOTICES.txt') -Encoding utf8

& $InnoCompiler '/Q' "/DAppSource=$taskStage" "/DReleaseDir=$taskReleaseRoot" "/DAppVersion=$taskVersion" (Join-Path $PSScriptRoot 'DesktopBox.Slint.iss')
if ($LASTEXITCODE -ne 0) { throw 'Inno Setup compilation failed.' }
$taskInstaller = Join-Path $taskReleaseRoot "DesktopBox-Slint-Preview-$taskVersion-Setup-x64.exe"
$taskInstallerDigest = (Get-FileHash -LiteralPath $taskInstaller -Algorithm SHA256).Hash.ToLowerInvariant()
"$taskInstallerDigest  $(Split-Path -Leaf $taskInstaller)" | Set-Content -LiteralPath (Join-Path $taskReleaseRoot 'SHA256SUMS.txt') -Encoding ascii
[pscustomobject]@{
    installer = $taskInstaller; bytes = (Get-Item -LiteralPath $taskInstaller).Length; sha256 = $taskInstallerDigest
    payload = $taskStage; application_sha256 = (Get-FileHash -LiteralPath $taskBinary -Algorithm SHA256).Hash.ToLowerInvariant()
} | ConvertTo-Json
