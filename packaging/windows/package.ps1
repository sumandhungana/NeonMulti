
# Builds the package that Windows users install: neon, the runtime library and the part of
# llvm-mingw that neon needs, so that users do not have to install Rust or clang.
#
#   powershell -ExecutionPolicy Bypass -File packaging\windows\package.ps1
#
# Needs Rust (GNU toolchain) and llvm-mingw, as described in docs/getting-started.md.

param(
    # The folder of llvm-mingw. By default, the one that NEON_CLANG points into.
    [string] $Toolchain,
    # Where to write the package.
    [string] $Output = (Join-Path $env:LOCALAPPDATA 'neon-package')
)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path

if (-not $Toolchain) {
    $clang = $env:NEON_CLANG
    if (-not $clang) { $clang = [Environment]::GetEnvironmentVariable('NEON_CLANG', 'User') }
    if (-not $clang) { throw 'Set NEON_CLANG, or pass the folder of llvm-mingw as -Toolchain.' }
    $Toolchain = Split-Path (Split-Path $clang)
}
if (-not (Test-Path (Join-Path $Toolchain 'bin\ld.lld.exe'))) {
    throw "There is no llvm-mingw in $Toolchain."
}

$cargo = Get-Command cargo -ErrorAction SilentlyContinue
$cargo = if ($cargo) { $cargo.Source } else { Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe' }
Push-Location $root
try {
    & $cargo build --workspace --release --locked
    if ($LASTEXITCODE -ne 0) { throw 'The build failed.' }
    $metadata = & $cargo metadata --format-version 1 --no-deps --locked | ConvertFrom-Json
} finally {
    Pop-Location
}
$build = Join-Path $metadata.target_directory 'release'
$version = ($metadata.packages | Where-Object { $_.name -eq 'neon-cli' }).version
$name = "neon-$version-windows-x64"
$package = Join-Path $Output $name

# Only ever delete what an earlier run of this script created.
if (Test-Path $package) {
    if (-not (Test-Path (Join-Path $package 'install.ps1'))) { throw "$package is not a package." }
    Remove-Item -Recurse -Force $package
}

function Copy-Part([string] $From, [string] $To, [string[]] $Names) {
    New-Item -ItemType Directory -Force $To | Out-Null
    foreach ($file in $Names) {
        $found = @(Get-Item (Join-Path $From $file) -ErrorAction SilentlyContinue)
        if ($found.Count -eq 0) { throw "$file is missing in $From." }
        $found | Copy-Item -Destination $To
    }
}

Copy-Part $build (Join-Path $package 'bin') @('neon.exe', 'libneon_runtime.a')
Copy-Part $PSScriptRoot $package @('install.cmd', 'install.ps1', 'uninstall.cmd', 'uninstall.ps1', 'README.txt')
Copy-Part $root $package @('LICENSE')
Copy-Part (Join-Path $root 'examples') (Join-Path $package 'examples') @('Main.java', 'main.go')

$target = Join-Path $package 'toolchain'
Copy-Part $Toolchain $target @('LICENSE.TXT')
Copy-Part (Join-Path $Toolchain 'bin') (Join-Path $target 'bin') @(
    'clang.exe', 'clang-[0-9]*.exe', 'ld.lld.exe', 'libLLVM-*.dll', 'libclang-cpp.dll', 'libc++.dll',
    'libunwind.dll', 'x86_64-w64-windows-gnu.cfg', 'mingw32-common.cfg'
)
$libraries = @(
    'advapi32', 'dbghelp', 'kernel32', 'mingw32', 'mingwex', 'moldname', 'msvcrt', 'ntdll', 'shell32',
    'synchronization', 'unwind', 'user32', 'userenv', 'ws2_32'
) | ForEach-Object { "lib$_.a" }
$part = 'x86_64-w64-mingw32\lib'
Copy-Part (Join-Path $Toolchain $part) (Join-Path $target $part) (@('crt2.o', 'crtbegin.o', 'crtend.o') + $libraries)
$resources = (Get-Item (Join-Path $Toolchain 'lib\clang\*')).Name
$part = "lib\clang\$resources\lib\windows"
Copy-Part (Join-Path $Toolchain $part) (Join-Path $target $part) @('libclang_rt.builtins-x86_64.a')

# The package has to work where neither Rust nor clang exists.
$saved = @{}
foreach ($variable in 'PATH', 'NEON_CLANG', 'NEON_RUNTIME') {
    $saved[$variable] = [Environment]::GetEnvironmentVariable($variable)
}
try {
    $env:PATH = "$env:SystemRoot\System32"
    $env:NEON_CLANG = $null
    $env:NEON_RUNTIME = $null
    foreach ($example in 'Main.java', 'main.go') {
        $printed = & (Join-Path $package 'bin\neon.exe') run (Join-Path $package "examples\$example")
        if ($LASTEXITCODE -ne 0 -or -not $printed) { throw "The package does not work: $example" }
    }
} finally {
    foreach ($variable in $saved.Keys) {
        [Environment]::SetEnvironmentVariable($variable, $saved[$variable])
    }
}

$archive = "$package.zip"
if (Test-Path $archive) { Remove-Item -Force $archive }
Compress-Archive -Path $package -DestinationPath $archive
$size = [math]::Round((Get-Item $archive).Length / 1MB)
Write-Host "Created $archive ($size MB)"
