[CmdletBinding()]
param(
    [string]$InnoCompiler,
    [string]$OutputDirectory,
    [switch]$UseExistingBuild
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$cache = Join-Path $repo 'dist'
$dist = if ($OutputDirectory) { $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory) } else { $cache }
$version = (Select-String -Path (Join-Path $repo 'Cargo.toml') -Pattern '^version = "(\d+\.\d+\.\d+)"' |
    Select-Object -First 1).Matches.Groups[1].Value
$tag = "v$($version -replace '\.0$', '')"

if (-not $InnoCompiler) {
    $candidates = @(
        (Get-Command ISCC.exe -ErrorAction SilentlyContinue).Source
        (Join-Path ([Environment]::GetEnvironmentVariable('ProgramFiles(x86)')) 'Inno Setup 6\ISCC.exe')
        (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe')
    )
    $InnoCompiler = $candidates | Where-Object { $_ -and (Test-Path -LiteralPath $_ -PathType Leaf) } | Select-Object -First 1
}
if (-not $InnoCompiler) {
    throw 'Inno Setup 6 compiler not found. Pass its ISCC.exe path with -InnoCompiler.'
}

if (-not $UseExistingBuild) {
    $cargoRoot = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
    $paths = @($repo, $cargoRoot, $env:USERPROFILE) |
        ForEach-Object { $_; $_.Replace('\', '/') } | Select-Object -Unique
    $oldRustFlags = $env:CARGO_ENCODED_RUSTFLAGS
    $oldStrip = $env:CARGO_PROFILE_RELEASE_STRIP
    try {
        $env:CARGO_ENCODED_RUSTFLAGS = (@($paths | ForEach-Object { '--remap-path-prefix'; "$_=/_build" }) -join [char]31)
        $env:CARGO_PROFILE_RELEASE_STRIP = 'symbols'
        & (Join-Path $repo 'build.bat')
        if ($LASTEXITCODE -ne 0) { throw 'Release build failed.' }
    } finally {
        $env:CARGO_ENCODED_RUSTFLAGS = $oldRustFlags
        $env:CARGO_PROFILE_RELEASE_STRIP = $oldStrip
    }
}

New-Item -ItemType Directory -Force -Path $dist | Out-Null
$payload = Join-Path $dist ('payload-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path (Join-Path $payload 'Plugins') -Force | Out-Null
$exe = Join-Path $repo 'superfaye-launcher.exe'
if ((Get-Item -LiteralPath $exe).VersionInfo.ProductVersion -notin @($version, "$version.0")) {
    throw "The application file does not report version $version."
}
$rootFiles = @('superfaye-launcher.exe', 'WebView2Loader.dll', 'start.bat', 'create-shortcut.bat', 'setup-env.bat', 'README.md', 'LICENSE')
foreach ($file in $rootFiles) {
    Copy-Item -LiteralPath (Join-Path $repo $file) -Destination $payload
}

# Export only tracked resource files into the package, even when the checkout has local data.
$resources = @(git -C $repo -c core.quotepath=false ls-files -- webui assets)
if ($LASTEXITCODE -ne 0 -or $resources.Count -eq 0) { throw 'Could not list tracked resource files.' }
foreach ($file in $resources) {
    $target = Join-Path $payload $file
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $target) | Out-Null
    Copy-Item -LiteralPath (Join-Path $repo $file) -Destination $target
}

$bootstrapper = Join-Path $cache 'MicrosoftEdgeWebview2Setup.exe'
if (-not (Test-Path -LiteralPath $bootstrapper -PathType Leaf)) {
    New-Item -ItemType Directory -Path $cache -Force | Out-Null
    Invoke-WebRequest -Uri 'https://go.microsoft.com/fwlink/p/?LinkId=2124703' -OutFile $bootstrapper
}
$signature = Get-AuthenticodeSignature -LiteralPath $bootstrapper
if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch '^CN=Microsoft Corporation,') {
    throw 'The WebView2 bootstrapper is missing a valid Microsoft signature.'
}

$zip = Join-Path $dist 'SuperFaye-Macro-win64.zip'
Compress-Archive -Path (Join-Path $payload '*') -DestinationPath $zip -Force
$archive = [IO.Compression.ZipFile]::Open($zip, [IO.Compression.ZipArchiveMode]::Update)
try {
    if (-not $archive.GetEntry('Plugins/')) {
        [void]$archive.CreateEntry('Plugins/')
    }
} finally {
    $archive.Dispose()
}
& $InnoCompiler "/DAppVersion=$version" "/DReleaseTag=$tag" "/DPayloadDir=$payload" "/O$dist" /Qp (Join-Path $PSScriptRoot 'setup.iss')
if ($LASTEXITCODE -ne 0) { throw 'Installer compilation failed.' }
$setup = Join-Path $dist "SuperFaye-Macro-$tag-win64-Setup.exe"
$checksums = Join-Path $dist 'SHA256SUMS.txt'
@($setup, $zip) | ForEach-Object {
    '{0}  {1}' -f (Get-FileHash -LiteralPath $_ -Algorithm SHA256).Hash.ToLowerInvariant(), (Split-Path -Leaf $_)
} | Set-Content -LiteralPath $checksums -Encoding ascii
Write-Host "Payload: $payload"
Get-Item -LiteralPath $setup, $zip, $checksums | Select-Object Name, Length
