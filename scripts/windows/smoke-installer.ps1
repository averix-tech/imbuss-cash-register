# Ausschließlich auf frischen, kurzlebigen Windows-Runnern ausführen.
[CmdletBinding()]
param([Parameter(Mandatory = $true)] [string]$Path)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:IMBUSS_RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:RUNNER_OS -ne 'Windows') {
  throw 'Installationstest nur auf einem gehosteten Windows-Runner ausführen.'
}

$root = Join-Path $env:ProgramFiles 'Imbuss-bude'
$data = Join-Path $env:LOCALAPPDATA 'at.imbuss-bude.kasse'
if ((Test-Path -LiteralPath $root) -or (Test-Path -LiteralPath $data)) {
  throw 'Installation oder Bestand vorhanden. Test abgebrochen.'
}

$installer = Start-Process -FilePath $Path -ArgumentList '/S' -Wait -PassThru
if ($installer.ExitCode -ne 0) { throw "Installationsfehler $($installer.ExitCode)" }

# Ein laufender Prozess allein reicht nicht. Erst der Aufruf aus der
# eingebetteten Vue-Oberfläche legt beide Datenbanken und den Kontrollstand an.
$program = Join-Path $root 'imbuss-bude.exe'
$app = Start-Process -FilePath $program -PassThru
try {
  $deadline = (Get-Date).AddSeconds(60)
  do {
    Start-Sleep -Milliseconds 500
    $app.Refresh()
    if ($app.HasExited) { throw "Kasse unerwartet beendet ($($app.ExitCode))" }
    $missing = @('demo.sqlite3', 'checkout.sqlite3', 'register.control') | Where-Object {
      $file = Join-Path $data $_
      -not (Test-Path -LiteralPath $file -PathType Leaf) -or (Get-Item -LiteralPath $file).Length -eq 0
    }
    if (-not $missing -and $app.MainWindowHandle -ne 0 -and $app.Responding) {
      Write-Host 'NSIS-Installation, Hauptfenster und lokale Initialisierung geprüft.'
      return
    }
  } while ((Get-Date) -lt $deadline)
  throw "Erster Start unvollständig. Fehlende Kassendateien: $missing"
} finally {
  if (-not $app.HasExited) {
    [void]$app.CloseMainWindow()
    if (-not $app.WaitForExit(10000)) { $app.Kill() }
  }
}
