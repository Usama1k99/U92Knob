#Requires -Version 5.1
<#
.SYNOPSIS
    Installs SonarKnob as a background "service" using a logon Scheduled Task.

.DESCRIPTION
    A real session-0 Windows Service cannot install a low-level keyboard hook for the
    interactive desktop (input events never reach session 0), so the volume knob would
    do nothing. The supported way to run an input-hook app unattended is a logon task
    that runs in the user's *interactive* session with highest privileges. This script
    registers exactly that: it auto-starts SonarKnob at logon, hidden, and restarts it
    on failure.

    Run it from the project folder. It self-elevates (UAC) because registering a
    highest-privileges task requires administrator rights.

.PARAMETER TaskName
    Name of the scheduled task. Default: SonarKnob.
#>
[CmdletBinding()]
param(
    [string]$TaskName = "SonarKnob"
)

$ErrorActionPreference = "Stop"

# --- self-elevate if not running as administrator ---
$identity  = [Security.Principal.WindowsIdentity]::GetCurrent()
$principal = New-Object Security.Principal.WindowsPrincipal($identity)
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    Write-Host "Administrator rights required - relaunching elevated..."
    Start-Process -FilePath "powershell.exe" -Verb RunAs -ArgumentList @(
        "-NoProfile", "-ExecutionPolicy", "Bypass",
        "-File", "`"$PSCommandPath`"",
        "-TaskName", "`"$TaskName`""
    )
    return
}

$root = Split-Path -Parent $MyInvocation.MyCommand.Path
$exe  = Join-Path $root "publish\SonarKnob.exe"

# --- make sure the app is published ---
if (-not (Test-Path $exe)) {
    Write-Host "Published build not found - running 'dotnet publish'..."
    $proj = Join-Path $root "SonarKnob.csproj"
    & dotnet publish $proj -c Release -o (Join-Path $root "publish")
    if (-not (Test-Path $exe)) { throw "Publish failed: '$exe' was not produced." }
}

$userId = "$env:USERDOMAIN\$env:USERNAME"

$action    = New-ScheduledTaskAction -Execute $exe -WorkingDirectory (Split-Path $exe)
$trigger   = New-ScheduledTaskTrigger -AtLogOn -User $userId
$principal = New-ScheduledTaskPrincipal -UserId $userId -LogonType Interactive -RunLevel Highest
$settings  = New-ScheduledTaskSettingsSet `
    -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -StartWhenAvailable `
    -ExecutionTimeLimit ([TimeSpan]::Zero) -MultipleInstances IgnoreNew -Hidden `
    -RestartCount 3 -RestartInterval (New-TimeSpan -Minutes 1)

Register-ScheduledTask -TaskName $TaskName -Action $action -Trigger $trigger `
    -Principal $principal -Settings $settings `
    -Description "SonarKnob - routes keyboard media volume keys to the device SteelSeries Sonar outputs to." `
    -Force | Out-Null
Write-Host "Registered scheduled task '$TaskName' (runs at logon, interactive session, highest privileges)."

# Remove the tray 'Start with Windows' entry so there is a single launcher.
Remove-ItemProperty -Path "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run" `
    -Name "SonarKnob" -ErrorAction SilentlyContinue

# Start it now (single-instance: if SonarKnob is already running, this is a no-op).
Start-ScheduledTask -TaskName $TaskName
Start-Sleep -Seconds 2
if (Get-Process -Name SonarKnob -ErrorAction SilentlyContinue) {
    Write-Host "SonarKnob is running. Turn your volume knob to test."
} else {
    Write-Warning "Task registered but the process was not detected yet - it will start at next logon."
}
