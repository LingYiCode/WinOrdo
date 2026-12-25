# Package from an explicit allowlist. Run in the repository root.
[CmdletBinding()]
param(
    [string]$Tag,
    [string]$Executable,
    [string]$OutputDirectory = 'target/packages',
    [switch]$WithInstaller,
    [string]$Iscc,
    [switch]$CheckOnly
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem

function Invoke-CheckedCargo {
    $lines = & cargo @args
    if ($LASTEXITCODE -ne 0) { throw "cargo $($args[0]) failed ($LASTEXITCODE)" }
    $lines
}

function Read-Utf8([string]$Path) {
    [IO.File]::ReadAllText((Resolve-Path -LiteralPath $Path).Path)
}

$workspace = (Invoke-CheckedCargo metadata --no-deps --locked --format-version 1) | ConvertFrom-Json
$project = $workspace.packages | Where-Object { $_.name -eq 'winordo' }
$version = $project.version
if ($version -cnotmatch '^\d+\.\d+\.\d+$' -or ($Tag -and $Tag -cne "v$version")) {
    throw "Release tag must match Cargo.toml (expected v$version, got '$Tag')."
}
if ($project.license -ne 'AGPL-3.0-only' -or (Read-Utf8 'LICENSE') -notmatch 'GNU AFFERO GENERAL PUBLIC LICENSE') {
    throw 'The project license and Cargo.toml must agree.'
}
$resource = Read-Utf8 'assets/winordo.rc'
$numericVersion = $version.Replace('.', ',') + ',0'
foreach ($key in 'PRODUCTVERSION','FILEVERSION') {
    if (!$resource.Contains("$key $numericVersion")) { throw "Update $key in assets/winordo.rc." }
}
foreach ($key in 'ProductVersion','FileVersion') {
    if (!$resource.Contains('"' + $key + '", "' + $version + '\0"')) { throw "Update $key in assets/winordo.rc." }
}
$guide = Read-Utf8 'docs/quickstart.txt'
if (!$guide.Split([char]10)[0].Contains($version)) { throw 'Update the quickstart version.' }
foreach ($document in 'README.md','docs/readme-en.md') {
    $readme = Read-Utf8 $document
    foreach ($file in "WinOrdo-$version-setup-x64.exe","WinOrdo-$version-windows-x64.zip",'SHA256SUMS.txt') {
        if (!$readme.Contains("/releases/download/v$version/$file")) { throw "Update the $file link in $document." }
    }
}
if ($CheckOnly) {
    Write-Host "Verified WinOrdo v$version"
    return
}

if ($WithInstaller) {
    if (!$Iscc) {
        $compiler = Get-Command ISCC.exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($compiler) {
            $Iscc = $compiler.Source
        } else {
            $Iscc = @(
                "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
                "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
            ) | Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } | Select-Object -First 1
        }
    }
    if (!$Iscc) { throw 'Install Inno Setup 6.7.1 or pass -Iscc with the path to ISCC.exe.' }
    $Iscc = (Resolve-Path -LiteralPath $Iscc).Path
}

$target = (& rustc --print host-tuple).Trim()
if ($target -notmatch '^x86_64-pc-windows-(msvc|gnu)$') { throw 'Use a Windows x64 Rust toolchain.' }
if (!$Executable) { $Executable = Join-Path $workspace.target_directory 'release/winordo.exe' }
$exe = Get-Item -LiteralPath $Executable
if ($exe.VersionInfo.ProductName -cne 'WinOrdo' -or $exe.VersionInfo.ProductVersion -cne $version -or
    $exe.VersionInfo.FileVersion -cne $version) {
    throw "Expected a WinOrdo v$version executable."
}
$binary = [IO.BinaryReader]::new($exe.OpenRead())
try {
    $binary.BaseStream.Position = 0x3c
    $binary.BaseStream.Position = $binary.ReadUInt32()
    if ($binary.ReadUInt32() -ne 0x4550 -or $binary.ReadUInt16() -ne 0x8664) {
        throw 'Expected an x86-64 Windows executable.'
    }
} finally { $binary.Dispose() }

# Only normal dependencies for the active target are part of this inventory.
$metadata = (Invoke-CheckedCargo metadata --locked --format-version 1 --filter-platform $target) | ConvertFrom-Json
$tree = Invoke-CheckedCargo tree --locked --color never --target $target --edges normal --prefix none
$packages = @{}
foreach ($pkg in $metadata.packages) { $packages["$($pkg.name) v$($pkg.version)"] = $pkg }
$ids = $tree | ForEach-Object {
    if ($_ -notmatch '^(\S+ v\S+)') { throw "Unexpected cargo tree entry: $_" }
    if ($Matches[1] -ne "winordo v$version") { $Matches[1] }
} | Sort-Object -Unique
if (!$ids) { throw 'No dependencies found.' }

