# Usage: ./resources/scripts/package.ps1 -VersionNumber 1.0.0
#
# Creates the following in `out/`:
#  * `OmaWM-<version>-<arch>.zip`: Portable build (`omawm.exe`,
#    `omawm-watcher.exe`, `cli/omawm.exe`, `LICENSE.md`).
#  * `installer-<arch>.msi`: Standalone MSI installers.
#  * `installer-universal.exe`: Bundle of the MSIs and Zebar.
#
# Executables are signed when AzureSignTool and all `AZ_*` and
# `RFC3161_TIMESTAMP_URL` environment variables are present. Installers then
# get executables built with UIAccess. Windows refuses to start an unsigned
# UIAccess executable, or one outside a secure location (e.g. Program Files),
# so unsigned installers and all portable zips get executables without
# UIAccess.
#
# Prebuilt executables are used if present:
#  * Without UIAccess: `target/<rust-target>/release/`.
#  * With UIAccess: `ui-access/target/<rust-target>/release/`.
# Otherwise they are built.
param(
  [Parameter(Mandatory=$true)]
  [string]$VersionNumber
)

$ErrorActionPreference = "Stop"

# Rust targets keyed by WiX architecture.
$targets = [ordered]@{
  "x64"   = "x86_64-pc-windows-msvc"
  "arm64" = "aarch64-pc-windows-msvc"
}

$requiredExes = @("omawm.exe", "omawm-cli.exe", "omawm-watcher.exe")

function ExitOnError() {
  if ($LASTEXITCODE -ne 0) {
    Exit 1
  }
}

# Returns whether signing is configured. Writes the reason if not.
function TestSigningEnabled() {
  if (!(Get-Command "azuresigntool" -ErrorAction SilentlyContinue)) {
    Write-Output "Signing disabled because AzureSignTool is not installed." | Out-Host
    return $false
  }

  $secrets = @(
    "AZ_VAULT_URL",
    "AZ_CERT_NAME",
    "AZ_CLIENT_ID",
    "AZ_CLIENT_SECRET",
    "AZ_TENANT_ID",
    "RFC3161_TIMESTAMP_URL"
  )

  foreach ($secret in $secrets) {
    if ([string]::IsNullOrEmpty([Environment]::GetEnvironmentVariable($secret))) {
      Write-Output "Signing disabled due to missing secret '$secret'." | Out-Host
      return $false
    }
  }

  return $true
}

function SignFiles() {
  param(
    [Parameter(Mandatory)]
    [string[]]$filePaths
  )

  if (!$script:signingEnabled) {
    Write-Output "Skipping signing of $filePaths."
    Return
  }

  Write-Output "Signing $filePaths."
  azuresigntool sign -kvu $ENV:AZ_VAULT_URL `
    -kvc $ENV:AZ_CERT_NAME `
    -kvi $ENV:AZ_CLIENT_ID `
    -kvs $ENV:AZ_CLIENT_SECRET `
    -kvt $ENV:AZ_TENANT_ID `
    -tr $ENV:RFC3161_TIMESTAMP_URL `
    -td sha256 $filePaths

  ExitOnError
}

function DownloadZebarInstallers() {
  Write-Output "Downloading latest Zebar MSI's"

  # Authenticate when a token is available to avoid the API's rate limit.
  $headers = @{}
  if ($env:GITHUB_TOKEN) {
    $headers["Authorization"] = "Bearer $env:GITHUB_TOKEN"
  }

  $latestRelease = 'https://api.github.com/repos/glzr-io/zebar/releases/latest'
  $latestInstallers = Invoke-RestMethod $latestRelease -Headers $headers | % assets | ? name -like "*.msi"

  foreach ($arch in $targets.Keys) {
    $installer = $latestInstallers | ? name -like "*-$arch.msi" | Select-Object -First 1
    if (!$installer) {
      throw "No Zebar MSI found for architecture '$arch'."
    }

    # Rename the MSI files (e.g. `zebar-1.5.0-opt1-x64.msi` -> `zebar-x64.msi`).
    Invoke-WebRequest $installer.browser_download_url -OutFile "out/zebar-$arch.msi"
  }
}

