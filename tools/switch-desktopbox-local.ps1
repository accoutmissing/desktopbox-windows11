[CmdletBinding()]
param([Parameter(Mandatory=$true)][string]$Installer,
      [Parameter(Mandatory=$true)][string]$BackupParent)
$ErrorActionPreference = 'Stop'
$taskNativeRoot = Join-Path $env:LOCALAPPDATA 'Programs\DesktopBox Native'
$taskNativeExe = Join-Path $taskNativeRoot 'DesktopBox.exe'
$taskNewRoot = Join-Path $env:LOCALAPPDATA 'Programs\DesktopBox Slint Preview'
$taskNewExe = Join-Path $taskNewRoot 'DesktopBox-Slint-Preview.exe'
$taskProfileRoot = Join-Path $env:LOCALAPPDATA 'DesktopBoxSlint'
$taskProfile = Join-Path $taskProfileRoot 'boxes.json'
$taskStartup = [Environment]::GetFolderPath('Startup')
$taskDesktop = [Environment]::GetFolderPath('DesktopDirectory')
$taskOldStartup = Join-Path $taskStartup 'DesktopBox Native.lnk'
$taskNewStartup = Join-Path $taskStartup 'DesktopBox Slint.lnk'
$taskInstallerHash = '2D13DDFEE90DD3305953B3FBA120D04D476A8AFDBE68AA78959C38DF0DFC4EC6'
$taskAppHash = 'C24ED30E6443C6AB2C8F06BB1F0A725AE782F580544D43FFE649D6D6C053863F'
if ((Get-FileHash -LiteralPath $Installer).Hash -ne $taskInstallerHash) { throw '安装包校验不符' }
if (-not (Test-Path -LiteralPath $taskNativeExe)) { throw '原版程序不存在' }
if ((Test-Path -LiteralPath $taskProfileRoot) -or (Test-Path -LiteralPath $taskNewRoot) -or
    (Test-Path -LiteralPath $taskNewStartup)) { throw '新版目录或启动项已存在，请重新核对目标' }
