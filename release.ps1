# Builds everything needed for a release into dist\: the installer and the download site.
#   .\release.ps1 -Site https://example.com
# Upload the contents of dist\site to that address. Without -Site the browser does not look for updates.
param(
  [string]$Site = '',
  # The page "Update available" opens; the download site itself if empty.
  [string]$Page = '',
  [string]$InnoSetup = 'D:\Rust\inno\ISCC.exe',
  # A folder with MicrosoftEdgeWebview2Setup.exe and webview2-license.txt; missing files are downloaded.
  [string]$Redist = 'D:\Rust\redist',
  # Optional command that signs one file; {0} is replaced with its path.
  [string]$Sign = ''
)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

function Run([scriptblock]$Command) { & $Command; if ($LASTEXITCODE) { throw "failed: $Command" } }
function Sign-File($Path) { if ($Sign) { Run { cmd /c ($Sign -f $Path) } } }

$metadata = cargo metadata --format-version 1 --no-deps | ConvertFrom-Json
$version = $metadata.packages[0].version
$release = Join-Path $metadata.target_directory 'release'
$stage = Join-Path $metadata.target_directory 'stage'
$dist = Join-Path $PSScriptRoot 'dist'
foreach ($dir in $stage, $dist) {
  if (Test-Path $dir) { Remove-Item $dir -Recurse -Force }
  New-Item -ItemType Directory $dir | Out-Null
}
New-Item -ItemType Directory $Redist, "$dist\site" -Force | Out-Null

$runtime = Join-Path $Redist 'MicrosoftEdgeWebview2Setup.exe'
if (-not (Test-Path $runtime)) { Run { curl.exe -sSfL --retry 6 --retry-all-errors -o $runtime 'https://go.microsoft.com/fwlink/p/?LinkId=2124703' } }
$signature = Get-AuthenticodeSignature $runtime
if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch 'O=Microsoft Corporation') {
  throw "$runtime is not signed by Microsoft"
}
$loaderLicense = Join-Path $Redist 'webview2-license.txt'
if (-not (Test-Path $loaderLicense)) {
  $package = Join-Path $Redist 'webview2.zip'
  Run { curl.exe -sSfL --retry 6 --retry-all-errors -o $package 'https://www.nuget.org/api/v2/package/Microsoft.Web.WebView2' }
  Add-Type -AssemblyName System.IO.Compression.FileSystem
  $zip = [IO.Compression.ZipFile]::OpenRead($package)
  try { [IO.Compression.ZipFileExtensions]::ExtractToFile($zip.GetEntry('LICENSE.txt'), $loaderLicense) } finally { $zip.Dispose() }
  Remove-Item $package
}

$env:RUSTYCHROMIX_SITE = $Site
Run { cargo test --quiet }
Run { cargo build --release --quiet }
Copy-Item "$release\rustychromix.exe", 'vendor\WebView2Loader.dll', 'LICENSE.txt', $runtime $stage
Sign-File "$stage\rustychromix.exe"

$docs = Join-Path (rustc --print sysroot) 'share\doc'
$mingwLicense = Join-Path $Redist 'mingw-w64-runtime-license.txt'
if (-not (Test-Path $mingwLicense)) {
  Run { curl.exe -sSfL --retry 6 --retry-all-errors -o $mingwLicense 'https://raw.githubusercontent.com/mingw-w64/mingw-w64/master/COPYING.MinGW-w64-runtime/COPYING.MinGW-w64-runtime.txt' }
}
$extra = @(
  "Microsoft Edge WebView2 Loader=$loaderLicense"
  "Rust standard library (MIT)=$docs\cargo\LICENSE-MIT"
  "Rust standard library (Apache-2.0)=$docs\cargo\LICENSE-APACHE"
  "Rust standard library, copyright notices=$docs\rust\COPYRIGHT-library.html"
  "GCC runtime library exception=$docs\COPYING.RUNTIME"
  "GCC runtime (GPL-3.0 with the exception above)=$docs\COPYING3"
  "MinGW-w64 runtime=$mingwLicense"
)

Run { node installer\licenses.mjs "$stage\THIRD-PARTY-LICENSES.txt" @extra }

Run { & $InnoSetup /Qp "/DVersion=$version" "/DFiles=$stage" "/DOutput=$dist\site" installer\rustychromix.iss }
$setup = "$dist\site\RustychromixSetup.exe"
Sign-File $setup

$hash = (Get-FileHash $setup -Algorithm SHA256).Hash.ToLower()
$size = '{0:n1} MB' -f ((Get-Item $setup).Length / 1MB)
$utf8 = New-Object Text.UTF8Encoding $false
foreach ($file in Get-ChildItem site -File -Filter *.html) {
  $html = [IO.File]::ReadAllText($file.FullName).Replace('{{version}}', $version).Replace('{{sha256}}', $hash).Replace('{{size}}', $size)
  [IO.File]::WriteAllText("$dist\site\$($file.Name)", $html, $utf8)
}
Copy-Item assets\icon.png, assets\icon.ico "$dist\site"
if ($Site) {
  $latest = @{ version = $version; url = $(if ($Page) { $Page } else { "$($Site.TrimEnd('/'))/" }) } | ConvertTo-Json -Compress
  [IO.File]::WriteAllText("$dist\site\latest.json", $latest, $utf8)
}
"Rustychromix $version, $size, SHA-256 $hash"
"Signed: $([bool]$Sign)   Update address: $(if ($Site) { $Site } else { 'none' })"
