# Removes neon and its entry in the user's PATH.

param([switch] $NoPath)

$ErrorActionPreference = 'Stop'
$folder = $PSScriptRoot
if (-not (Test-Path (Join-Path $folder 'bin\neon.exe'))) { throw "neon is not installed in $folder." }

if (-not $NoPath) {
    $bin = Join-Path $folder 'bin'
    $key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey('Environment')
    $path = [string] $key.GetValue('Path', '', 'DoNotExpandEnvironmentNames')
    $rest = ($path -split ';' | Where-Object { $_ -and $_ -ne $bin }) -join ';'
    if ($rest -ne $path) {
        $key.SetValue('Path', $rest, 'ExpandString')
        [Environment]::SetEnvironmentVariable('NEON_INSTALLER', $null, 'User')
    }
    $key.Close()
}

# Only what the installer put there. The scripts go last, since one of them is running.
foreach ($part in 'bin', 'toolchain', 'examples', 'README.txt', 'uninstall.ps1', 'uninstall.cmd') {
    $item = Join-Path $folder $part
    if (Test-Path $item) { Remove-Item -Recurse -Force $item }
}
Set-Location $env:TEMP
if (-not (Get-ChildItem -Force $folder | Select-Object -First 1)) {
    Remove-Item -Force $folder -ErrorAction SilentlyContinue
}
Write-Host 'neon is removed.'
