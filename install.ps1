# Installer for share·lan (share-lan) — Windows PowerShell.
# Downloads the prebuilt binary from the latest GitHub release. No Python, no
# compiler, no package manager needed.
#
#   powershell -ExecutionPolicy ByPass -c "irm https://raw.githubusercontent.com/harizinside/share-lan/main/install.ps1 | iex"

$ErrorActionPreference = "Stop"

$Repo = "harizinside/share-lan"
$InstallDir = Join-Path $env:LOCALAPPDATA "sharelan"
$OldDir = Join-Path $env:LOCALAPPDATA "lanshare"
$BinDir = Join-Path $InstallDir "bin"

function Fail($Message) {
    Write-Host "✗ $Message" -ForegroundColor Red
    exit 1
}

switch ($env:PROCESSOR_ARCHITECTURE) {
    "AMD64" { $Asset = "sharelan-windows-x86_64.exe" }
    "ARM64" { $Asset = "sharelan-windows-aarch64.exe" }
    "x86"   { $Asset = "sharelan-windows-i686.exe" }
    default { Fail "This architecture ($env:PROCESSOR_ARCHITECTURE) is not supported." }
}

Write-Host "-> Looking for the latest release…"
$Headers = @{ "User-Agent" = "sharelan-installer"; "Accept" = "application/vnd.github+json" }
$Tag = $null
try {
    $Releases = Invoke-RestMethod -Headers $Headers -Uri "https://api.github.com/repos/$Repo/releases?per_page=30"
    foreach ($Release in $Releases) {
        # Only the releases that ship a binary have a SHA256SUMS file.
        if ($Release.assets | Where-Object { $_.name -eq "SHA256SUMS" }) {
            $Tag = $Release.tag_name
            break
        }
    }
} catch {
    Fail "Could not reach GitHub: $($_.Exception.Message)"
}
if (-not $Tag) { Fail "No release with a downloadable binary was found yet." }

Write-Host "-> Downloading sharelan $Tag ($Asset)…"
$Base = "https://github.com/$Repo/releases/download/$Tag"
$Tmp = Join-Path ([System.IO.Path]::GetTempPath()) ("sharelan-" + [System.Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $Tmp | Out-Null
try {
    $Binary = Join-Path $Tmp $Asset
    $Sums = Join-Path $Tmp "SHA256SUMS"
    Invoke-WebRequest -Headers $Headers -Uri "$Base/$Asset" -OutFile $Binary
    Invoke-WebRequest -Headers $Headers -Uri "$Base/SHA256SUMS" -OutFile $Sums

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
    Write-Host "-> Removing the old Python installation…"
    Remove-Item -Recurse -Force $OldDir -ErrorAction SilentlyContinue
}
$OldBin = Join-Path $env:LOCALAPPDATA "lanshare\bin"
if (Test-Path $OldBin) {
    Remove-Item -Recurse -Force $OldBin -ErrorAction SilentlyContinue
}

$UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
if (($UserPath -split ";") -notcontains $BinDir) {
    [Environment]::SetEnvironmentVariable("Path", "$UserPath;$BinDir", "User")
    Write-Host ""
    Write-Host "  $BinDir was added to PATH. Open a new terminal for it to take effect."
}
$env:Path = "$env:Path;$BinDir"

Write-Host ""
Write-Host "sharelan installed at $BinDir\sharelan.exe" -ForegroundColor Green
Write-Host ""
Write-Host "  Try: sharelan --help (update: sharelan update)"
