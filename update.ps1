# Update, build and launch the local Windows checkout.
# Requires PowerShell 7, Git and a working Rust/MSVC toolchain.
# No elevation, forced Git updates or automatic process termination.
[CmdletBinding()]
param(
    [switch]$NoLaunch
)

$ErrorActionPreference = 'Stop'
# Inspect native exit codes explicitly, including on PowerShell versions
# with PSNativeCommandUseErrorActionPreference enabled.
$PSNativeCommandUseErrorActionPreference = $false

$locationPushed = $false
try {
    if (-not $IsWindows -or $PSVersionTable.PSVersion.Major -lt 7) {
        throw 'Run this script in PowerShell 7 on Windows.'
    }

    Get-Command git, cargo -CommandType Application -ErrorAction Stop | Out-Null
    Push-Location -LiteralPath $PSScriptRoot
    $locationPushed = $true

    if (-not (Test-Path -LiteralPath '.git') -or
        -not (Test-Path -LiteralPath 'Cargo.toml' -PathType Leaf)) {
        throw 'Run the script from the root of the Inchception Git checkout.'
    }

    if (Get-Process -Name 'inchception', 'inchception-launcher' -ErrorAction SilentlyContinue) {
        throw 'Close Inchception and its launcher normally, then run the updater again.'
    }

    $branch = git branch --show-current
    if ($LASTEXITCODE -ne 0 -or $branch -ne 'main') {
        throw 'The updater expects the main branch. Switch branches manually if appropriate.'
    }

    $changes = git status --porcelain --untracked-files=normal
    if ($LASTEXITCODE -ne 0) {
        throw 'Could not check the Git working tree.'
    }
    if ($changes) {
        throw 'Local changes detected. Review git status and commit or stash your work before updating.'
    }

    Write-Host '[1/3] Updating from GitHub...' -ForegroundColor Cyan
    git pull --ff-only origin main
    if ($LASTEXITCODE -ne 0) {
        throw 'Git pull failed. No build or launch was attempted.'
    }

    $head = git rev-parse --short HEAD
    if ($LASTEXITCODE -ne 0) {
        throw 'Could not read the current Git commit.'
    }
    Write-Host "Source commit: $head"

    Write-Host '[2/3] Building release binaries...' -ForegroundColor Cyan
    $targetDir = Join-Path $PSScriptRoot 'target'
    cargo build --release --locked --bins --target-dir $targetDir
    if ($LASTEXITCODE -ne 0) {
        throw 'Cargo build failed. An older executable, if present, was not launched.'
    }

    $exe = Join-Path $targetDir 'release\inchception.exe'
    if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) {
        throw "Expected executable not found: $exe"
    }
    $fullHead = git rev-parse HEAD
    if ($LASTEXITCODE -ne 0) {
        throw 'Could not record the successful build commit.'
    }
    Set-Content -LiteralPath (Join-Path $targetDir 'inchception-built-commit') -Value $fullHead -NoNewline
    Write-Host "Build successful: $exe" -ForegroundColor Green

    if ($NoLaunch) {
        Write-Host '[3/3] Launch skipped (-NoLaunch).'
    } else {
        Write-Host '[3/3] Launching Inchception...' -ForegroundColor Cyan
        Start-Process -FilePath $exe -WorkingDirectory $PSScriptRoot
    }
} catch {
    [Console]::Error.WriteLine("Update stopped: $($_.Exception.Message)")
    exit 1
} finally {
    if ($locationPushed) {
        Pop-Location
    }
}
