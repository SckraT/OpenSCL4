[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Source,
    [Parameter(Mandatory)][string]$Supplement,
    [Parameter(Mandatory)][string]$DestinationDirectory
)
$ErrorActionPreference = 'Stop'
$start = '    $process = Start-Process -NoNewWindow -FilePath $ExePath -PassThru'
$route = '        if ($WindowLayout) { Invoke-WindowLayoutScenario } else { Invoke-FocusRingScenario }'
$body = [IO.File]::ReadAllText((Resolve-Path -LiteralPath $Source).Path)
foreach ($line in @($start,$route)) {
    if ([regex]::Matches($body, '(?m)^' + [regex]::Escape($line) + '\r?$').Count -ne 1) {
        throw 'The checked-in UI Automation scenario changed. Inspect the hook locations.'
    }
}
$supplementName = 'matrix690.ps1'
$destination = Join-Path (Resolve-Path -LiteralPath $DestinationDirectory).Path 'desktop-app-matrix690.ps1'
$destinationSupplement = Join-Path (Split-Path -Parent $destination) $supplementName
$sourceSupplement = (Resolve-Path -LiteralPath $Supplement).Path
if (Test-Path -LiteralPath $destination) { throw 'The temporary scenario already exists.' }
if ($sourceSupplement -ne $destinationSupplement) {
    if (Test-Path -LiteralPath $destinationSupplement) { throw 'The temporary supplement already exists.' }
    Copy-Item -LiteralPath $sourceSupplement -Destination $destinationSupplement
}
$body = $body.Replace($start, @'
    . (Join-Path $PSScriptRoot 'matrix690.ps1')
    $process = Start-Process -NoNewWindow -FilePath $ExePath -PassThru
'@).Replace($route, '        Invoke-Plan690Matrix')
[IO.File]::WriteAllText($destination,$body)
foreach ($path in @($destination,$destinationSupplement)) {
    $tokens = $null
    $errors = $null
    $null = [System.Management.Automation.Language.Parser]::ParseFile($path,[ref]$tokens,[ref]$errors)
    if ($errors.Count) { throw ($errors | Out-String) }
}
Get-FileHash -LiteralPath $destination,$destinationSupplement
