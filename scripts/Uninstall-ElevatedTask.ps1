#Requires -Version 5.1
<#
.SYNOPSIS
    Removes the sign-in task and the Program Files copy made by Install-ElevatedTask.ps1.
    Your settings in %APPDATA%\U92Knob are kept.
#>
$ErrorActionPreference = 'Stop'

$me = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
if (-not $me.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    Start-Process powershell.exe -Verb RunAs -ArgumentList "-NoProfile -ExecutionPolicy Bypass -File `"$PSCommandPath`""
    return
}

Get-Process U92Knob -ErrorAction SilentlyContinue | Stop-Process -Force
if (Get-ScheduledTask -TaskName 'U92Knob' -ErrorAction SilentlyContinue) {
    Unregister-ScheduledTask -TaskName 'U92Knob' -Confirm:$false
}
Start-Sleep -Milliseconds 500
$dir = Join-Path $env:ProgramFiles 'U92Knob'
Remove-Item (Join-Path $dir 'U92Knob.exe') -Force -ErrorAction SilentlyContinue
if ((Test-Path $dir) -and -not (Get-ChildItem $dir)) { Remove-Item $dir }
Write-Host 'Removed the U92Knob sign-in task.'
