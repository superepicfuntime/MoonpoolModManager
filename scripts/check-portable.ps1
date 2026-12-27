# Runs a build from an empty folder and fails unless it stays open, needs no
# Visual C++ runtime, and stores its data only in AppData.
param(
    [Parameter(Mandatory)] [string] $App,
    [string] $Identifier = 'moonpoolmodmanager'
)
$ErrorActionPreference = 'Stop'

$text = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes((Resolve-Path $App)))
if ($text -match '(?i)(msvcp|vcruntime)\d+\.dll') { throw "The app needs $($Matches[0])" }

$catalog = Join-Path $env:APPDATA "$Identifier\catalog.sqlite3"
if (Test-Path $catalog) { throw "$catalog already exists; run this check on a clean account" }

$folder = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid())
New-Item -ItemType Directory $folder | Out-Null
$copy = Join-Path $folder 'Moonpool.exe'
Copy-Item $App $copy
$process = Start-Process $copy -WorkingDirectory $folder -PassThru
if ($process.WaitForExit(15000)) { throw "The app closed with exit code $($process.ExitCode)" }
$process.Kill()
$process.WaitForExit()

if (-not (Test-Path $catalog)) { throw "The app did not create $catalog" }
$extra = Get-ChildItem $folder -Recurse -Force | Where-Object Name -ne 'Moonpool.exe'
if ($extra) { throw "The app wrote beside itself: $($extra.Name -join ', ')" }
Write-Output "Portable: data is stored in $(Split-Path $catalog)"
