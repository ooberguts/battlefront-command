# Windows x64. Run from PowerShell after installing a stable x64 Rust toolchain.
$ErrorActionPreference = "Stop"
Push-Location -LiteralPath $PSScriptRoot
try {
    $build = cargo build --locked --release --message-format=json-render-diagnostics
    if ($LASTEXITCODE -ne 0) { throw "Release build failed." }
    $events = $build | ForEach-Object { ConvertFrom-Json -InputObject $_ }
    $exe = ($events | Where-Object { $_.reason -eq "compiler-artifact" -and $_.target.name -eq "battlefront-command" -and $_.executable } | Select-Object -Last 1).executable
    $out = ($events | Where-Object { $_.reason -eq "build-script-executed" -and $_.package_id -match 'webview2-com-sys' } | Select-Object -Last 1).out_dir
    if (!$out -or !$exe) { throw "Missing executable or WebView2 build output." }
    $loader = Join-Path $out "x64\WebView2Loader.dll"
    # x64 from the locked webview2-com-sys 0.38.2 dependency. Review on upgrade.
    $expected = "8427B1FC58EC707813E5C0A51EB5D69397BB333250A7B891BE4D3B123F1E0F1C"
    if ((Get-FileHash -LiteralPath $loader -Algorithm SHA256).Hash -ne $expected) {
        throw "Unexpected WebView2 loader. Check the locked SDK version before packaging."
    }
    $family = Join-Path $PSScriptRoot "Battlefront Family"
    New-Item -ItemType Directory -Path $family -Force | Out-Null
    foreach ($folder in @($PSScriptRoot, $family)) {
        $dest = Join-Path $folder "WebView2Loader.dll"
        if (!(Test-Path -LiteralPath $dest) -or (Get-FileHash -LiteralPath $dest).Hash -ne $expected) {
            Copy-Item -LiteralPath $loader -Destination $dest
        }
    }
    Copy-Item -LiteralPath $exe -Destination "Battlefront Command.exe"
    Copy-Item -LiteralPath $exe -Destination (Join-Path $family "Battlefront Play.exe")
    $profile = Join-Path $family "Family LAN.txt"
    if (!(Test-Path -LiteralPath $profile)) {
        [System.IO.File]::WriteAllText($profile, "Family LAN")
    }
    Write-Output "Packaged host and player with WebView2Loader.dll."
} finally {
    Pop-Location
}
