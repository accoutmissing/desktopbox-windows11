param([switch]$Release, [switch]$Test, [switch]$Check, [switch]$Run,
    [ValidateSet('d3d', 'opengl')][string]$Renderer = 'opengl',
    [string]$CargoPath, [string]$VcvarsPath)
$ErrorActionPreference = 'Stop'
$taskRoot = Split-Path -Parent $PSScriptRoot | Split-Path -Parent
$taskCargoHome = Join-Path $taskRoot '.toolchains\cargo'
$taskRustupHome = Join-Path $taskRoot '.toolchains\rustup'
$taskLocalCargo = Join-Path $taskCargoHome 'bin\cargo.exe'
if (-not $CargoPath) {
    $CargoPath = if (Test-Path -LiteralPath $taskLocalCargo) { $taskLocalCargo }
    else { (Get-Command cargo -CommandType Application | Select-Object -First 1).Source }
}
if (-not $CargoPath -or -not (Test-Path -LiteralPath $CargoPath)) { throw '缺少 Rust 工具链，请安装 Rust 1.92+ 或传入 -CargoPath。' }
$taskCargo = $CargoPath
if ($taskCargo -eq $taskLocalCargo) {
    $env:CARGO_HOME = $taskCargoHome
    $env:RUSTUP_HOME = $taskRustupHome
}
if (-not $VcvarsPath) {
    $taskVswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
    $taskVsRoot = if (Test-Path -LiteralPath $taskVswhere) {
        & $taskVswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    }
    if ($taskVsRoot) { $VcvarsPath = Join-Path $taskVsRoot 'VC\Auxiliary\Build\vcvars64.bat' }
}
if (-not $VcvarsPath -or -not (Test-Path -LiteralPath $VcvarsPath)) { throw '缺少 MSVC C++ 工具，请安装 Build Tools 或传入 -VcvarsPath。' }
$taskVcvars = $VcvarsPath
$taskFeatures = ' --no-default-features --features gpu-' + $Renderer
$taskVerb = if ($Test) { 'test --locked' + $taskFeatures } elseif ($Check) { 'clippy --locked --all-targets' + $taskFeatures + ' -- -D warnings' } elseif ($Run) { 'run --locked' + $taskFeatures } else { 'build --locked' + $taskFeatures }
$taskReleaseArg = if ($Release -and -not $Check) { ' --release' } else { '' }
Push-Location $PSScriptRoot
try {
    & $env:ComSpec /d /s /c "`"$taskVcvars`" >nul && `"$taskCargo`" $taskVerb$taskReleaseArg"
    if ($LASTEXITCODE -ne 0) { throw "Slint 构建失败：$LASTEXITCODE" }
} finally { Pop-Location }