# Copies the executables for a Rust target to `$outDir`, building them first
# if they don't exist.
function CopyExes() {
  param(
    [Parameter(Mandatory)]
    [string]$target,
    [Parameter(Mandatory)]
    [bool]$uiAccess,
    [Parameter(Mandatory)]
    [string]$outDir
  )

  $targetDir = if ($uiAccess) { "ui-access/target" } else { "target" }
  $sourceDir = "$targetDir/$target/release"
  $sourcePaths = $requiredExes | ForEach-Object { "$sourceDir/$_" }

  if (($sourcePaths | Where-Object { !(Test-Path $_) }).Count -gt 0) {
    Write-Output "Build artifacts not found in '$sourceDir'. Building now..."

    $features = if ($uiAccess) { @("--features", "ui_access") } else { @() }
    cargo build --locked --release --workspace --target $target --target-dir $targetDir @features
    ExitOnError
  }

  Write-Output "Copying executables from $sourceDir to $outDir"
  New-Item -ItemType Directory -Force -Path $outDir | Out-Null
  Copy-Item -Force -Path $sourcePaths -Destination $outDir
}

function BuildZips() {
  foreach ($arch in $targets.Keys) {
    $exeDir = "out/zip-exes-$arch"
    CopyExes -target $targets[$arch] -uiAccess $false -outDir $exeDir
    SignFiles ($requiredExes | ForEach-Object { "$exeDir/$_" })

    # Same layout as the installed app.
    $zipDir = "out/zip-$arch"
    New-Item -ItemType Directory -Force -Path "$zipDir/cli" | Out-Null
    Copy-Item "$exeDir/omawm.exe" "$zipDir/omawm.exe"
    Copy-Item "$exeDir/omawm-watcher.exe" "$zipDir/omawm-watcher.exe"
    Copy-Item "$exeDir/omawm-cli.exe" "$zipDir/cli/omawm.exe"
    Copy-Item "LICENSE.md" "$zipDir/LICENSE.md"

    $zipPath = "out/OmaWM-$VersionNumber-$arch.zip"
    Write-Output "Creating $zipPath"
    Compress-Archive -Force -Path "$zipDir/*" -DestinationPath $zipPath
  }
}

function BuildInstallers() {
  foreach ($arch in $targets.Keys) {
    $exeDir = "out/$arch"
    CopyExes -target $targets[$arch] -uiAccess $script:signingEnabled -outDir $exeDir
    SignFiles ($requiredExes | ForEach-Object { "$exeDir/$_" })

    Write-Output "Creating MSI installer ($arch)"
    wix build -arch $arch -ext WixToolset.UI.wixext -ext WixToolset.Util.wixext `
      -out "./out/installer-$arch.msi" "./resources/wix/standalone.wxs" "./resources/wix/standalone-ui.wxs" `
      -d VERSION_NUMBER="$VersionNumber" `
      -d EXE_DIR="$exeDir"
    ExitOnError
  }

  SignFiles @("out/installer-x64.msi", "out/installer-arm64.msi")

  Write-Output "Creating universal installer"
  wix build -arch "x64" -ext WixToolset.BootstrapperApplications.wixext `
    -out "./out/unsigned-installer-universal.exe" "./resources/wix/bundle.wxs" `
    -d VERSION_NUMBER="$VersionNumber"
  ExitOnError

  Write-Output "Detaching & reattaching Burn engine for signing"
  wix burn detach "./out/unsigned-installer-universal.exe" -engine "./out/engine.exe"
  ExitOnError
  SignFiles @("out/engine.exe")

  wix burn reattach "./out/unsigned-installer-universal.exe" `
    -engine "./out/engine.exe" `
    -o "./out/installer-universal.exe"
  ExitOnError

  SignFiles @("out/installer-universal.exe")
}

function Package() {
  Write-Output "Packaging with version number: $VersionNumber"

  Write-Output "Creating output directory"
  New-Item -ItemType Directory -Force -Path "out" | Out-Null

  DownloadZebarInstallers
  BuildZips
  BuildInstallers
}

$signingEnabled = TestSigningEnabled
Package
