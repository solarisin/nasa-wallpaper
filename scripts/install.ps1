<#
.SYNOPSIS
    Installs or uninstalls nasa-wallpaper for the current Windows user.

.EXAMPLE
    irm https://github.com/solarisin/nasa-wallpaper/releases/latest/download/install.ps1 | iex

.EXAMPLE
    & ([scriptblock]::Create((irm https://github.com/solarisin/nasa-wallpaper/releases/latest/download/install.ps1))) -Version v2.1.3 -NoModifyPath

.EXAMPLE
    & ([scriptblock]::Create((irm https://github.com/solarisin/nasa-wallpaper/releases/latest/download/install.ps1))) -Uninstall
#>
[CmdletBinding()]
param(
    [string]$Version = $(if ($env:NASA_WALLPAPER_VERSION) { $env:NASA_WALLPAPER_VERSION } else { "latest" }),
    [string]$InstallDir = $(if ($env:NASA_WALLPAPER_INSTALL_DIR) { $env:NASA_WALLPAPER_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA "Programs\nasa-wallpaper" }),
    [string]$BaseUrl = $env:NASA_WALLPAPER_BASE_URL,
    [switch]$NoModifyPath,
    [switch]$Uninstall
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$Repo = "solarisin/nasa-wallpaper"
$BinaryName = "nasa-wallpaper.exe"

if (-not $NoModifyPath -and $env:NASA_WALLPAPER_NO_MODIFY_PATH -in @("1", "true", "TRUE")) {
    $NoModifyPath = $true
}

function Normalize-PathEntry {
    param([string]$Entry)
    if ([string]::IsNullOrWhiteSpace($Entry)) {
        return ""
    }
    return $Entry.Trim().TrimEnd('\')
}

function Update-UserPath {
    param(
        [string]$Directory,
        [switch]$Remove
    )

    $normalizedTarget = Normalize-PathEntry $Directory
    if (-not $normalizedTarget) {
        return
    }

    $currentUserPath = [Environment]::GetEnvironmentVariable("Path", "User")
    $entries = New-Object System.Collections.Generic.List[string]
    $found = $false

    if ($currentUserPath) {
        foreach ($part in ($currentUserPath -split ';')) {
            $trimmed = $part.Trim()
            if (-not $trimmed) {
                continue
            }
            if ((Normalize-PathEntry $trimmed).Equals($normalizedTarget, [System.StringComparison]::OrdinalIgnoreCase)) {
                $found = $true
                if (-not $Remove) {
                    $entries.Add($trimmed)
                }
            } else {
                $entries.Add($trimmed)
            }
        }
    }

    if ($Remove) {
        if ($found) {
            [Environment]::SetEnvironmentVariable("Path", ($entries -join ';'), "User")
            Write-Host "Removed '$Directory' from user PATH."
        }
        return
    }

    if (-not $found) {
        $entries.Add($Directory)
        [Environment]::SetEnvironmentVariable("Path", ($entries -join ';'), "User")
        Write-Host "Added '$Directory' to user PATH."
    }

    # Ensure the current PowerShell session can invoke nasa-wallpaper immediately.
    $sessionHasDir = $false
    foreach ($part in ($env:Path -split ';')) {
        if ((Normalize-PathEntry $part).Equals($normalizedTarget, [System.StringComparison]::OrdinalIgnoreCase)) {
            $sessionHasDir = $true
            break
        }
    }
    if (-not $sessionHasDir) {
        $env:Path = "$Directory;$env:Path"
    }
}

function Get-TargetAssetName {
    $arch = $null
    try {
        $arch = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString()
    } catch {
        $arch = $null
    }

    if (-not $arch) {
        if ($env:PROCESSOR_ARCHITEW6432) {
            $arch = $env:PROCESSOR_ARCHITEW6432
        } else {
            $arch = $env:PROCESSOR_ARCHITECTURE
        }
    }

    switch ($arch.ToUpperInvariant()) {
        "AMD64" { return "nasa-wallpaper-Windows-x86_64.zip" }
        "X64"   { return "nasa-wallpaper-Windows-x86_64.zip" }
        "ARM64" { return "nasa-wallpaper-Windows-aarch64.zip" }
        "X86"   { return "nasa-wallpaper-Windows-i686.zip" }
        default {
            throw "Unsupported Windows architecture '$arch'. You can build from source with: cargo install nasa-wallpaper"
        }
    }
}

function Download-Asset {
    param(
        [string]$Url,
        [string]$Destination
    )

    $uri = [Uri]$Url
    if ($uri.IsFile) {
        if (-not (Test-Path -LiteralPath $uri.LocalPath)) {
            throw "Local file not found: $($uri.LocalPath)"
        }
        Copy-Item -LiteralPath $uri.LocalPath -Destination $Destination -Force
        return
    }

    try {
        [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
    } catch {
        # PowerShell 7+ manages TLS automatically.
    }

    $iwrParams = @{
        Uri     = $Url
        OutFile = $Destination
    }
    if ($PSVersionTable.PSVersion.Major -lt 6) {
        $iwrParams["UseBasicParsing"] = $true
    }
    Invoke-WebRequest @iwrParams
}

function Get-ExpectedChecksum {
    param(
        [string]$ChecksumsPath,
        [string]$AssetName
    )

    foreach ($line in (Get-Content -LiteralPath $ChecksumsPath)) {
        $trimmed = $line.Trim()
        if (-not $trimmed) {
            continue
        }
        if ($trimmed -match '^([0-9a-fA-F]{64})\s+\*?(.+)$') {
            $hash = $Matches[1].ToLowerInvariant()
            $file = $Matches[2].Trim()
            if ($file.Equals($AssetName, [System.StringComparison]::OrdinalIgnoreCase)) {
                return $hash
            }
        }
    }
    throw "No SHA-256 checksum entry found for '$AssetName' in SHA256SUMS.txt."
}

if ($Uninstall) {
    $exePath = Join-Path $InstallDir $BinaryName
    if (Test-Path -LiteralPath $exePath) {
        Remove-Item -LiteralPath $exePath -Force
        Write-Host "Removed '$exePath'."
    } else {
        Write-Host "'$exePath' is not installed."
    }

    if (Test-Path -LiteralPath $InstallDir) {
        $remaining = @(Get-ChildItem -LiteralPath $InstallDir -Force)
        if ($remaining.Count -eq 0) {
            Remove-Item -LiteralPath $InstallDir -Force
        }
    }

    if (-not $NoModifyPath) {
        Update-UserPath -Directory $InstallDir -Remove
    }

    Write-Host "Uninstall complete."
    return
}

$assetName = Get-TargetAssetName
if ([string]::IsNullOrWhiteSpace($BaseUrl)) {
    if ($Version -eq "latest") {
        $BaseUrl = "https://github.com/$Repo/releases/latest/download"
    } else {
        $BaseUrl = "https://github.com/$Repo/releases/download/$Version"
    }
}
$BaseUrl = $BaseUrl.TrimEnd('/')

$archiveUrl = "$BaseUrl/$assetName"
$checksumsUrl = "$BaseUrl/SHA256SUMS.txt"

$tempRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("nasa-wallpaper-install-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $tempRoot -Force | Out-Null

try {
    $zipPath = Join-Path $tempRoot $assetName
    $checksumsPath = Join-Path $tempRoot "SHA256SUMS.txt"
    $extractDir = Join-Path $tempRoot "extract"

    Write-Host "Downloading $assetName..."
    Download-Asset -Url $archiveUrl -Destination $zipPath

    Write-Host "Downloading SHA256SUMS.txt..."
    Download-Asset -Url $checksumsUrl -Destination $checksumsPath

    $expectedHash = Get-ExpectedChecksum -ChecksumsPath $checksumsPath -AssetName $assetName
    $actualHash = (Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($actualHash -ne $expectedHash) {
        throw "SHA-256 checksum mismatch for '$assetName'! Expected: $expectedHash, Actual: $actualHash"
    }
    Write-Host "Checksum verified ($actualHash)."

    Expand-Archive -LiteralPath $zipPath -DestinationPath $extractDir -Force
    $extractedExe = Join-Path $extractDir $BinaryName
    if (-not (Test-Path -LiteralPath $extractedExe)) {
        throw "Expected binary '$BinaryName' was not found in '$assetName'."
    }

    New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null
    $destExe = Join-Path $InstallDir $BinaryName
    try {
        Copy-Item -LiteralPath $extractedExe -Destination $destExe -Force
    } catch {
        throw "Failed to install '$destExe'. Ensure no running nasa-wallpaper.exe process is locking the file. Details: $_"
    }

    if (-not $NoModifyPath) {
        Update-UserPath -Directory $InstallDir
    }

    Write-Host "Installed nasa-wallpaper to '$destExe'."
    Write-Host "Run 'nasa-wallpaper --help' to get started."
} finally {
    if (Test-Path -LiteralPath $tempRoot) {
        Remove-Item -LiteralPath $tempRoot -Recurse -Force -ErrorAction SilentlyContinue
    }
}
