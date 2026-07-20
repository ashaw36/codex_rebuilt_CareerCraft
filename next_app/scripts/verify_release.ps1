$ErrorActionPreference = "Stop"

$Root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
$ReleaseDir = Join-Path $Root "release\CareerCraftAgent-0.1.0-win64"
$Exe = Join-Path $ReleaseDir "CareerCraftAgent.exe"

$Required = @(
    $Exe,
    (Join-Path $ReleaseDir "_internal\prototype\ui-prototype.html"),
    (Join-Path $ReleaseDir "_internal\aiosqlite\__init__.py")
)

foreach ($Path in $Required) {
    if (-not (Test-Path -LiteralPath $Path)) {
        throw "Required release file is missing: $Path"
    }
}

$Process = Start-Process -FilePath $Exe -WorkingDirectory $env:TEMP -PassThru
try {
    $Deadline = (Get-Date).AddSeconds(25)
    do {
        Start-Sleep -Milliseconds 500
        $Process.Refresh()
        if ($Process.HasExited) {
            throw "Application exited during startup with code $($Process.ExitCode)"
        }
        $Title = $Process.MainWindowTitle
    } while ([string]::IsNullOrWhiteSpace($Title) -and (Get-Date) -lt $Deadline)

    if ($Title -ne "CareerCraft Agent") {
        throw "Unexpected startup window: '$Title'"
    }

    [pscustomobject]@{
        Pid = $Process.Id
        MainWindowTitle = $Title
        Responding = $Process.Responding
        StartupVerified = $true
    }
} finally {
    if (-not $Process.HasExited) {
        Stop-Process -Id $Process.Id -Force
    }
}
