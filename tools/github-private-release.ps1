[CmdletBinding()]
param(
    [ValidateSet('Inspect', 'Publish', 'Verify')][string]$Mode = 'Inspect',
    [string]$Tag = 'slint-v0.3.3',
    [string]$NotesFile,
    [string[]]$Assets
)
$ErrorActionPreference = 'Stop'
$taskRepository = 'accoutmissing/desktopbox-windows11'
$taskRepoRoot = Split-Path -Parent $PSScriptRoot
$taskApiBase = "https://api.github.com/repos/$taskRepository"
$env:GIT_TERMINAL_PROMPT = '0'
Push-Location $taskRepoRoot
try {
    $taskOrigin = git remote get-url origin
    if ($LASTEXITCODE -ne 0 -or $taskOrigin -ne "https://github.com/$taskRepository.git") {
        throw 'origin does not match the authorized private repository.'
    }
    # Keep the credential in process memory only. Never print it or place it in
    # command-line arguments, source files, logs, or release notes.
    $taskCredentialProcess = [Diagnostics.ProcessStartInfo]::new()
    $taskCredentialProcess.FileName = (Get-Command git -CommandType Application | Select-Object -First 1).Source
    $taskCredentialProcess.Arguments = 'credential fill'
    $taskCredentialProcess.WorkingDirectory = $taskRepoRoot
    $taskCredentialProcess.UseShellExecute = $false
    $taskCredentialProcess.CreateNoWindow = $true
    $taskCredentialProcess.RedirectStandardInput = $true
    $taskCredentialProcess.RedirectStandardOutput = $true
    $taskCredentialProcess.RedirectStandardError = $true
    $taskCredentialProcess.Environment['GCM_INTERACTIVE'] = 'Never'
    $taskCredentialProcess.Environment['GIT_TERMINAL_PROMPT'] = '0'
    $taskCredentialReader = [Diagnostics.Process]::Start($taskCredentialProcess)
    try {
        $taskCredentialReader.StandardInput.Write("protocol=https`nhost=github.com`n`n")
        $taskCredentialReader.StandardInput.Close()
        $taskCredentialRead = $taskCredentialReader.StandardOutput.ReadToEndAsync()
        $taskCredentialError = $taskCredentialReader.StandardError.ReadToEndAsync()
        if (-not $taskCredentialReader.WaitForExit(30000)) {
            $taskCredentialReader.Kill()
            throw 'Git credential lookup timed out; sign in locally, not in chat.'
        }
        if ($taskCredentialReader.ExitCode -ne 0) { throw 'GitHub credential unavailable; sign in using Git locally, not in chat.' }
        $taskCredentialLines = $taskCredentialRead.Result -split "`n"
    } finally { $taskCredentialReader.Dispose() }
    $taskSecretLine = $taskCredentialLines | Where-Object { $_.StartsWith('password=') } | Select-Object -First 1
    if (-not $taskSecretLine) { throw 'No GitHub credential was returned.' }
    $taskHeaders = @{
        Authorization = 'Bearer ' + $taskSecretLine.Substring(9).TrimEnd("`r")
        Accept = 'application/vnd.github+json'
        'X-GitHub-Api-Version' = '2026-03-10'
        'User-Agent' = 'DesktopBox-private-release'
    }
    $taskSecretLine = $null
    $taskCredentialLines = $null
    $taskCredentialRead = $null
    $taskCredentialError = $null

    function Invoke-TaskGitHub {
        param([string]$Uri, [string]$Method = 'Get', $Body, [string]$File)
        $taskUri = [Uri]$Uri
        if ($taskUri.Scheme -ne 'https' -or $taskUri.Host -notin @('api.github.com', 'uploads.github.com') -or
            ($taskUri.AbsolutePath -ne "/repos/$taskRepository" -and
             -not $taskUri.AbsolutePath.StartsWith("/repos/$taskRepository/"))) {
            throw 'Refusing to send credentials outside this GitHub repository.'
        }
        try {
            $taskRequest = @{ Uri = $Uri; Headers = $taskHeaders; Method = $Method; TimeoutSec = 180 }
            if ($File) {
                $taskRequest.InFile = $File
                $taskRequest.ContentType = 'application/octet-stream'
            } elseif ($null -ne $Body) {
                $taskRequest.Body = [Text.Encoding]::UTF8.GetBytes(($Body | ConvertTo-Json -Depth 8))
                $taskRequest.ContentType = 'application/json; charset=utf-8'
            }
            Invoke-RestMethod @taskRequest
        } catch {
            # Deliberately omit the request/exception dump, which could contain
            # headers. A status code is sufficient for local authentication QA.
            $taskStatus = if ($_.Exception.Response) { [int]$_.Exception.Response.StatusCode } else { 'network' }
            throw "GitHub request failed ($taskStatus): $Method $($taskUri.AbsolutePath)"
        }
    }

    # Validate privacy and write permission before even creating a draft.
    $taskRepo = Invoke-TaskGitHub -Uri $taskApiBase
    if (-not $taskRepo.private -or -not $taskRepo.permissions.push) {
        throw 'The repository must remain private and this credential must have push permission.'
    }
    if ($Mode -eq 'Inspect') {
        $taskReleases = @(Invoke-TaskGitHub -Uri "$taskApiBase/releases?per_page=100")
        [pscustomobject]@{
            repository = $taskRepo.full_name; private = $taskRepo.private
            push_permission = $taskRepo.permissions.push; releases = @($taskReleases | Where-Object tag_name | Select-Object tag_name, draft, prerelease, html_url)
        } | ConvertTo-Json -Depth 5
        return
    }

    if ($Mode -eq 'Publish') {
        if (-not $NotesFile -or -not $Assets -or -not (Test-Path -LiteralPath $NotesFile)) {
            throw 'Publishing requires release notes and explicit asset paths.'
        }
        $taskDirty = git status --porcelain
        if ($taskDirty) { throw 'Commit all source changes before publishing.' }
        $taskHead = git rev-parse HEAD
        $taskTagCommit = git rev-parse "$Tag^{commit}"
        if ($LASTEXITCODE -ne 0 -or $taskTagCommit -ne $taskHead) { throw 'Release tag must point at the current source commit.' }
        $taskRemoteTag = Invoke-TaskGitHub -Uri "$taskApiBase/git/ref/tags/$Tag"
        if ($taskRemoteTag.object.type -eq 'tag') {
            $taskRemoteObject = Invoke-TaskGitHub -Uri "$taskApiBase/git/tags/$($taskRemoteTag.object.sha)"
            $taskRemoteCommit = $taskRemoteObject.object.sha
        } else { $taskRemoteCommit = $taskRemoteTag.object.sha }
        if ($taskRemoteCommit -ne $taskHead) { throw 'Remote tag does not match the packaged source commit.' }
        $taskPaths = @($Assets | ForEach-Object { (Resolve-Path -LiteralPath $_).Path })
        if (@($taskPaths | ForEach-Object { Split-Path -Leaf $_ } | Select-Object -Unique).Count -ne $taskPaths.Count) {
            throw 'Asset filenames must be unique.'
        }
        $taskExisting = @(Invoke-TaskGitHub -Uri "$taskApiBase/releases?per_page=100") | Where-Object { $_.tag_name -eq $Tag }
        if ($taskExisting) { throw 'This release already exists; refusing to replace its assets.' }
        $taskRelease = Invoke-TaskGitHub -Uri "$taskApiBase/releases" -Method Post -Body @{
            tag_name = $Tag; target_commitish = $taskHead; name = 'DesktopBox Slint 0.3.3 Preview (Windows x64)'
            body = Get-Content -LiteralPath $NotesFile -Raw -Encoding UTF8
            draft = $true; prerelease = $true; make_latest = 'false'
        }
        Write-Host "Created draft release $($taskRelease.id)."
        foreach ($taskAssetPath in $taskPaths) {
            $taskAssetName = Split-Path -Leaf $taskAssetPath
            $taskUploadUri = "https://uploads.github.com/repos/$taskRepository/releases/$($taskRelease.id)/assets?name=$([Uri]::EscapeDataString($taskAssetName))"
            $taskAsset = Invoke-TaskGitHub -Uri $taskUploadUri -Method Post -File $taskAssetPath
            $taskExpectedDigest = 'sha256:' + (Get-FileHash -LiteralPath $taskAssetPath -Algorithm SHA256).Hash.ToLowerInvariant()
            if ($taskAsset.state -ne 'uploaded' -or $taskAsset.size -ne (Get-Item -LiteralPath $taskAssetPath).Length -or
                $taskAsset.digest -ne $taskExpectedDigest) { throw 'Uploaded asset did not match the local installer/checksum.' }
            Write-Host "Verified uploaded asset: $taskAssetName ($($taskAsset.size) bytes)."
        }
        $null = Invoke-TaskGitHub -Uri "$taskApiBase/releases/$($taskRelease.id)" -Method Patch -Body @{
            draft = $false; prerelease = $true; make_latest = 'false'
        }
    }
    $taskVerified = Invoke-TaskGitHub -Uri "$taskApiBase/releases/tags/$Tag"
    [pscustomobject]@{
        repository = $taskRepo.full_name; private = $taskRepo.private; url = $taskVerified.html_url
        tag = $taskVerified.tag_name; draft = $taskVerified.draft; prerelease = $taskVerified.prerelease
        assets = @($taskVerified.assets | Select-Object name, size, state, digest, browser_download_url)
    } | ConvertTo-Json -Depth 5
} finally {
    $taskHeaders = $null
    $taskCredentialLines = $null
    $taskSecretLine = $null
    $taskCredentialRead = $null
    $taskCredentialError = $null
    Pop-Location
}
