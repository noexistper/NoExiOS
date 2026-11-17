
$ErrorActionPreference = "Continue"

$ProjectPath = $PSScriptRoot
$IntervalSeconds = 30

Set-Location $ProjectPath

Write-Host "====================================="
Write-Host "       NoExiOS Auto Backup"
Write-Host "====================================="
Write-Host "Monitoring: $ProjectPath"
Write-Host "Interval: $IntervalSeconds seconds"
Write-Host "Press CTRL+C to stop."
Write-Host ""

while ($true) {
    try {
        git add -A

        $changes = git status --porcelain

        if ($changes) {
            $timestamp = Get-Date -Format "yyyy-MM-dd HH:mm:ss"

            git commit -m "Auto backup: $timestamp"

            if ($LASTEXITCODE -eq 0) {
                git push origin main

                if ($LASTEXITCODE -eq 0) {
                    Write-Host "[$timestamp] Backup successful." -ForegroundColor Green
                }
                else {
                    Write-Host "Push failed. Will retry next cycle." -ForegroundColor Red
                }
            }
        }
    }
    catch {
        Write-Host "Backup error: $_" -ForegroundColor Red
    }

    Start-Sleep -Seconds $IntervalSeconds
}
