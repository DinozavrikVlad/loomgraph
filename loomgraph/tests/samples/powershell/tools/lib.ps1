function Write-Step {
    param([string]$Text)
    Write-Host $Text
}

class Installer {
    [void] Run() {
        Write-Step "run"
    }
}
