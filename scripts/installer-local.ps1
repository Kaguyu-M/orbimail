# Construit Orbimail et l'installe pour l'utilisateur courant, sans passer par GitHub.
#   npm run installer              construit, installe, lance
#   npm run installer -- -NoLaunch sans lancer l'application à la fin
# Les comptes, messages et réglages (%LOCALAPPDATA%\Orbimail\Orbimail\data) sont conservés.
param([switch]$NoLaunch)
$ErrorActionPreference = "Stop"
Set-Location (Split-Path $PSScriptRoot)
if (-not (Test-Path node_modules)) { npm ci; if ($LASTEXITCODE) { exit 1 } }
# compilation plus rapide que celle des versions publiées : seul ce qui a changé est recompilé
$env:CARGO_PROFILE_RELEASE_LTO = "off"
$env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS = "16"
$env:CARGO_PROFILE_RELEASE_INCREMENTAL = "true"
npm run tauri build -- --bundles nsis
if ($LASTEXITCODE) { Write-Host "La construction a échoué." -ForegroundColor Red; exit 1 }
$v = (Get-Content src-tauri\tauri.conf.json -Raw | ConvertFrom-Json).version
$setup = "src-tauri\target\release\bundle\nsis\Orbimail_${v}_x64-setup.exe"
$exe = "$env:LOCALAPPDATA\Orbimail\orbimail.exe"
# une version installée qui tourne empêcherait de remplacer le programme
$old = Get-Process orbimail -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe }
if ($old) { $old | Stop-Process; $old | Wait-Process -Timeout 15 -ErrorAction SilentlyContinue }
# Windows libère le fichier un peu après la fin du programme : l'installateur abandonne (code 2) s'il passe trop tôt
foreach ($i in 1..4) {
  $p = Start-Process $setup -ArgumentList "/S" -Wait -PassThru
  if (-not $p.ExitCode) { break }
  Start-Sleep 3
}
if ($p.ExitCode -or -not (Test-Path $exe)) { Write-Host "L'installation a échoué (code $($p.ExitCode))." -ForegroundColor Red; exit 1 }
Write-Host "Orbimail $v installé : $exe" -ForegroundColor Green
if (-not $NoLaunch) { Start-Process $exe }