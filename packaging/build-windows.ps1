param(
    [switch]$DryRun
)

$ErrorActionPreference = "Stop"
$RootDir = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
$DistDir = Join-Path $RootDir "dist\windows"
$StageDir = Join-Path $DistDir "Rclash"

Write-Host "[Rclash Windows] Root: $RootDir"
if (-not $DryRun) {
    cargo build --locked --release --manifest-path (Join-Path $RootDir "Cargo.toml") -p rclash_app -p rclash_script_runner -p rclash_service
    if ($LASTEXITCODE -ne 0) { throw "Cargo build failed" }
}

if (Test-Path $StageDir) { Remove-Item -Recurse -Force $StageDir }
New-Item -ItemType Directory -Force -Path $StageDir | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $StageDir "sidecar") | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $StageDir "geodb") | Out-Null

if (-not $DryRun) {
    Copy-Item (Join-Path $RootDir "target\release\rclash_app.exe") (Join-Path $StageDir "rclash_app.exe")
    Copy-Item (Join-Path $RootDir "target\release\rclash_script_runner.exe") (Join-Path $StageDir "rclash_script_runner.exe")
    Copy-Item (Join-Path $RootDir "target\release\rclash_service.exe") (Join-Path $StageDir "rclash_service.exe")
}

if ($env:RCLASH_SIDECAR_MIHOMO -and (Test-Path $env:RCLASH_SIDECAR_MIHOMO)) {
    Copy-Item $env:RCLASH_SIDECAR_MIHOMO (Join-Path $StageDir "sidecar\mihomo.exe")
}

if ($env:RCLASH_SIDECAR_CLASH_RS -and (Test-Path $env:RCLASH_SIDECAR_CLASH_RS)) {
    Copy-Item $env:RCLASH_SIDECAR_CLASH_RS (Join-Path $StageDir "sidecar\clash-rs.exe")
}

if ($env:RCLASH_GEODB_DIR -and (Test-Path $env:RCLASH_GEODB_DIR)) {
    foreach ($f in @("Country.mmdb", "geoip.dat", "geosite.dat", "ASN.mmdb")) {
        $src = Join-Path $env:RCLASH_GEODB_DIR $f
        if (Test-Path $src) {
            Copy-Item $src (Join-Path $StageDir "geodb\$f")
        }
    }
}

if (-not $DryRun) {
    $ZipPath = Join-Path $DistDir "Rclash-windows-x86_64.zip"
    if (Test-Path $ZipPath) { Remove-Item -Force $ZipPath }
    Compress-Archive -Path "$StageDir\*" -DestinationPath $ZipPath
    Get-FileHash $ZipPath -Algorithm SHA256 | Format-List | Out-File (Join-Path $DistDir "SHA256SUMS.txt")
}

Write-Host "[Rclash Windows] Staged bundle at $StageDir"
