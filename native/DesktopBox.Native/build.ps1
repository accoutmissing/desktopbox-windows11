param(
    [switch]$Release,
    [switch]$Run,
    [switch]$Test,
    [string]$ConfigPath = ""
)

$ErrorActionPreference = "Stop"
$projectRoot = Split-Path -Parent $PSScriptRoot | Split-Path -Parent
$cargoHome = Join-Path $projectRoot ".toolchains\cargo"
$rustupHome = Join-Path $projectRoot ".toolchains\rustup"
$cargo = Join-Path $cargoHome "bin\cargo.exe"
$vcvars = "D:\DevTools\VSBuildTools2022\VC\Auxiliary\Build\vcvars64.bat"

if (-not (Test-Path -LiteralPath $cargo)) {
    throw "未找到项目本地 Rust 工具链：$cargo"
}
if (-not (Test-Path -LiteralPath $vcvars)) {
    throw "未找到 MSVC x64 构建环境：$vcvars"
}

$env:CARGO_HOME = $cargoHome
$env:RUSTUP_HOME = $rustupHome
$verb = if ($Test) { "test" } elseif ($Run) { "run" } else { "build" }
$releaseArg = if ($Release) { " --release" } else { "" }
$configArg = if ($Run -and $ConfigPath) { " -- --config `"$ConfigPath`"" } else { "" }
$command = "`"$vcvars`" >nul && `"$cargo`" $verb$releaseArg$configArg"

Push-Location $PSScriptRoot
try {
    & $env:ComSpec /d /s /c $command
    if ($LASTEXITCODE -ne 0) { throw "cargo $verb 失败，退出码 $LASTEXITCODE" }
}
finally {
    Pop-Location
}
