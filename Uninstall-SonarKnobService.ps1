#Requires -Version 5.1
<#
.SYNOPSIS
    Removes the SonarKnob background "service" (logon Scheduled Task) and stops the app.

.DESCRIPTION
    Stops any running SonarKnob instance, unregisters the scheduled task created by
    Install-SonarKnobService.ps1, and clears the per-user autostart entry. Self-elevates
    via UAC because removing a highest-privileges task requires administrator rights.

.PARAMETER TaskName
    Name of the scheduled task to remove. Default: SonarKnob.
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

# Stop the running app.
Get-Process -Name SonarKnob -ErrorAction SilentlyContinue | Stop-Process -Force
Write-Host "Stopped any running SonarKnob instance."

# Remove the scheduled task.
if (Get-ScheduledTask -TaskName $TaskName -ErrorAction SilentlyContinue) {
    Unregister-ScheduledTask -TaskName $TaskName -Confirm:$false
    Write-Host "Removed scheduled task '$TaskName'."
} else {
    Write-Host "No scheduled task named '$TaskName' was found."
}

# Clear the tray 'Start with Windows' entry too.
Remove-ItemProperty -Path "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run" `
    -Name "SonarKnob" -ErrorAction SilentlyContinue

Write-Host "Uninstall complete."
