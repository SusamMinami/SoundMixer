param(
    [Parameter(ValueFromRemainingArguments = $true)]
    [string[]]$CargoArgs
)

$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path -Parent $PSScriptRoot
$localCargoHome = Join-Path $projectRoot 'node_modules\.cargo'
$localRustupHome = Join-Path $projectRoot 'node_modules\.rustup'
$cargo = Join-Path $localCargoHome 'bin\cargo.exe'

if (-not (Test-Path $cargo)) {
    throw "Local Rust toolchain not found. Run node_modules\rustup-init.exe first."
}

$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
if (-not (Test-Path $vswhere)) {
    throw 'Visual Studio Installer was not found.'
}

$installationPath = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (-not $installationPath) {
    throw 'Visual Studio C++ build tools are not installed.'
}

$vsDevCmd = Join-Path $installationPath 'Common7\Tools\VsDevCmd.bat'
$environmentLines = & $env:COMSPEC /d /s /c "`"$vsDevCmd`" -arch=x64 -host_arch=x64 >nul && set"
foreach ($line in $environmentLines) {
    $separator = $line.IndexOf('=')
    if ($separator -gt 0) {
        $name = $line.Substring(0, $separator)
        $value = $line.Substring($separator + 1)
        Set-Item -Path "Env:$name" -Value $value
    }
}

$sdkRoot = Join-Path $projectRoot '.tooling\windows-sdk'
if (-not (Test-Path $sdkRoot)) {
    $sdkRoot = Join-Path $projectRoot 'node_modules\windows-sdk'
}
$sdkCommon = Join-Path $sdkRoot 'common\c'
$sdkArch = Join-Path $sdkRoot 'x64\c'
if (Test-Path $sdkCommon) {
    $sdkInclude = Join-Path $sdkCommon 'Include\10.0.26100.0'
    $sdkLibraries = @(
        (Join-Path $sdkArch 'um\x64'),
        (Join-Path $sdkArch 'ucrt\x64')
    )
    $sdkBin = Join-Path $sdkCommon 'bin\10.0.26100.0\x64'
    $sdkHeaders = @(
        (Join-Path $sdkInclude 'shared'),
        (Join-Path $sdkInclude 'ucrt'),
        (Join-Path $sdkInclude 'um'),
        (Join-Path $sdkInclude 'winrt'),
        (Join-Path $sdkInclude 'cppwinrt')
    )
    $env:LIB = (($sdkLibraries + $env:LIB) -join ';')
    $env:INCLUDE = (($sdkHeaders + $env:INCLUDE) -join ';')
    $env:PATH = "$sdkBin;$env:PATH"
    $env:RC = Join-Path $sdkBin 'rc.exe'
}

$env:CARGO_HOME = $localCargoHome
$env:RUSTUP_HOME = $localRustupHome
& $cargo @CargoArgs
exit $LASTEXITCODE
