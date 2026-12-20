<#
.SYNOPSIS
  Prüft ein Windows-Kassenterminal auf die Voraussetzungen der Imbuss-bude-Kasse.

.DESCRIPTION
  Nur lesend, ohne Netz und ohne Administratorrechte. Prüft Windows-Version
  und Architektur, WebView2-Laufzeit, installierte Kassenversion,
  Datenverzeichnis und freien Speicher, Touch-Eingabe, Bildschirmauflösung
  und Skalierung sowie den Windows-Smartcard-Dienst mit angeschlossenen
  PC/SC-Kartenlesern für die RKSV-Signaturkarte.

  Ergebnis: OK / HINWEIS / FEHLER je Punkt, Exit-Code 1 bei mindestens
  einem FEHLER. Die Ausgabe gehört ins Abnahmeprotokoll
  (docs\windows-installation.md).

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File check-terminal.ps1
#>
[CmdletBinding()]
param()

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$BundleId = 'at.imbuss-bude.kasse'
$ProductName = 'Imbuss-bude'
$MinWidth = 940
$MinHeight = 640
$script:Failed = $false

function Write-Result {
  param([ValidateSet('OK', 'HINWEIS', 'FEHLER')] [string]$Level, [string]$Topic, [string]$Text)
  $color = @{ OK = 'Green'; HINWEIS = 'Yellow'; FEHLER = 'Red' }[$Level]
  Write-Host ('{0,-8} {1,-22} {2}' -f $Level, $Topic, $Text) -ForegroundColor $color
  if ($Level -eq 'FEHLER') { $script:Failed = $true }
}

function Get-RegistryValue {
  param([string]$Path, [string]$Name)
  try {
    return (Get-ItemProperty -LiteralPath $Path -Name $Name -ErrorAction Stop).$Name
  } catch {
    return $null
  }
}

Write-Host "Imbuss-bude · Terminalprüfung $(Get-Date -Format 'yyyy-MM-dd HH:mm')"
Write-Host "Rechner: $env:COMPUTERNAME  Benutzer: $env:USERNAME"
Write-Host ''

# Windows und Architektur
$os = Get-CimInstance Win32_OperatingSystem
$build = [int]$os.BuildNumber
if (-not [Environment]::Is64BitOperatingSystem) {
  Write-Result FEHLER 'Windows' "$($os.Caption) ist kein 64-Bit-System. Der Installer ist nur für x64."
} elseif ($build -lt 17763) {
  Write-Result FEHLER 'Windows' "$($os.Caption) Build $build. Benötigt Windows 10 1809 (Build 17763) oder neuer."
} else {
  Write-Result OK 'Windows' "$($os.Caption) Build $build, x64"
}
if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64') {
  Write-Result HINWEIS 'Prozessor' 'ARM64: die x64-Kasse läuft nur in der Emulation und ist dort nicht abgenommen.'
}

# WebView2-Laufzeit (Evergreen), systemweit oder pro Benutzer
$clientKey = '{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
$webview = @(
  "HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\$clientKey",
  "HKLM:\SOFTWARE\Microsoft\EdgeUpdate\Clients\$clientKey",
  "HKCU:\SOFTWARE\Microsoft\EdgeUpdate\Clients\$clientKey"
) | ForEach-Object { Get-RegistryValue $_ 'pv' } | Where-Object { $_ -and $_ -ne '0.0.0.0' } | Select-Object -First 1
if ($webview) {
  Write-Result OK 'WebView2' "Laufzeit $webview installiert"
} else {
  Write-Result HINWEIS 'WebView2' 'Nicht gefunden. Der Kasseninstaller richtet sie offline mit ein.'
}

# Installierte Kasse
$installed = @(
  'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*',
  'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*',
  'HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*'
) | ForEach-Object { Get-ItemProperty -Path $_ -ErrorAction SilentlyContinue } |
  Where-Object { $_.PSObject.Properties['DisplayName'] -and $_.DisplayName -eq $ProductName } |
  Select-Object -First 1
if ($installed) {
  Write-Result OK 'Kasse' "Version $($installed.DisplayVersion) in $($installed.InstallLocation)"
} else {
  Write-Result HINWEIS 'Kasse' 'Noch nicht installiert.'
}

# Datenverzeichnis und freier Speicher
$dataDir = Join-Path $env:LOCALAPPDATA $BundleId
if (Test-Path -LiteralPath $dataDir -PathType Container) {
  $activeDir = if (Test-Path -LiteralPath (Join-Path $dataDir 'Bestand') -PathType Container) { Join-Path $dataDir 'Bestand' } else { $dataDir }
  $backups = Join-Path $activeDir 'sicherungen'
  $count = @(Get-ChildItem -LiteralPath $backups -Directory -Filter 'stand-*' -ErrorAction SilentlyContinue |
    Where-Object { Test-Path -LiteralPath (Join-Path $_.FullName 'geprueft') -PathType Leaf }).Count
  Write-Result OK 'Kassendaten' "$dataDir ($count automatische Sicherungen)"
} else {
  Write-Result HINWEIS 'Kassendaten' "$dataDir existiert noch nicht (entsteht beim ersten Start)."
}
$drive = Get-PSDrive -Name ([IO.Path]::GetPathRoot($env:LOCALAPPDATA).Substring(0, 1))
$freeGb = [math]::Round($drive.Free / 1GB, 1)
if ($freeGb -lt 2) {
  Write-Result FEHLER 'Speicher' "Nur $freeGb GB frei auf $($drive.Name):. Mindestens 2 GB freihalten."
} elseif ($freeGb -lt 10) {
  Write-Result HINWEIS 'Speicher' "$freeGb GB frei auf $($drive.Name):"
} else {
  Write-Result OK 'Speicher' "$freeGb GB frei auf $($drive.Name):"
}

