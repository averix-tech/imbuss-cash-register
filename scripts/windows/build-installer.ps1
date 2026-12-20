<#
.SYNOPSIS
  Baut den deutschen Windows-Installer (NSIS, x64) der Imbuss-bude-Kasse.

.DESCRIPTION
  Reproduzierbarer Release-Build auf einem Windows-x64-Buildrechner:
  - npm ci nach package-lock.json
  - Cargo-Abhängigkeiten ausschließlich nach src-tauri/Cargo.lock (--locked)
  - Lint, Typprüfung, Vitest und Rust-Tests (überspringbar mit -SkipTests)
  - tauri build für x86_64-pc-windows-msvc mit tauri.windows.conf.json
    (NSIS, Deutsch, eingebetteter WebView2-Offline-Installer)
  - SHA-256-Prüfsumme neben dem Installer
    (src-tauri\target\x86_64-pc-windows-msvc\release\bundle\nsis)

  Der Buildrechner braucht Internet für npm, Cargo und den WebView2-
  Offline-Installer. Der fertige Installer braucht am Kassenterminal kein Netz.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\windows\build-installer.ps1
#>
[CmdletBinding()]
param(
  [switch]$SkipTests
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$Target = 'x86_64-pc-windows-msvc'
$Root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$Manifest = Join-Path $Root 'src-tauri\Cargo.toml'

function Invoke-Step {
  param([string]$Title, [scriptblock]$Command)
  Write-Host "==> $Title" -ForegroundColor Cyan
  & $Command
  if ($LASTEXITCODE -ne 0) {
    throw "$Title fehlgeschlagen (Exit-Code $LASTEXITCODE)."
  }
}

if (-not [Environment]::Is64BitOperatingSystem) {
  throw 'Der Installer wird nur auf Windows x64 gebaut.'
}
foreach ($tool in 'node', 'npm', 'cargo', 'rustc', 'rustup') {
  if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) {
    throw "$tool fehlt im Suchpfad. Siehe docs\windows-installation.md."
  }
}

Push-Location $Root
try {
  Write-Host "Node $(node --version), npm $(npm --version), $(rustc --version)"

  Invoke-Step 'Rust-Ziel x86_64-pc-windows-msvc' { rustup target add $Target }
  Invoke-Step 'npm ci' { npm ci --no-audit --no-fund }
  Invoke-Step 'Cargo-Abhängigkeiten (gesperrt)' { cargo fetch --locked --manifest-path $Manifest }

  if (-not $SkipTests) {
    Invoke-Step 'ESLint' { npm run lint }
    Invoke-Step 'TypeScript-Prüfung' { npm run typecheck }
    Invoke-Step 'Vitest' { npm test }
    # Kasse, RKSV-Kern und Signaturmodul sind eigenständige Crates mit
    # jeweils eigener Cargo.lock.
    foreach ($crate in 'src-tauri', 'src-tauri\rksv-core', 'src-tauri\rksv-signer') {
      $features = @()
      if ($crate -eq 'src-tauri\rksv-signer') { $features = @('--features', 'pcsc') }
      $cargoToml = Join-Path $Root "$crate\Cargo.toml"
      Invoke-Step "Rust-Tests $crate" {
        cargo test --locked --manifest-path $cargoToml --target $Target @features
      }
    }
  }

  # Bundle-Ziele (nur NSIS) kommen aus tauri.windows.conf.json. Argumente nach `--`
  # gehen an Cargo, damit auch der Release-Build Cargo.lock nicht ändert.
  Invoke-Step 'Tauri-Release-Build mit NSIS' {
    npx --no-install tauri build --ci --target $Target -- --locked
  }

  $bundleDir = Join-Path $Root "src-tauri\target\$Target\release\bundle\nsis"
  $installers = @(Get-ChildItem -Path $bundleDir -Filter '*-setup.exe' -File)
  if ($installers.Count -ne 1) {
    throw "Erwartet genau einen Installer in $bundleDir, gefunden: $($installers.Count)."
  }
  $installer = $installers[0]
  $copy = $installer.FullName

  $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $copy).Hash.ToLowerInvariant()
  # Format von sha256sum: "<hash>  <datei>", prüfbar mit verify-installer.ps1.
  $line = "$hash  $($installer.Name)"
  [IO.File]::WriteAllText("$copy.sha256", "$line`n", (New-Object Text.UTF8Encoding $false))

  $size = [math]::Round($installer.Length / 1MB, 1)
  Write-Host ''
  Write-Host "Installer: $copy ($size MB)" -ForegroundColor Green
  Write-Host "SHA-256:   $hash"
  $signature = Get-AuthenticodeSignature -LiteralPath $copy
  if ($signature.Status -ne 'Valid') {
    Write-Warning 'Der Installer ist nicht codesigniert. SmartScreen zeigt beim Start eine Warnung (siehe docs\windows-installation.md).'
  }
} finally {
  Pop-Location
}
