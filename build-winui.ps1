param(
    [ValidateSet("Debug", "Release")]
    [string]$Configuration = "Release",
    [switch]$SkipRust
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $MyInvocation.MyCommand.Path

if (-not $SkipRust) {
    Write-Host "==> 1/2 Building Rust desktopbox_core.dll..." -ForegroundColor Cyan
    cargo test --manifest-path "$Root\native\DesktopBox.CoreFfi\Cargo.toml"
    cargo build --manifest-path "$Root\native\DesktopBox.CoreFfi\Cargo.toml" --release
    $NativeDir = "$Root\src\DesktopBox.WinUI\Native"
    New-Item -ItemType Directory -Force -Path $NativeDir | Out-Null
    Copy-Item "$Root\native\DesktopBox.CoreFfi\target\release\desktopbox_core.dll" "$NativeDir\desktopbox_core.dll" -Force
}

Write-Host "==> 2/2 Publishing DesktopBox.WinUI ($Configuration, win-x64)..." -ForegroundColor Cyan
$OutDir = "$Root\release\winui-x64"
dotnet publish "$Root\src\DesktopBox.WinUI\DesktopBox.WinUI.csproj" `
    -c $Configuration `
    -r win-x64 `
    -p:Platform=x64 `
    --self-contained true `
    -o $OutDir

Write-Host "Done! Output: $OutDir\DesktopBox.WinUI.exe" -ForegroundColor Green
