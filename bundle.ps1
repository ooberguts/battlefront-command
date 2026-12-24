# Build from a reviewed package. Include only the files listed here.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem
Add-Type -AssemblyName System.IO.Compression
$dest = Join-Path $PSScriptRoot 'dist'
[IO.Directory]::CreateDirectory($dest) | Out-Null
$main = Join-Path $PSScriptRoot 'Battlefront Command.exe'
$dll = Join-Path $PSScriptRoot 'WebView2Loader.dll'
if ((Get-FileHash -LiteralPath $dll).Hash -ne '8427B1FC58EC707813E5C0A51EB5D69397BB333250A7B891BE4D3B123F1E0F1C') {
    throw 'Loader does not match the package.'
}
foreach ($name in @('Command','Play')) {
    $file = Join-Path $dest "Battlefront-$name-Windows-x64.zip"
    $stream = [IO.File]::Open($file,[IO.FileMode]::Create,[IO.FileAccess]::Write)
    try {
        $zip = [IO.Compression.ZipArchive]::new($stream,[IO.Compression.ZipArchiveMode]::Create)
        try {
            $prefix = ''
            if ($name -eq 'Command') {
                [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip,$main,'Battlefront Command.exe') | Out-Null
                [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip,$dll,'WebView2Loader.dll') | Out-Null
                $prefix = 'Battlefront Family/'
            }
            [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip,$main,$prefix+'Battlefront Play.exe') | Out-Null
            [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip,$dll,$prefix+'WebView2Loader.dll') | Out-Null
            [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip,(Join-Path $PSScriptRoot 'README.md'),'README.md') | Out-Null
            # Do not include any user's exported server name.
            $entry = $zip.CreateEntry($prefix+'Family LAN.txt')
            $writer = [IO.StreamWriter]::new($entry.Open())
            try { $writer.Write('Family LAN') } finally { $writer.Dispose() }
        } finally { $zip.Dispose() }
    } finally { $stream.Dispose() }
    Get-FileHash -LiteralPath $file
}
