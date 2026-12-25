# Exercise the release artifact without launching or extracting any binaries.
param(
    [Parameter(Mandatory = $true)][string]$Executable,
    [string]$Directory = 'target/packages'
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
Add-Type -AssemblyName System.IO.Compression.FileSystem

$exe = Get-Item -LiteralPath $Executable
$version = $exe.VersionInfo.ProductVersion
$name = "WinOrdo-$version-windows-x64.zip"
$archive = Join-Path $Directory $name
$checksum = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
$manifest = Get-Content -Raw -LiteralPath (Join-Path $Directory 'SHA256SUMS.txt')
if ($manifest -cne ("$checksum  $name" + [char]10)) { throw 'Checksum mismatch.' }

$expected = @(
    'WinOrdo.exe', 'README.txt', 'LICENSE',
    'notices/LICENSE-FLUENT.txt', 'notices/LICENSE-LUCIDE.txt',
    'notices/LICENSE-NUCLEO-MATCHER.txt', 'notices/rust-library.html',
    'notices/THIRD-PARTY-NOTICES.txt'
)
$zip = [IO.Compression.ZipFile]::OpenRead((Resolve-Path -LiteralPath $archive).Path)
try {
    if (Compare-Object $expected $zip.Entries.FullName -CaseSensitive) {
        throw 'Unexpected files, duplicate entries or missing files in the portable package.'
    }
    foreach ($file in @('WinOrdo.exe', 'LICENSE')) {
        $path = if ($file -eq 'LICENSE') { 'LICENSE' } else { $exe.FullName }
        $stream = $zip.GetEntry($file).Open()
        try {
            $hash = (Get-FileHash -InputStream $stream -Algorithm SHA256).Hash
            if ($hash -ne (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash) {
                throw "Archived $file differs from the input."
            }
        } finally { $stream.Dispose() }
    }
    $reader = [IO.StreamReader]::new($zip.GetEntry('notices/THIRD-PARTY-NOTICES.txt').Open())
    try { $notices = $reader.ReadToEnd() } finally { $reader.Dispose() }
    foreach ($marker in "WinOrdo $version", 'gpui-kit v', 'windows v', 'libsqlite3-sys v', 'nucleo-matcher v', ' / UNLICENSE') {
        if (!$notices.Contains($marker)) { throw "Missing notice: $marker" }
    }
} finally { $zip.Dispose() }
Write-Host "Verified $name, checksums, file list and third-party notices."
