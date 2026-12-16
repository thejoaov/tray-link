param(
    [Parameter(Mandatory)]
    [string] $Installer
)

$ErrorActionPreference = 'Stop'
$setup = (Resolve-Path -LiteralPath $Installer).Path
$scratch = Join-Path ([System.IO.Path]::GetTempPath()) "tray-link-qa-$([Guid]::NewGuid())"
$installed = Join-Path $scratch 'app'
$profile = Join-Path $scratch 'profile'
$project = Join-Path $scratch 'project'
$previousProfile = $env:TRAY_LINK_PREVIEW_CONFIG_DIR
New-Item -ItemType Directory -Path $profile, $project | Out-Null
try {
    $env:TRAY_LINK_PREVIEW_CONFIG_DIR = $profile
    $process = Start-Process -FilePath $setup -ArgumentList '/S', "/D=$installed" -Wait -PassThru
    if ($process.ExitCode -ne 0) {
        throw "The Tray Link installer exited with $($process.ExitCode)"
    }

    $desktop = Join-Path $installed 'tray-link.exe'
    $cli = Join-Path $installed 'tlink.exe'
    if (!(Test-Path -LiteralPath $desktop -PathType Leaf) -or !(Test-Path -LiteralPath $cli -PathType Leaf)) {
        throw 'The installer did not install both the desktop executable and tlink'
    }
    foreach ($resource in 'TrayLink.Fluent.exe', 'Microsoft.UI.Xaml.Controls.pri', 'TrayLink.Fluent.pri') {
        if (!(Test-Path -LiteralPath (Join-Path $installed "windows-ui/$resource") -PathType Leaf)) {
            throw "The installer did not install the Fluent UI resource $resource"
        }
    }

    & $cli add $project --name 'Packaged CLI'
    if ($LASTEXITCODE -ne 0) { throw 'The installed CLI could not add the test project' }
    $projects = & $cli list | Out-String
    if ($LASTEXITCODE -ne 0 -or !$projects.Contains('Packaged CLI')) {
        throw 'The installed CLI did not find the saved project'
    }
    Write-Output 'PASS the Windows installer deployed the desktop and CLI, and the CLI saved and retrieved a project'
} finally {
    $env:TRAY_LINK_PREVIEW_CONFIG_DIR = $previousProfile
}
