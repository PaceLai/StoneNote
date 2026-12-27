param([switch]$Test, [string]$OutputDir)
$ErrorActionPreference = 'Stop'
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    if (!$OutputDir) {
        $version = ([xml](Get-Content -Raw apps/windows/StoneNote.csproj)).Project.PropertyGroup.Version
        $OutputDir = "out/StoneNote-$version"
    }
    if ($Test) {
        cargo test --workspace --release --locked
        if ($LASTEXITCODE) { throw "Rust tests failed" }
        if (Test-Path -LiteralPath 'tablet-bench/tablet-PointerRaw-1798336495518.csv') {
            cargo test --release --locked -p stonenote-core --test bench -- --ignored
            if ($LASTEXITCODE) { throw "Tablet Bench regression failed" }
        }
    }
    cargo build --release --locked -p stonenote-ffi
    if ($LASTEXITCODE) { throw "Rust build failed" }
    dotnet publish apps/windows/StoneNote.csproj -c Release -o $OutputDir
    if ($LASTEXITCODE) { throw "WinUI publish failed" }
    foreach ($name in 'StoneNote.exe','StoneNote.dll','StoneNote.pri','App.xbf','MainWindow.xbf','stonenote_ffi.dll','Microsoft.WindowsAppRuntime.Bootstrap.dll') {
        if (!(Test-Path -LiteralPath "$OutputDir/$name" -PathType Leaf)) { throw "Missing $name" }
    }
    if ((Get-FileHash target/release/stonenote_ffi.dll).Hash -ne (Get-FileHash "$OutputDir/stonenote_ffi.dll").Hash) {
        throw "Published native library is out of date"
    }
    Write-Output (Resolve-Path "$OutputDir/StoneNote.exe").Path
}
finally { Pop-Location }
