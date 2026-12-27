# Installs neon for the current user, without administrator rights: copies the package and
# adds its bin folder to the user's PATH. Running it again updates neon.

param(
    [string] $Destination = (Join-Path $env:LOCALAPPDATA 'Programs\Neon'),
    # Leaves PATH alone.
    [switch] $NoPath
)

$ErrorActionPreference = 'Stop'
$parts = 'bin', 'toolchain', 'examples', 'uninstall.cmd', 'uninstall.ps1', 'README.txt'
foreach ($part in $parts) {
    if (-not (Test-Path (Join-Path $PSScriptRoot $part))) {
        throw "The package is incomplete: $part is missing. Extract the whole zip file first."
    }
}

$program = Join-Path $Destination 'bin\neon.exe'
if (Test-Path $Destination) {
    $isEmpty = -not (Get-ChildItem -Force $Destination | Select-Object -First 1)
    if (-not $isEmpty -and -not (Test-Path $program)) {
        throw "$Destination contains something other than neon."
    }
}
Write-Host "Installing neon to $Destination ..."
New-Item -ItemType Directory -Force $Destination | Out-Null
foreach ($part in $parts) {
    $old = Join-Path $Destination $part
    if (Test-Path $old) { Remove-Item -Recurse -Force $old }
    Copy-Item -Recurse (Join-Path $PSScriptRoot $part) $Destination
}
# Windows marks downloaded files, which would show a warning for each program.
Get-ChildItem -Recurse -File $Destination | Unblock-File

if (-not $NoPath) {
    $bin = Join-Path $Destination 'bin'
    # Read and written without expanding variables such as %USERPROFILE% in it.
    $key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey('Environment')
    $path = [string] $key.GetValue('Path', '', 'DoNotExpandEnvironmentNames')
    if (($path -split ';') -notcontains $bin) {
        $path = (@($path.TrimEnd(';'), $bin) | Where-Object { $_ }) -join ';'
        $key.SetValue('Path', $path, 'ExpandString')
        # Setting any variable this way tells other programs about the change.
        [Environment]::SetEnvironmentVariable('NEON_INSTALLER', $null, 'User')
    }
    $key.Close()
}

& $program --version
if ($LASTEXITCODE -ne 0) { throw 'neon does not start.' }
Write-Host ''
Write-Host 'neon is installed. Open a NEW terminal and try:'
Write-Host "  neon run `"$(Join-Path $Destination 'examples\Main.java')`""