$taskNativeConfig = Join-Path $taskNativeRoot 'boxes.json'
$null = Get-Content -LiteralPath $taskNativeConfig -Raw | ConvertFrom-Json
$taskShell = New-Object -ComObject WScript.Shell
$taskOldLink = $taskShell.CreateShortcut($taskOldStartup)
if ($taskOldLink.TargetPath -ne $taskNativeExe) { throw '旧自启动目标已变更' }
$taskDesktopLinks = @(Get-ChildItem -LiteralPath $taskDesktop -Filter '*.lnk' -File | Where-Object {
    $taskShell.CreateShortcut($_.FullName).TargetPath -eq $taskNativeExe
})
$taskBackup = Join-Path $BackupParent ('switch-20261003-' + [guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $taskBackup
Copy-Item -LiteralPath $taskNativeRoot -Destination (Join-Path $taskBackup 'Native-original') -Recurse
$taskShortcutBackup = Join-Path $taskBackup 'shortcuts'
$null = New-Item -ItemType Directory -Path $taskShortcutBackup
Copy-Item -LiteralPath $taskOldStartup -Destination (Join-Path $taskShortcutBackup 'startup-native.lnk')
foreach ($taskLinkFile in $taskDesktopLinks) {
    Copy-Item -LiteralPath $taskLinkFile.FullName -Destination (Join-Path $taskShortcutBackup $taskLinkFile.Name)
}
$taskStoppedNative = $false
$taskResident = $null
$taskStartupMoved = $false
try {
    $taskSetupArgs = '/VERYSILENT /SUPPRESSMSGBOXES /SP- /NORESTART /MERGETASKS="!desktopicon" /DIR="' +
        $taskNewRoot + '" /LOG="' + (Join-Path $taskBackup 'install.log') + '"'
    $taskSetup = Start-Process -FilePath $Installer -ArgumentList $taskSetupArgs -WindowStyle Hidden -Wait -PassThru
    if ($taskSetup.ExitCode -ne 0) { throw ('安装失败：' + $taskSetup.ExitCode) }
    if ((Get-FileHash -LiteralPath $taskNewExe).Hash -ne $taskAppHash) { throw '已安装程序校验不符' }

    # Let the existing debounced save settle, then stop only the exact source app.
    Start-Sleep -Milliseconds 800
    $taskNativeProcesses = @(Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -eq $taskNativeExe })
    foreach ($taskNativeProcess in $taskNativeProcesses) {
        Stop-Process -Id $taskNativeProcess.ProcessId
        $taskStoppedNative = $true
    }
    Copy-Item -LiteralPath $taskNativeConfig -Destination (Join-Path $taskBackup 'Native-original\boxes.json') -Force
    if (Test-Path -LiteralPath ($taskNativeConfig + '.bak')) {
        Copy-Item -LiteralPath ($taskNativeConfig + '.bak') -Destination (Join-Path $taskBackup 'Native-original\boxes.json.bak') -Force
    }
    $taskRaw = Get-Content -LiteralPath (Join-Path $taskBackup 'Native-original\boxes.json') -Raw | ConvertFrom-Json
    $taskOldIds = @($taskRaw.boxes.id)
    $taskIconRoot = Join-Path $taskProfileRoot 'icons'
    $null = New-Item -ItemType Directory -Path $taskIconRoot
    $taskCopiedIcons = @{}
    $taskMissingIcons = 0
    foreach ($taskBox in $taskRaw.boxes) {
        $taskItems = @($taskBox.items) + @($taskBox.tabs | ForEach-Object { $_.items })
        foreach ($taskItem in $taskItems) {
            if (-not $taskItem -or -not $taskItem.iconCachePath) { continue }
            $taskSourceIcon = [string]$taskItem.iconCachePath
            if (-not [IO.Path]::IsPathRooted($taskSourceIcon)) { $taskSourceIcon = Join-Path $taskNativeRoot $taskSourceIcon }
            if (-not (Test-Path -LiteralPath $taskSourceIcon -PathType Leaf)) { $taskMissingIcons++; continue }
            $taskHash = (Get-FileHash -LiteralPath $taskSourceIcon).Hash.ToLowerInvariant()
            $taskExtension = [IO.Path]::GetExtension($taskSourceIcon).ToLowerInvariant()
            if (-not $taskExtension) { $taskExtension = '.png' }
            $taskIconName = $taskHash + $taskExtension
            if (-not $taskCopiedIcons.ContainsKey($taskIconName)) {
                Copy-Item -LiteralPath $taskSourceIcon -Destination (Join-Path $taskIconRoot $taskIconName)
                $taskCopiedIcons[$taskIconName] = $true
            }
            $taskItem.iconCachePath = 'icons\' + $taskIconName
        }
    }
    $taskSeed = Join-Path $taskProfileRoot 'migration-native-0.2.13.json'
    # Generated migration data: the original JSON is retained in the backup.
    [IO.File]::WriteAllText($taskSeed, ($taskRaw | ConvertTo-Json -Depth 100), [Text.UTF8Encoding]::new($false))
    $taskSeedArgs = '--profile "' + $taskProfile + '" --seed-config "' + $taskSeed + '" --close-after-ms 2500'
    $taskImport = Start-Process -FilePath $taskNewExe -ArgumentList $taskSeedArgs -WorkingDirectory $taskNewRoot -WindowStyle Hidden -Wait -PassThru `
        -RedirectStandardOutput (Join-Path $taskBackup 'migration.out.log') -RedirectStandardError (Join-Path $taskBackup 'migration.err.log')
    if ($taskImport.ExitCode -ne 0) { throw ('配置迁移启动失败：' + $taskImport.ExitCode) }
    $taskMigrated = Get-Content -LiteralPath $taskProfile -Raw | ConvertFrom-Json
    if (@($taskMigrated.boxes | Where-Object { $_.id -in $taskOldIds }).Count -ne $taskOldIds.Count) { throw '盒子 ID 迁移不完整' }
    foreach ($taskOldBox in $taskRaw.boxes) {
        $taskNewBox = $taskMigrated.boxes | Where-Object { $_.id -eq $taskOldBox.id }
        if (($taskOldBox.placement | ConvertTo-Json -Compress) -ne ($taskNewBox.placement | ConvertTo-Json -Compress)) {
            throw '显示器相对位置迁移不一致'
        }
    }

    $taskResident = Start-Process -FilePath $taskNewExe -WorkingDirectory $taskNewRoot -WindowStyle Hidden -PassThru `
        -RedirectStandardOutput (Join-Path $taskProfileRoot 'runtime.out.log') -RedirectStandardError (Join-Path $taskProfileRoot 'runtime.err.log')
    Start-Sleep -Seconds 3
    $taskResident.Refresh()
    if ($taskResident.HasExited) { throw ('新版常驻启动后退出：' + $taskResident.ExitCode) }

    $taskLink = $taskShell.CreateShortcut($taskNewStartup)
    $taskLink.TargetPath = $taskNewExe
    $taskLink.WorkingDirectory = $taskNewRoot
    $taskLink.Arguments = ''
    $taskLink.Description = 'DesktopBox Slint 0.3.4'
    $taskLink.IconLocation = $taskNewExe + ',0'
    $taskLink.Save()
    Move-Item -LiteralPath $taskOldStartup -Destination (Join-Path $taskBackup 'disabled-native-startup.lnk')
    $taskStartupMoved = $true
    foreach ($taskLinkFile in $taskDesktopLinks) {
        $taskLink = $taskShell.CreateShortcut($taskLinkFile.FullName)
        $taskLink.TargetPath = $taskNewExe
        $taskLink.WorkingDirectory = $taskNewRoot
        $taskLink.Arguments = ''
        $taskLink.Description = 'DesktopBox Slint 0.3.4'
        $taskLink.IconLocation = $taskNewExe + ',0'
        $taskLink.Save()
    }
    $taskResident.Refresh()
    if ($taskResident.HasExited) { throw '切换启动项时新版退出' }
    [pscustomobject]@{
        version='0.3.4'; process_id=$taskResident.Id; application=$taskNewExe
        profile=$taskProfile; backup=$taskBackup; boxes=$taskMigrated.boxes.Count
        copied_icons=$taskCopiedIcons.Count; missing_icons=$taskMissingIcons
        startup=$taskNewStartup; desktop_shortcuts_updated=$taskDesktopLinks.Count
        native_processes_remaining=@(Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -eq $taskNativeExe }).Count
    } | ConvertTo-Json
} catch {
    if ($taskResident) {
        $taskResident.Refresh()
        if (-not $taskResident.HasExited) { Stop-Process -Id $taskResident.Id }
    }
    if (Test-Path -LiteralPath $taskNewStartup) {
        Move-Item -LiteralPath $taskNewStartup -Destination (Join-Path $taskBackup 'failed-slint-startup.lnk')
    }
    if ($taskStartupMoved) {
        Copy-Item -LiteralPath (Join-Path $taskShortcutBackup 'startup-native.lnk') -Destination $taskOldStartup
    }
    foreach ($taskLinkFile in $taskDesktopLinks) {
        Copy-Item -LiteralPath (Join-Path $taskShortcutBackup $taskLinkFile.Name) -Destination $taskLinkFile.FullName -Force
    }
    if ($taskStoppedNative) {
        Start-Process -FilePath $taskNativeExe -WorkingDirectory $taskNativeRoot -WindowStyle Hidden
    }
    throw
}
