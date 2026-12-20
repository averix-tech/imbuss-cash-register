<#
.SYNOPSIS
  Prüft die SHA-256-Prüfsumme und die Signatur eines Imbuss-bude-Installers.

.DESCRIPTION
  Liest die daneben liegende Datei "<installer>.sha256" (Format von
  sha256sum) und vergleicht sie mit dem Installer. Funktioniert offline,
  z. B. direkt vom USB-Stick am Kassenterminal. Exit-Code 0 nur bei
  übereinstimmender Prüfsumme.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File verify-installer.ps1 -Path "E:\Imbuss-bude_0.1.0_x64-setup.exe"
#>
[CmdletBinding()]
param(
  [Parameter(Mandatory = $true)]
  [string]$Path
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$installer = Get-Item -LiteralPath $Path
$checksumFile = "$($installer.FullName).sha256"
if (-not (Test-Path -LiteralPath $checksumFile -PathType Leaf)) {
  Write-Host "Prüfsummendatei fehlt: $checksumFile" -ForegroundColor Red
  exit 2
}

$line = (Get-Content -LiteralPath $checksumFile -TotalCount 1).Trim()
if ($line -notmatch '^(?<hash>[0-9a-fA-F]{64})\s+\*?(?<name>.+)$') {
  Write-Host "Prüfsummendatei hat ein unbekanntes Format: $checksumFile" -ForegroundColor Red
  exit 2
}
if ($Matches.name -ne $installer.Name) {
  Write-Host "Prüfsumme gehört zu '$($Matches.name)', nicht zu '$($installer.Name)'." -ForegroundColor Red
  exit 2
}

$expected = $Matches.hash.ToLowerInvariant()
$actual = (Get-FileHash -Algorithm SHA256 -LiteralPath $installer.FullName).Hash.ToLowerInvariant()
Write-Host "Erwartet: $expected"
Write-Host "Ist:      $actual"
if ($expected -ne $actual) {
  Write-Host 'Prüfsumme stimmt NICHT. Installer nicht verwenden.' -ForegroundColor Red
  exit 1
}
Write-Host 'Prüfsumme stimmt.' -ForegroundColor Green

if (-not (Get-Command Get-AuthenticodeSignature -ErrorAction SilentlyContinue)) {
  Write-Host 'Codesignatur kann auf diesem System nicht geprüft werden.' -ForegroundColor Yellow
  exit 0
}
$signature = Get-AuthenticodeSignature -LiteralPath $installer.FullName
if ($signature.Status -eq 'Valid') {
  Write-Host "Codesignatur gültig: $($signature.SignerCertificate.Subject)" -ForegroundColor Green
} else {
  Write-Host "Keine gültige Codesignatur ($($signature.Status)). Prüfsumme separat mit dem vertrauenswürdigen Buildwert vergleichen." -ForegroundColor Yellow
}
exit 0
