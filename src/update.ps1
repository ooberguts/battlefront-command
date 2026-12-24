# Embedded into the Windows launcher. No remote script or user-provided URL is executed.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$headers = @{ 'User-Agent' = 'Battlefront-Command'; Accept = 'application/vnd.github+json' }
if (!$env:BF_UPDATE_TAG) {
    $latest = Invoke-RestMethod -Uri 'https://api.github.com/repos/ooberguts/battlefront-command/releases/latest' -Headers $headers -TimeoutSec 20
    if ($latest.draft -or $latest.prerelease) { throw 'Expected a stable release.' }
    $asset = @($latest.assets | Where-Object { $_.name -ceq 'Battlefront-Command-Windows-x64.zip' })
    if ($asset.Count -ne 1) { throw 'Missing Windows release.' }
    @{ tag=$latest.tag_name; digest=$asset[0].digest; size=$asset[0].size } | ConvertTo-Json -Compress
    return
}
function Get-ReleaseDigest([string]$Path) {
    $stream = [IO.File]::OpenRead($Path)
    $sha = [Security.Cryptography.SHA256]::Create()
    try { [BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-', '') }
    finally { $sha.Dispose(); $stream.Dispose() }
}
$tag = $env:BF_UPDATE_TAG
if ($tag -cnotmatch '^v[0-9]+\.[0-9]+\.[0-9]+$') { throw 'Unexpected release tag.' }
$zip = Join-Path $env:BF_UPDATE_DIR 'update.zip'
$stage = Join-Path $env:BF_UPDATE_DIR 'new.exe'
$uri = "https://github.com/ooberguts/battlefront-command/releases/download/$tag/Battlefront-Command-Windows-x64.zip"
Invoke-WebRequest -UseBasicParsing -Uri $uri -OutFile $zip -TimeoutSec 120 -UserAgent 'Battlefront-Command'
if ((Get-Item -LiteralPath $zip).Length -ne [long]$env:BF_UPDATE_SIZE -or
    ('sha256:' + (Get-ReleaseDigest $zip)) -ne $env:BF_UPDATE_SHA) {
    throw 'Release did not match the selected asset.'
}
Add-Type -AssemblyName System.IO.Compression.FileSystem
$archive = [IO.Compression.ZipFile]::OpenRead($zip)
try {
    $entry = $archive.GetEntry('Battlefront Command.exe')
    if (!$entry -or $entry.Length -lt 1024 -or $entry.Length -gt 128MB) { throw 'Unexpected app size.' }
    $loader = $archive.GetEntry('WebView2Loader.dll')
    if (!$loader -or $loader.Length -gt 8MB) { throw 'Missing runtime loader.' }
    $dll = Join-Path $env:BF_UPDATE_DIR 'WebView2Loader.dll'
    [IO.Compression.ZipFileExtensions]::ExtractToFile($loader, $dll)
    if ((Get-ReleaseDigest $dll) -ne (Get-ReleaseDigest $env:BF_UPDATE_LOADER)) {
        throw 'The loader changed. Install the complete ZIP.'
    }
    [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $stage)
} finally {
    $archive.Dispose()
}