$extra = Read-Utf8 'assets/LICENSE-SUPPLEMENT'
$licenses = [Collections.Specialized.OrderedDictionary]::new([StringComparer]::Ordinal)
$rust = (& rustc --version).Trim()
$lines = [Collections.Generic.List[string]]::new()
$lines.Add("WinOrdo $version  |  Third-party notices")
$lines.Add("$target  |  $rust")
$lines.Add('See LICENSE-FLUENT.txt, LICENSE-LUCIDE.txt and rust-library.html for icons and Rust.')
$lines.Add('SQLite is distributed through libsqlite3-sys. See https://sqlite.org/copyright.html')
$lines.Add('Unmodified dependencies are listed below with their corresponding source archives.')
$lines.Add('')
$lines.Add("Packages ($($ids.Count))")
foreach ($id in $ids) {
    $pkg = $packages[$id]
    if (!$pkg -or $pkg.source -notlike 'registry+*') { throw "Check source and notices for $id." }
    $lines.Add("$id  |  $($pkg.license)")
    $lines.Add("  https://crates.io/api/v1/crates/$($pkg.name)/$($pkg.version)/download")
    $folder = Split-Path -Parent $pkg.manifest_path
    $files = Get-ChildItem -LiteralPath $folder -File | Where-Object {
        $_.Name -match '^((un)?licen[cs]e|copyright|copying|notice)([._-]|$)'
    }
    if (!$files -and !$extra.Contains("$id / ")) {
        throw "Missing notice for $id. Review assets/LICENSE-SUPPLEMENT."
    }
    foreach ($file in $files) {
        $text = (Read-Utf8 $file.FullName).Trim()
        if (!$text) { throw "Empty license for $id." }
        if (!$licenses.Contains($text)) { $licenses[$text] = [Collections.Generic.List[string]]::new() }
        $licenses[$text].Add("$id / $($file.Name)")
    }
}
foreach ($item in $licenses.GetEnumerator()) {
    $lines.Add('')
    $lines.Add('=' * 72)
    $lines.AddRange($item.Value)
    $lines.Add('-' * 72)
    $lines.Add($item.Key)
}
$lines.Add('')
$lines.Add($extra)
$library = Join-Path (& rustc --print sysroot) 'share/doc/rust/COPYRIGHT-library.html'
$matcher = $metadata.packages | Where-Object { $_.name -eq 'nucleo-matcher' }
$files = [ordered]@{
    'WinOrdo.exe' = $exe.FullName
    'LICENSE' = 'LICENSE'
    'notices/LICENSE-FLUENT.txt' = 'assets/LICENSE-FLUENT'
    'notices/LICENSE-LUCIDE.txt' = 'assets/LICENSE-LUCIDE'
    'notices/LICENSE-NUCLEO-MATCHER.txt' = Join-Path (Split-Path -Parent $matcher.manifest_path) 'LICENSE'
    'notices/rust-library.html' = $library
}
$generated = [ordered]@{
    'README.txt' = $guide
    'notices/THIRD-PARTY-NOTICES.txt' = $lines -join [Environment]::NewLine
}
$output = (New-Item -ItemType Directory -Force -Path $OutputDirectory).FullName
$name = "WinOrdo-$version-windows-x64.zip"
$stage = (New-Item -ItemType Directory -Path (Join-Path $output ([Guid]::NewGuid().ToString('N')))).FullName
$temp = Join-Path $stage $name
try {
    $zip = [IO.Compression.ZipFile]::Open($temp, [IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($item in $files.GetEnumerator()) {
            $path = (Resolve-Path -LiteralPath $item.Value).Path
            [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $path, $item.Key)
        }
        foreach ($item in $generated.GetEnumerator()) {
            $entry = $zip.CreateEntry($item.Key)
            $writer = [IO.StreamWriter]::new($entry.Open(), [Text.UTF8Encoding]::new($true))
            try { $writer.Write(($item.Value -replace '\r?\n', [Environment]::NewLine)) } finally { $writer.Dispose() }
        }
    } finally { $zip.Dispose() }
    $zip = [IO.Compression.ZipFile]::OpenRead($temp)
    try {
        if ($zip.Entries.Count -ne ($files.Count + $generated.Count)) { throw 'Unexpected file count.' }
        foreach ($entry in $zip.Entries) {
            if (!$entry.Length) { throw "Empty entry $($entry.FullName)" }
            $stream = $entry.Open()
            try { $stream.CopyTo([IO.Stream]::Null) } finally { $stream.Dispose() }
        }
    } finally { $zip.Dispose() }

    $artifacts = @($name)
    if ($WithInstaller) {
        # Extract our own verified archive so both editions have the exact same payload.
        $payload = Join-Path $stage 'payload'
        [IO.Compression.ZipFile]::ExtractToDirectory($temp, $payload)
        $script = (Resolve-Path -LiteralPath 'scripts/installer/winordo.iss').Path
        & $Iscc '/Q' "/DAppVersion=$version" "/DPayload=$payload" "/O$stage" $script
        if ($LASTEXITCODE -ne 0) { throw "Installer build failed ($LASTEXITCODE)." }
        $artifacts += "WinOrdo-$version-setup-x64.exe"
    }

    $checksums = foreach ($file in $artifacts) {
        $hash = (Get-FileHash -LiteralPath (Join-Path $stage $file) -Algorithm SHA256).Hash.ToLowerInvariant()
        "$hash  $file"
    }
    $manifest = Join-Path $stage 'SHA256SUMS.txt'
    [IO.File]::WriteAllText($manifest, (($checksums -join [char]10) + [char]10), [Text.Encoding]::ASCII)
    foreach ($file in $artifacts + 'SHA256SUMS.txt') {
        Move-Item -LiteralPath (Join-Path $stage $file) -Destination (Join-Path $output $file) -Force
    }
    $checksums | ForEach-Object { Write-Host $_ }
} finally {
    Remove-Item -LiteralPath $stage -Recurse -Force
}
