$ErrorActionPreference = "Stop"

$Root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
$Source = Join-Path $Root "dist\CareerCraftAgentNext"
$ReleaseRoot = Join-Path $Root "release"
$ReleaseDir = Join-Path $ReleaseRoot "CareerCraftAgent-0.1.0-win64"
$ZipPath = Join-Path $ReleaseRoot "CareerCraftAgent-0.1.0-win64.zip"
$HashPath = "$ZipPath.sha256"

if (-not (Test-Path -LiteralPath (Join-Path $Source "CareerCraftAgentNext.exe"))) {
    throw "Build output not found. Run build.ps1 first."
}

New-Item -ItemType Directory -Force -Path $ReleaseRoot | Out-Null
if (Test-Path -LiteralPath $ReleaseDir) {
    Remove-Item -LiteralPath $ReleaseDir -Recurse -Force
}
if (Test-Path -LiteralPath $ZipPath) {
    Remove-Item -LiteralPath $ZipPath -Force
}

Copy-Item -LiteralPath $Source -Destination $ReleaseDir -Recurse
Rename-Item -LiteralPath (Join-Path $ReleaseDir "CareerCraftAgentNext.exe") `
    -NewName "CareerCraftAgent.exe"
Copy-Item -LiteralPath (Join-Path $Root "release-assets\Start CareerCraft.bat") `
    -Destination $ReleaseDir
Copy-Item -LiteralPath (Join-Path $Root "release-assets\README.txt") `
    -Destination $ReleaseDir

Push-Location $ReleaseRoot
try {
    tar -a -c -f (Split-Path -Leaf $ZipPath) (Split-Path -Leaf $ReleaseDir)
} finally {
    Pop-Location
}

$Hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $ZipPath).Hash.ToLowerInvariant()
Set-Content -LiteralPath $HashPath -Encoding ascii `
    -Value "$Hash  $(Split-Path -Leaf $ZipPath)"

$InstalledBytes = (Get-ChildItem -LiteralPath $ReleaseDir -Recurse -File |
    Measure-Object Length -Sum).Sum
$ZipBytes = (Get-Item -LiteralPath $ZipPath).Length

[pscustomobject]@{
    ReleaseDirectory = $ReleaseDir
    InstalledMB = [math]::Round($InstalledBytes / 1MB, 1)
    ZipPath = $ZipPath
    ZipMB = [math]::Round($ZipBytes / 1MB, 1)
    SHA256 = $Hash
}
