#Requires -Version 5.1
<#
.SYNOPSIS
    Optional: starts U92Knob as administrator at sign-in, so the knob also works in games
    and apps that themselves run as administrator.

.DESCRIPTION
    Windows does not let a normal program see key presses while an administrator window is in
    front. This script copies U92Knob.exe to Program Files (a folder normal programs cannot
    change, which matters for something that runs elevated) and registers a sign-in task with
    highest privileges. It asks for administrator rights.

.PARAMETER Exe
    Path to U92Knob.exe. Default: next to this script, or one folder up.
#>
param([string]$Exe)
$ErrorActionPreference = 'Stop'

if (-not $Exe) {
    $Exe = @("$PSScriptRoot\U92Knob.exe", "$PSScriptRoot\..\U92Knob.exe", "$PSScriptRoot\..\target\release\U92Knob.exe") |
        Where-Object { Test-Path $_ } | Select-Object -First 1
}
if (-not $Exe -or -not (Test-Path $Exe)) { throw 'U92Knob.exe was not found. Pass its path with -Exe.' }
$Exe = (Resolve-Path $Exe).Path

$me = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
if (-not $me.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    Start-Process powershell.exe -Verb RunAs -ArgumentList "-NoProfile -ExecutionPolicy Bypass -File `"$PSCommandPath`" -Exe `"$Exe`""
    return
}

Get-Process U92Knob -ErrorAction SilentlyContinue | Stop-Process -Force
$dir = Join-Path $env:ProgramFiles 'U92Knob'
$target = Join-Path $dir 'U92Knob.exe'
New-Item -ItemType Directory -Force $dir | Out-Null
if ($Exe -ne $target) { Copy-Item $Exe $target -Force }

$user = "$env:USERDOMAIN\$env:USERNAME"
$settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries `
    -ExecutionTimeLimit ([TimeSpan]::Zero) -MultipleInstances IgnoreNew
Register-ScheduledTask -TaskName 'U92Knob' -Force `
    -Action (New-ScheduledTaskAction -Execute $target) `
    -Trigger (New-ScheduledTaskTrigger -AtLogOn -User $user) `
    -Principal (New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Highest) `
    -Settings $settings | Out-Null

# The task replaces the normal "Start with Windows" entry.
Remove-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name U92Knob -ErrorAction SilentlyContinue
Start-ScheduledTask -TaskName 'U92Knob'
Write-Host "U92Knob now starts as administrator at sign-in, from $target"
