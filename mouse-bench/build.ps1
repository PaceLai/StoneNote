$ErrorActionPreference = 'Stop'
$dest = Join-Path $PSScriptRoot '..\out\MouseBench'
New-Item -ItemType Directory -Force -Path $dest | Out-Null
$exe = Join-Path $dest 'MouseBench.exe'
& "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo /platform:x64 /target:winexe /optimize+ /warnaserror+ "/out:$exe" "$PSScriptRoot\MouseBench.cs"
if ($LASTEXITCODE) { throw 'Compile failed' }
$file = Join-Path $env:TEMP ("MouseBench-" + [guid]::NewGuid() + ".csv")
$check = Start-Process -FilePath $exe -ArgumentList "--check `"$file`"" -WindowStyle Hidden -Wait -PassThru
if ($check.ExitCode -ne 0) { throw (Get-Content -LiteralPath "$file.error" -Raw) }
Remove-Item -LiteralPath $file
Write-Output "Self-test passed. $exe"
