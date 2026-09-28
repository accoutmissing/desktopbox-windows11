param(
    [string]$InnoPath = ""
)

$ErrorActionPreference = "Stop"
$projectRoot = Split-Path -Parent $PSScriptRoot | Split-Path -Parent
$publishRoot = Join-Path $projectRoot "publish-native"
$releaseExe = Join-Path $PSScriptRoot "target\release\desktopbox-native.exe"

& (Join-Path $PSScriptRoot "build.ps1") -Release
New-Item -ItemType Directory -Path $publishRoot -Force | Out-Null
Copy-Item -LiteralPath $releaseExe -Destination (Join-Path $publishRoot "DesktopBox.exe") -Force

# A fresh installation must not inherit paths or private icons from the build
# machine. Existing native configs are left untouched, while the installer can
# still migrate the stable version's config on the same computer.
$document = [pscustomobject]@{
    boxes = @([pscustomobject]@{
        id = "native-default"
        name = "桌面整理"
        key = "box.organize"
        x = 96
        y = 96
        width = 460
        height = 360
        expandedHeight = 360
        isCollapsed = $false
        viewMode = 0
        items = @()
        tabs = @()
    })
    settings = [pscustomobject]@{
        useAcrylicStyle = $true
        enableBoxSnap = $true
        enableResizeFollow = $true
        enableLiveAcrylicInteraction = $true
        acrylicBlurRadius = 24
    }
}
$seedJson = $document | ConvertTo-Json -Depth 100
$utf8NoBom = New-Object System.Text.UTF8Encoding($false)
[IO.File]::WriteAllText((Join-Path $publishRoot "boxes.seed.json"), $seedJson, $utf8NoBom)

if (-not $InnoPath) {
    $InnoPath = Join-Path $projectRoot "tools\innosetup\ISCC.exe"
}
if (-not (Test-Path -LiteralPath $InnoPath)) {
    throw "未找到 Inno Setup 编译器：$InnoPath"
}
& $InnoPath (Join-Path $PSScriptRoot "DesktopBox.Native.iss")
if ($LASTEXITCODE -ne 0) {
    throw "Inno Setup 编译失败，退出码 $LASTEXITCODE"
}
