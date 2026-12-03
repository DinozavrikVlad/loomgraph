. $PSScriptRoot\lib.ps1

function Install-App {
    Write-Step "install"
    Test-Path "C:\x"
}

Install-App
& "$PSScriptRoot\cleanup.ps1"
