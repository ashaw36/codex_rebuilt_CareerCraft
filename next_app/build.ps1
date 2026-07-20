$ErrorActionPreference = "Stop"
$ProjectRoot = Split-Path -Parent $MyInvocation.MyCommand.Path
$Python = Join-Path $ProjectRoot ".venv-win\Scripts\python.exe"

if (-not (Test-Path -LiteralPath $Python)) {
    Write-Host "Creating Windows virtual environment..."
    python -m venv (Join-Path $ProjectRoot ".venv-win")
}

& $Python -m pip install --upgrade pip
& $Python -m pip install -e "$ProjectRoot[packaging]"
& $Python (Join-Path $ProjectRoot "build.py") --clean

if ($LASTEXITCODE -ne 0) {
    throw "CareerCraftAgentNext build failed"
}

$Output = Join-Path $ProjectRoot "dist\CareerCraftAgentNext"
$Size = (Get-ChildItem -LiteralPath $Output -Recurse -File | Measure-Object Length -Sum).Sum
Write-Host ("Build complete: {0:N1} MB installed footprint" -f ($Size / 1MB))
Write-Host $Output
