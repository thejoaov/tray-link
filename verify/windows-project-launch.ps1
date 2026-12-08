param([string] $Tlink)

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
if (!$Tlink) {
    $manifest = Join-Path $root 'apps/cli-rust/Cargo.toml'
    $metadata = cargo metadata --no-deps --format-version 1 --manifest-path $manifest | ConvertFrom-Json
    cargo build --locked --manifest-path $manifest
    if ($LASTEXITCODE) { throw 'Could not build tlink' }
    $Tlink = Join-Path $metadata.target_directory 'debug/tlink-preview.exe'
}
$Tlink = (Resolve-Path -LiteralPath $Tlink).Path
$scratch = Join-Path $root ".100x/project-launch-$([Guid]::NewGuid().ToString('N'))"
$project = Join-Path $scratch ('projeto ' + [char]0xE7 + ' & files; 100%!')
$profile = Join-Path $scratch 'profile'
$shim = Join-Path $scratch 't3/bin'
New-Item -ItemType Directory -Path $project, $profile, $shim -Force | Out-Null
$saved = @{}
foreach ($name in 'TRAY_LINK_PREVIEW_CONFIG_DIR', 'TRAY_LINK_QA_DIR', 'T3CODE_HOME', 'Path') {
    $saved[$name] = [Environment]::GetEnvironmentVariable($name)
}
$env:TRAY_LINK_PREVIEW_CONFIG_DIR = $profile
$env:TRAY_LINK_QA_DIR = $scratch
$env:T3CODE_HOME = Join-Path $scratch 't3'
$env:Path = "$shim;$env:Path"

@'
param([string] $Name)
[IO.File]::WriteAllLines((Join-Path (Split-Path $PSScriptRoot) "$Name.txt"), @(
    (Get-Location).Path, [string][Console]::IsInputRedirected
))
'@ | Set-Content -LiteralPath (Join-Path $project 'probe.ps1') -Encoding Ascii
@'
@echo off
powershell.exe -NoProfile -File probe.ps1 %1
exit
'@ | Set-Content -LiteralPath (Join-Path $project 'probe.cmd') -Encoding Ascii
@'
@echo off
powershell.exe -NoProfile -File probe.ps1 t3-cwd
> "%TRAY_LINK_QA_DIR%\t3.txt" echo(%*
exit /b
'@ | Set-Content -LiteralPath (Join-Path $shim 't3.cmd') -Encoding Ascii

$configFile = Join-Path $profile 'config.json'
$config = @{
    projects = @(
        @{id = 'fixture'; name = 'Fixture'; path = $project}
        @{id = 'missing'; name = 'Missing'; path = (Join-Path $scratch 'missing')}
    )
    'user-preferences' = @{
        defaultAiTool = 't3'
        defaultTerminal = 'cmd.exe'
        customTerminals = @(
            @{name = 'CMD Probe'; command = 'cmd.exe'; flags = '/K .\probe.cmd cmd'}
            @{name = 'PowerShell Probe'; command = 'powershell.exe'; flags = '-NoProfile -File probe.ps1 powershell'}
            @{name = 'Terminal Probe'; command = 'wt.exe'; flags = 'cmd.exe /D /C .\probe.cmd wt'}
        )
    }
}
[IO.File]::WriteAllText($configFile, ($config | ConvertTo-Json -Depth 8))

$cases = @(
    @{name = 'cmd'; args = @('--terminal', 'cmd-probe'); command = 'cmd.exe'; kind = 'terminal'}
    @{name = 'powershell'; args = @('--terminal', 'powershell-probe'); command = 'powershell.exe'; kind = 'terminal'}
    @{name = 'wt'; args = @('--terminal', 'terminal-probe'); command = 'wt.exe'; kind = 'terminal'}
    @{name = 't3'; args = @('--ai'); command = 't3'; kind = 'aiTool'}
)
$failures = @()
try {
    foreach ($case in $cases) {
        $arguments = $case.args
        & $Tlink open fixture @arguments
        $status = $LASTEXITCODE
        $result = Join-Path $scratch "$($case.name).txt"
        $deadline = [DateTime]::UtcNow.AddSeconds(5)
        while (!(Test-Path -LiteralPath $result) -and $status -eq 0 -and [DateTime]::UtcNow -lt $deadline) {
            Start-Sleep -Milliseconds 100
        }
        $actual = @(if (Test-Path -LiteralPath $result) { Get-Content -LiteralPath $result -Encoding UTF8 })
        $last = (Get-Content -LiteralPath $configFile -Raw -Encoding UTF8 | ConvertFrom-Json).projects[0].lastOpenedTool
        $expected = if ($case.name -eq 't3') { 'app' } else { $project }
        $extra = if ($case.name -eq 't3') {
            $cwd = Join-Path $scratch 't3-cwd.txt'
            (Test-Path -LiteralPath $cwd) -and (@(Get-Content -LiteralPath $cwd -Encoding UTF8)[0] -ceq $project)
        } else { $actual.Count -eq 2 -and $actual[1] -ceq 'False' }
        if ($status -ne 0 -or !$actual -or $actual[0] -cne $expected -or !$extra -or
            $last.type -ne $case.kind -or $last.command -ne $case.command) {
            $failures += $case.name
            Write-Output "FAIL $($case.name) (exit $status): expected '$expected', got '$($actual -join ' | ')'"
        } else {
            Write-Output "PASS $($case.name): $($actual -join ' | ')"
        }
    }
    $before = [IO.File]::ReadAllText($configFile)
    foreach ($option in '--terminal', '--ai') {
        & $Tlink open missing $option 2>$null | Out-Null
        if ($LASTEXITCODE -eq 0 -or [IO.File]::ReadAllText($configFile) -cne $before) {
            $failures += "missing $option"
            Write-Output "FAIL missing $option accepted or modified the profile"
        } else {
            Write-Output "PASS missing $option rejected with the profile intact"
        }
    }
} finally {
    foreach ($name in $saved.Keys) {
        [Environment]::SetEnvironmentVariable($name, $saved[$name])
    }
}
if ($failures.Count) { throw "Launch regressions: $($failures -join ', ')" }