# Bildschirm, Skalierung und Touch über user32
Add-Type -Namespace ImbussCheck -Name Native -MemberDefinition @'
[DllImport("user32.dll")] public static extern int GetSystemMetrics(int index);
[DllImport("user32.dll")] public static extern uint GetDpiForSystem();
[DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
'@
[void][ImbussCheck.Native]::SetProcessDPIAware()
$width = [ImbussCheck.Native]::GetSystemMetrics(0)
$height = [ImbussCheck.Native]::GetSystemMetrics(1)
$dpi = [ImbussCheck.Native]::GetDpiForSystem()
$scale = [math]::Round($dpi / 96 * 100)
# Maximiertes Fenster ohne Taskleiste (SM_CXMAXIMIZED, SM_CYMAXIMIZED),
# umgerechnet in die logischen Pixel, mit denen die Oberfläche rechnet.
$logicalWidth = [math]::Floor([ImbussCheck.Native]::GetSystemMetrics(61) * 100 / $scale)
$logicalHeight = [math]::Floor([ImbussCheck.Native]::GetSystemMetrics(62) * 100 / $scale)
$screen = "$width × $height Pixel, Skalierung $scale %, Fensterfläche ca. $logicalWidth × $logicalHeight"
if ($logicalWidth -lt $MinWidth -or $logicalHeight -lt $MinHeight) {
  Write-Result FEHLER 'Bildschirm' "$screen. Die Kasse braucht mindestens $MinWidth × $MinHeight; Skalierung verringern."
} else {
  Write-Result OK 'Bildschirm' $screen
}
$digitizer = [ImbussCheck.Native]::GetSystemMetrics(94)
$touchPoints = [ImbussCheck.Native]::GetSystemMetrics(95)
if (($digitizer -band 0x40) -ne 0 -and ($digitizer -band 0x80) -ne 0) {
  Write-Result OK 'Touch' "Touchbildschirm bereit, $touchPoints Berührungspunkte"
} elseif (($digitizer -band 0x40) -ne 0) {
  Write-Result HINWEIS 'Touch' 'Touch-Digitizer erkannt, aber nicht bereit. Treiber prüfen.'
} else {
  Write-Result HINWEIS 'Touch' 'Kein Touchbildschirm erkannt. Bedienung nur mit Maus möglich.'
}

# PC/SC für die RKSV-Signaturkarte
$service = Get-Service -Name SCardSvr -ErrorAction SilentlyContinue
if (-not $service) {
  Write-Result FEHLER 'Smartcard-Dienst' 'SCardSvr fehlt. Ohne ihn kann die Kasse die Signaturkarte nicht ansprechen.'
} elseif ($service.StartType -eq 'Disabled') {
  Write-Result FEHLER 'Smartcard-Dienst' 'SCardSvr ist deaktiviert. Starttyp auf „Manuell“ oder „Automatisch“ setzen.'
} else {
  Write-Result OK 'Smartcard-Dienst' "SCardSvr $($service.Status), Starttyp $($service.StartType)"
}
$readers = @(Get-PnpDevice -Class SmartCardReader -PresentOnly -ErrorAction SilentlyContinue)
if ($readers.Count -eq 0) {
  Write-Result HINWEIS 'Kartenleser' 'Kein PC/SC-Kartenleser angeschlossen (für den RKSV-Betrieb erforderlich).'
} else {
  foreach ($reader in $readers) {
    $level = if ($reader.Status -eq 'OK') { 'OK' } else { 'FEHLER' }
    Write-Result $level 'Kartenleser' "$($reader.FriendlyName) ($($reader.Status))"
  }
}

# Drucker (Belegdruck läuft über den Windows-Druckdialog der Kasse)
$printers = @(Get-CimInstance Win32_Printer -ErrorAction SilentlyContinue)
$default = $printers | Where-Object { $_.Default } | Select-Object -First 1
if ($default) {
  $state = if ($default.WorkOffline) { 'offline' } else { 'bereit' }
  $level = if ($default.WorkOffline) { 'FEHLER' } else { 'OK' }
  Write-Result $level 'Drucker' "Standarddrucker: $($default.Name) ($state)"
} else {
  Write-Result HINWEIS 'Drucker' 'Kein Standarddrucker gesetzt. Bondrucker als Standard einrichten.'
}

Write-Host ''
if ($script:Failed) {
  Write-Host 'Ergebnis: Terminal NICHT bereit.' -ForegroundColor Red
  exit 1
}
Write-Host 'Ergebnis: keine blockierenden Fehler.' -ForegroundColor Green
exit 0
