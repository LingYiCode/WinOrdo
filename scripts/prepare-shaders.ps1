# Optional Windows fallback for the locked GPUI D3D11 renderer without fxc.
# Run from the repository root before invoking Cargo in the same shell.
$ErrorActionPreference = 'Stop'
$arch = (rustc -vV | Select-String '^host: (.*)$').Matches[0].Groups[1].Value.Trim()
if ($arch -notlike 'x86_64-pc-windows-*') { throw "Use a Windows x64 Rust toolchain." }
$json = cargo metadata --locked --format-version 1 --filter-platform $arch
if ($LASTEXITCODE -ne 0) { throw "Failed to locate dependencies with cargo metadata." }
$metadata = $json | ConvertFrom-Json
$renderer = $metadata.packages | Where-Object { $_.name -eq 'gpui_renderer_d3d11' -and $_.version -eq '0.3.0' }
if (-not $renderer) { throw 'Expected the pinned gpui_renderer_d3d11 0.3.0 sources.' }
$source = Join-Path (Split-Path -Parent $renderer.manifest_path) 'src\shaders.hlsl'
$dest = Join-Path $metadata.target_directory 'winordo-shaders'
[void](New-Item -Path $dest -ItemType Directory -Force)
if (-not ('WinOrdoShader' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.IO;
using System.Runtime.InteropServices;
public static class WinOrdoShader {
    [ComImport, Guid("8BA5FB08-5195-40e2-AC58-0D989C3A0102"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IBlob {
        [PreserveSig] IntPtr GetBufferPointer();
        [PreserveSig] UIntPtr GetBufferSize();
    }

    [DllImport("d3dcompiler_47.dll", CharSet = CharSet.Ansi)]
    static extern int D3DCompile(byte[] data, UIntPtr len, string name, IntPtr defines,
        IntPtr include, string main, string profile, uint options, uint flags,
        out IBlob code, out IBlob error);

    public static void Build(string path, string name, string entry, string kind, string dest) {
        byte[] source = File.ReadAllBytes(path);
        IBlob code = null, error = null;
        try {
            int result = D3DCompile(source, (UIntPtr)source.Length, path, IntPtr.Zero, IntPtr.Zero,
                name + "_" + entry, kind + "_4_1", 1 << 15, 0, out code, out error);
            if (result < 0) {
                throw new Exception(error == null ? result.ToString() :
                    Marshal.PtrToStringAnsi(error.GetBufferPointer()));
            }
            byte[] bytes = new byte[(int)code.GetBufferSize()];
            Marshal.Copy(code.GetBufferPointer(), bytes, 0, bytes.Length);
            File.WriteAllBytes(Path.Combine(dest, name + "_" + kind + ".cso"), bytes);
        } finally {
            if (code != null) Marshal.ReleaseComObject(code);
            if (error != null) Marshal.ReleaseComObject(error);
        }
    }
}
'@
}
foreach ($base in @('quad','opaque_quad','shadow','path_tile','underline','monochrome_sprite','subpixel_sprite','polychrome_sprite')) {
    [WinOrdoShader]::Build($source, $base, 'vertex', 'vs', $dest)
    [WinOrdoShader]::Build($source, $base, 'fragment', 'ps', $dest)
}
$env:GPUI_SHADERS_DIR = $dest
Write-Output "GPUI_SHADERS_DIR=$dest"
