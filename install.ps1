# Installer for share-lan (share-lan) - Windows PowerShell.
# Downloads the prebuilt binary from the latest GitHub release. No Python, no
# compiler, no package manager needed.
#
#   powershell -ExecutionPolicy ByPass -c "irm https://raw.githubusercontent.com/harizinside/share-lan/main/install.ps1 | iex"
#
# Set $env:SHARELAN_VERSION (e.g. v0.1.0-rc.1) to install a specific release.

$ErrorActionPreference = "Stop"

$Repo = "harizinside/share-lan"
$InstallDir = Join-Path $env:LOCALAPPDATA "sharelan"
$OldDir = Join-Path $env:LOCALAPPDATA "lanshare"
$BinDir = Join-Path $InstallDir "bin"

# throw, not exit: under "irm | iex" exit would close the user's own window.
function Fail($Message) {
    throw "sharelan was not installed: $Message"
}

switch ($env:PROCESSOR_ARCHITECTURE) {
    "AMD64" { $Asset = "sharelan-windows-x86_64.exe" }
    "ARM64" { $Asset = "sharelan-windows-x86_64.exe" }  # Windows on ARM runs x64 programs
    default { Fail "This architecture ($env:PROCESSOR_ARCHITECTURE) is not supported." }
}

$Version = $env:SHARELAN_VERSION
if ($Version) {
    $Base = "https://github.com/$Repo/releases/download/$Version"
    Write-Host "-> Downloading sharelan $Version ($Asset)..."
} else {
    $Base = "https://github.com/$Repo/releases/latest/download"
    Write-Host "-> Downloading the latest sharelan ($Asset)..."
}
# Windows PowerShell 5.1: old TLS default, and the progress bar slows downloads badly.
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
$ProgressPreference = "SilentlyContinue"
$Tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("sharelan-" + [System.Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $Tmp | Out-Null
try {
    $Binary = Join-Path $Tmp $Asset
    $Sums = Join-Path $Tmp "SHA256SUMS"
    try {
        Invoke-WebRequest -UseBasicParsing -Uri "$Base/$Asset" -OutFile $Binary
        Invoke-WebRequest -UseBasicParsing -Uri "$Base/SHA256SUMS" -OutFile $Sums
    } catch {
        Fail "could not download from $Base - $($_.Exception.Message)"
    }

    $Expected = (Get-Content $Sums | Where-Object { $_ -match "\s\*?$([regex]::Escape($Asset))\s*$" } |
        ForEach-Object { ($_ -split "\s+")[0] } | Select-Object -First 1)
    if (-not $Expected) { Fail "$Asset is not listed in SHA256SUMS." }
    $Actual = (Get-FileHash -Algorithm SHA256 -Path $Binary).Hash.ToLower()
    if ($Actual -ne $Expected.ToLower()) {
        Fail "Checksum mismatch - the download was corrupted, nothing was installed."
    }
    Write-Host "-> Checksum verified." -ForegroundColor Green

    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    New-Item -ItemType Directory -Force -Path $BinDir | Out-Null
    Copy-Item -Force $Binary (Join-Path $BinDir "sharelan.exe")
} finally {
    Remove-Item -Recurse -Force $Tmp -ErrorAction SilentlyContinue
}

# The old Python install is replaced by the binary.
if (Test-Path $OldDir) {
    Write-Host "-> Removing the old Python installation..."
    Remove-Item -Recurse -Force $OldDir -ErrorAction SilentlyContinue
}

$OldBin = Join-Path $OldDir "bin"
$UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
$Entries = @($UserPath -split ";" | Where-Object { $_ -and $_ -ne $OldBin })
if ($Entries -notcontains $BinDir) {
    $Entries += $BinDir
    Write-Host ""
    Write-Host "  $BinDir was added to PATH. Open a new terminal for it to take effect."
}
$NewPath = $Entries -join ";"
if ($NewPath -ne $UserPath) {
    [Environment]::SetEnvironmentVariable("Path", $NewPath, "User")
}
$env:Path = "$env:Path;$BinDir"

Write-Host ""
Write-Host "sharelan installed at $BinDir\sharelan.exe" -ForegroundColor Green
Write-Host ""
Write-Host "  Try: sharelan --help (update: sharelan update)"
