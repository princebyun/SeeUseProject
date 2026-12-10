<#
.SYNOPSIS
  Single-source version bump & consistency checker for UsagePulse (XS-6).
.DESCRIPTION
  Updates or checks all 4 version locations in lockstep:
    1. apps/windows/package.json                ("version")
    2. apps/windows/src-tauri/Cargo.toml        ([package] version)
    3. apps/windows/src-tauri/Cargo.lock        (usagepulse-windows version)
    4. apps/android/app/build.gradle.kts        (versionName & versionCode)
.EXAMPLE
  .\scripts\bump-version.ps1 -Check
  .\scripts\bump-version.ps1 -Version 0.2.11
  .\scripts\bump-version.ps1 -Version 0.2.11 -AndroidVersionCode 13
#>
[CmdletBinding()]
param(
    [string]$Version,
    [int]$AndroidVersionCode = 0,
    [switch]$Check
)

$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
$pkgPath = Join-Path $repoRoot "apps\windows\package.json"
$cargoTomlPath = Join-Path $repoRoot "apps\windows\src-tauri\Cargo.toml"
$cargoLockPath = Join-Path $repoRoot "apps\windows\src-tauri\Cargo.lock"
$gradlePath = Join-Path $repoRoot "apps\android\app\build.gradle.kts"

function Read-CurrentVersions {
    $pkg = [regex]::Match((Get-Content -Raw $pkgPath), '"version"\s*:\s*"([^"]+)"').Groups[1].Value
    $cargo = [regex]::Match((Get-Content -Raw $cargoTomlPath), '(?m)^name\s*=\s*"usagepulse-windows"\r?\nversion\s*=\s*"([^"]+)"').Groups[1].Value
    $lock = [regex]::Match((Get-Content -Raw $cargoLockPath), '(?m)^name\s*=\s*"usagepulse-windows"\r?\nversion\s*=\s*"([^"]+)"').Groups[1].Value
    $gradleRaw = Get-Content -Raw $gradlePath
    $gradleName = [regex]::Match($gradleRaw, 'versionName\s*=\s*"([^"]+)"').Groups[1].Value
    $gradleCode = [int]([regex]::Match($gradleRaw, 'versionCode\s*=\s*(\d+)').Groups[1].Value)
    return [pscustomobject]@{
        PackageJson = $pkg
        CargoToml   = $cargo
        CargoLock   = $lock
        GradleName  = $gradleName
        GradleCode  = $gradleCode
    }
}

function Write-Utf8NoBom([string]$Path, [string]$Content) {
    $utf8 = New-Object System.Text.UTF8Encoding($false)
    [System.IO.File]::WriteAllText($Path, $Content, $utf8)
}

$cur = Read-CurrentVersions

if ($Check) {
    $all = @(@($cur.PackageJson, $cur.CargoToml, $cur.CargoLock, $cur.GradleName) | Select-Object -Unique)
    if ($all.Count -ne 1 -or [string]::IsNullOrWhiteSpace($all[0])) {
        Write-Error ("Version mismatch detected: " + ($cur | ConvertTo-Json -Compress))
        exit 1
    }
    Write-Output "OK: all 4 version files match v$($all[0]) (Android versionCode=$($cur.GradleCode))"
    exit 0
}

if ([string]::IsNullOrWhiteSpace($Version) -or $Version -notmatch '^\d+\.\d+\.\d+$') {
    Write-Error "Provide a valid SemVer -Version (e.g. 0.2.11) or pass -Check."
    exit 1
}

$nextCode = if ($AndroidVersionCode -gt 0) { $AndroidVersionCode } else { $cur.GradleCode + 1 }

# 1. apps/windows/package.json
$pkgRaw = Get-Content -Raw $pkgPath
$pkgNew = [regex]::Replace($pkgRaw, '("version"\s*:\s*")[^"]+(")', "`${1}$Version`${2}", 1)
Write-Utf8NoBom $pkgPath $pkgNew

# 2. apps/windows/src-tauri/Cargo.toml
$cargoRaw = Get-Content -Raw $cargoTomlPath
$cargoNew = [regex]::Replace($cargoRaw, '(?m)(^name\s*=\s*"usagepulse-windows"\r?\nversion\s*=\s*")[^"]+(")', "`${1}$Version`${2}", 1)
Write-Utf8NoBom $cargoTomlPath $cargoNew

# 3. apps/windows/src-tauri/Cargo.lock
$lockRaw = Get-Content -Raw $cargoLockPath
$lockNew = [regex]::Replace($lockRaw, '(?m)(^name\s*=\s*"usagepulse-windows"\r?\nversion\s*=\s*")[^"]+(")', "`${1}$Version`${2}", 1)
Write-Utf8NoBom $cargoLockPath $lockNew

# 4. apps/android/app/build.gradle.kts
$gradleRaw = Get-Content -Raw $gradlePath
$gradleNew = [regex]::Replace($gradleRaw, '(versionCode\s*=\s*)\d+', "`${1}$nextCode", 1)
$gradleNew = [regex]::Replace($gradleNew, '(versionName\s*=\s*")[^"]+(")', "`${1}$Version`${2}", 1)
Write-Utf8NoBom $gradlePath $gradleNew

$after = Read-CurrentVersions
Write-Output "Bumped UsagePulse: v$($cur.PackageJson) (code $($cur.GradleCode)) -> v$($after.PackageJson) (code $($after.GradleCode))"
