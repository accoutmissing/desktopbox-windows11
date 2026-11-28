[CmdletBinding()]
param([Parameter(Mandatory=$true)][string]$Profile,
      [Parameter(Mandatory=$true)][string]$Application,
      [Parameter(Mandatory=$true)][string]$BackupDirectory)
$ErrorActionPreference = 'Stop'
if ($PSVersionTable.PSVersion.Major -ge 6) {
    throw 'Run this Windows Shell icon helper with Windows PowerShell 5.1 (powershell.exe).'
}
$taskProfilePath = (Resolve-Path -LiteralPath $Profile).Path
$taskApplicationPath = (Resolve-Path -LiteralPath $Application).Path
$taskBackupPath = (Resolve-Path -LiteralPath $BackupDirectory).Path
$taskProfileRoot = Split-Path -Parent $taskProfilePath
$taskIconRoot = Join-Path $taskProfileRoot 'icons'
if (-not (Test-Path -LiteralPath $taskIconRoot -PathType Container)) { throw 'Icon directory is missing' }
$taskRaw = Get-Content -LiteralPath $taskProfilePath -Raw -Encoding UTF8 | ConvertFrom-Json
$taskMissing = @($taskRaw.boxes | ForEach-Object {
    @($_.items) + @($_.tabs | ForEach-Object { $_.items })
} | Where-Object {
    $_ -and $_.type -eq 4 -and $_.targetPath -like '::*' -and $_.iconCachePath -and
    -not (Test-Path -LiteralPath $_.iconCachePath -PathType Leaf)
})
if (-not $taskMissing.Count) { Write-Output 'No missing Shell icons'; return }
Add-Type -AssemblyName System.Drawing
Add-Type -ReferencedAssemblies @([System.Drawing.Icon].Assembly.Location, [System.Drawing.Size].Assembly.Location) -TypeDefinition @'
using System;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
public static class DesktopBoxShellIconRepair {
    [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)]
    struct SHFILEINFO {
        public IntPtr hIcon;
        public int iIcon;
        public uint dwAttributes;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst=260)] public string szDisplayName;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst=80)] public string szTypeName;
    }
    [ComImport, Guid("46EB5926-582E-4017-9FDF-E8998DAA0950"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IImageList {
        [PreserveSig] int Add(IntPtr bitmap, IntPtr mask, out int index);
        [PreserveSig] int ReplaceIcon(int index, IntPtr icon, out int result);
        [PreserveSig] int SetOverlayImage(int index, int overlay);
        [PreserveSig] int Replace(int index, IntPtr bitmap, IntPtr mask);
        [PreserveSig] int AddMasked(IntPtr bitmap, uint color, out int index);
        [PreserveSig] int Draw(IntPtr parameters);
        [PreserveSig] int Remove(int index);
        [PreserveSig] int GetIcon(int index, uint flags, out IntPtr icon);
    }
    [DllImport("shell32.dll", CharSet=CharSet.Unicode)]
    static extern int SHParseDisplayName(string name, IntPtr context, out IntPtr pidl, uint attrs, out uint attrsOut);
    [DllImport("shell32.dll", CharSet=CharSet.Unicode)]
    static extern IntPtr SHGetFileInfoW(IntPtr pidl, uint attrs, out SHFILEINFO info, uint size, uint flags);
    [DllImport("shell32.dll", EntryPoint="#727")]
    static extern int SHGetImageList(int imageList, ref Guid iid, [MarshalAs(UnmanagedType.Interface)] out IImageList result);
    [DllImport("user32.dll")] static extern bool DestroyIcon(IntPtr icon);
    public static void Save(string parsingName, string destination) {
        IntPtr pidl = IntPtr.Zero;
        IntPtr icon = IntPtr.Zero;
        IImageList images = null;
        try {
            uint attrs;
            Marshal.ThrowExceptionForHR(SHParseDisplayName(parsingName, IntPtr.Zero, out pidl, 0, out attrs));
            SHFILEINFO info;
            // PIDL and SYSICONINDEX: works for virtual desktop namespace objects too.
            if (SHGetFileInfoW(pidl, 0, out info, (uint)Marshal.SizeOf(typeof(SHFILEINFO)), 0x8 | 0x4000) == IntPtr.Zero)
                throw new InvalidOperationException("Cannot resolve Shell icon index");
            Guid iid = typeof(IImageList).GUID;
            int hr = SHGetImageList(4, ref iid, out images);
            if (hr >= 0 && images != null) hr = images.GetIcon(info.iIcon, 1, out icon);
            if (icon == IntPtr.Zero) {
                if (SHGetFileInfoW(pidl, 0, out info, (uint)Marshal.SizeOf(typeof(SHFILEINFO)), 0x8 | 0x100) == IntPtr.Zero)
                    throw new InvalidOperationException("Cannot extract Shell icon");
                icon = info.hIcon;
            }
            if (icon == IntPtr.Zero) throw new InvalidOperationException("Shell returned an empty icon");
            using (Icon borrowed = Icon.FromHandle(icon))
            using (Bitmap bitmap = borrowed.ToBitmap()) bitmap.Save(destination, ImageFormat.Png);
        } finally {
            if (icon != IntPtr.Zero) DestroyIcon(icon);
            if (images != null) Marshal.ReleaseComObject(images);
            if (pidl != IntPtr.Zero) Marshal.FreeCoTaskMem(pidl);
        }
    }
}
'@
$taskRepaired = @{}
foreach ($taskItem in $taskMissing) {
    $taskName = 'shell-' + ([guid]$taskItem.id).ToString('N') + '.png'
    $taskDestination = Join-Path $taskIconRoot $taskName
    if (Test-Path -LiteralPath $taskDestination) {
        # A prior extraction may have succeeded before the profile transaction.
        $taskImage = [System.Drawing.Image]::FromFile($taskDestination)
        try {
            if ($taskImage.Width -lt 16 -or $taskImage.Height -lt 16) { throw 'Invalid cached Shell icon' }
        } finally { $taskImage.Dispose() }
    } else {
        [DesktopBoxShellIconRepair]::Save($taskItem.targetPath, $taskDestination)
    }
    $taskRepaired[[string]$taskItem.id] = $taskDestination
}
# Never externally change a live profile: the application protects against that.
Start-Sleep -Milliseconds 800
$taskProcesses = @(Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -eq $taskApplicationPath })
foreach ($taskProcess in $taskProcesses) { Stop-Process -Id $taskProcess.ProcessId }
$taskBackup = Join-Path $taskBackupPath ('slint-before-icon-repair-' + [guid]::NewGuid().ToString('N') + '.json')
Copy-Item -LiteralPath $taskProfilePath -Destination $taskBackup
try {
    # Reread after stopping so recent user layout changes survive the repair.
    $taskRaw = Get-Content -LiteralPath $taskProfilePath -Raw -Encoding UTF8 | ConvertFrom-Json
    foreach ($taskBox in $taskRaw.boxes) {
        foreach ($taskItem in @($taskBox.items) + @($taskBox.tabs | ForEach-Object { $_.items })) {
            if ($taskItem -and $taskRepaired.ContainsKey([string]$taskItem.id)) {
                $taskItem.iconCachePath = $taskRepaired[[string]$taskItem.id]
            }
        }
    }
    $taskStage = Join-Path $taskProfileRoot ('icon-repair-' + [guid]::NewGuid().ToString('N') + '.tmp')
    [IO.File]::WriteAllText($taskStage, ($taskRaw | ConvertTo-Json -Depth 100), [Text.UTF8Encoding]::new($false))
    $null = Get-Content -LiteralPath $taskStage -Raw -Encoding UTF8 | ConvertFrom-Json
    # ReplaceFile requires its transaction backup on the same volume.
    [IO.File]::Replace($taskStage, $taskProfilePath, ($taskStage + '.bak'))
    $taskProcess = Start-Process -FilePath $taskApplicationPath -WorkingDirectory (Split-Path -Parent $taskApplicationPath) -WindowStyle Hidden -PassThru `
        -RedirectStandardOutput (Join-Path $taskProfileRoot 'runtime.out.log') -RedirectStandardError (Join-Path $taskProfileRoot 'runtime.err.log')
    Start-Sleep -Seconds 3
    $taskProcess.Refresh()
    if ($taskProcess.HasExited) { throw 'Repaired application failed to stay running' }
    [pscustomobject]@{repaired_icons=$taskRepaired.Count; process_id=$taskProcess.Id; backup=$taskBackup} | ConvertTo-Json
} catch {
    Copy-Item -LiteralPath $taskBackup -Destination $taskProfilePath -Force
    Start-Process -FilePath $taskApplicationPath -WorkingDirectory (Split-Path -Parent $taskApplicationPath) -WindowStyle Hidden
    throw
}
