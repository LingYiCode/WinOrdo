# Launch only the selected build. Measure visible content, then leave it idle.
# No input simulation, screen capture to disk, or service/task writes.
param(
    [string]$Exe = ".\target\release\winordo.exe",
    [ValidateRange(5, 300)][int]$Seconds = 15,
    [switch]$FirstRun
)
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Drawing
if (-not ("WinOrdoMetrics" -as [type])) {
    Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @'
using System;
using System.Diagnostics;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Threading;
public static class WinOrdoMetrics {
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int height, uint flags);
    static void Background(IntPtr h) {
        // HWND_BOTTOM and SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE.
        SetWindowPos(h,(IntPtr)1,0,0,0,0,0x13);
        if (GetForegroundWindow()==h) throw new Exception("The test window unexpectedly has foreground focus.");
    }
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr mode);
    [DllImport("user32.dll")] static extern bool PrintWindow(IntPtr h, IntPtr dc, uint flags);
    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr h, out Rect rect);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
    struct Rect { public int Left,Top,Width,Height; }
    // Look for several colours below the title and navigation bars.
    static bool Content(IntPtr h) {
        Rect r;
        if (!IsWindowVisible(h) || !GetClientRect(h,out r) || r.Width < 400 || r.Height < 300)
            return false;
        using (var bmp=new Bitmap(r.Width,r.Height)) {
            using (var g = Graphics.FromImage(bmp)) {
                IntPtr dc=g.GetHdc();
                try { if (!PrintWindow(h,dc,3)) return false; }
                finally { g.ReleaseHdc(dc); }
            }
            int min=255,max=0, ink=0;
            for (int y=r.Height/5; y<r.Height/2; y+=3)
                for (int x=r.Width/5; x<r.Width-2; x+=4) {
                    var pixel=bmp.GetPixel(x,y);
                    min=Math.Min(min,pixel.G);
                    max=Math.Max(max,pixel.G);
                    if (pixel.B-pixel.R > 45) ink++;
                }
            return max-min > 70 && ink > 6;
        }
    }
    public static double[] Measure(string exe,int seconds) {
        var info=new ProcessStartInfo(exe,"--no-activate");
        info.UseShellExecute=false;
        info.WorkingDirectory=System.IO.Path.GetDirectoryName(exe);
        var watch=Stopwatch.StartNew();
        using (var p=Process.Start(info)) {
            try {
                var h=IntPtr.Zero;
                double visible=0;
                while (watch.Elapsed.TotalSeconds < 12) {
                    p.Refresh();
                    if(p.HasExited) throw new Exception("Exited during startup");
                    h=p.MainWindowHandle;
                    if (h!=IntPtr.Zero && IsWindowVisible(h)) {
                        if(visible==0) {
                            visible=watch.Elapsed.TotalMilliseconds;
                            Background(h);
                        }
                        if(Content(h)) break;
                    }
                    Thread.Sleep(5);
                }
                double paint=watch.Elapsed.TotalMilliseconds;
                if(paint >= 12000) throw new Exception("Could not observe the first content frame");
                Thread.Sleep(5000);
                p.Refresh();
                var start=p.TotalProcessorTime;
                var interval=Stopwatch.StartNew();
                long working=0,peak=0,privateBytes=0,initial=0,tail=0;
                int span=Math.Min(15,seconds);
                for (int i=0;i<seconds;i++) {
                    Thread.Sleep(1000);
                    p.Refresh();
                    if (p.HasExited) throw new Exception("Exited during sampling");
                    working+=p.WorkingSet64;
                    if (i<span) initial+=p.WorkingSet64;
                    if (i>=seconds-span) tail+=p.WorkingSet64;
                    peak=Math.Max(peak,p.WorkingSet64);
                    privateBytes+=p.PrivateMemorySize64;
                }
                var cpu=(p.TotalProcessorTime-start).TotalSeconds*100.0 /
                    (interval.Elapsed.TotalSeconds*Environment.ProcessorCount);
                return new double[]{visible, paint, working/(seconds*1048576.0),
                    peak/1048576.0, privateBytes/(seconds*1048576.0), cpu,
                    initial/(span*1048576.0), tail/(span*1048576.0)};
            }
            finally {
                if(!p.HasExited) {
                    p.Refresh();
                    if (p.MainWindowHandle!=IntPtr.Zero)
                        PostMessage(p.MainWindowHandle,0x10,IntPtr.Zero,IntPtr.Zero);
                    if(!p.WaitForExit(6000)) Console.WriteLine("Close the test window manually.");
                }
            }
        }
    }
}
'@
}
$app = Get-Item -LiteralPath $Exe
if ($app.VersionInfo.ProductName -ne 'WinOrdo') { throw 'Expected a WinOrdo build.' }
# Keep the portable data of the selected program completely out of the test.
$root = Join-Path ([IO.Path]::GetTempPath()) ("WinOrdo-measure-" + [Guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $root
$previous = [WinOrdoMetrics]::SetThreadDpiAwarenessContext([IntPtr](-4))
try {
    $path = Join-Path $root 'WinOrdo.exe'
    Copy-Item -LiteralPath $app.FullName -Destination $path
    if (!$FirstRun) {
        $dir = Join-Path $root 'winordo-data'
        $null = New-Item -ItemType Directory -Path $dir
        Set-Content -LiteralPath (Join-Path $dir 'interface.toml') -Encoding Ascii -Value 'guide_completed = true'
    }
    $data = [WinOrdoMetrics]::Measure($path, $Seconds)
    [pscustomobject]@{
        FileBytes = $app.Length
        FirstRun = $FirstRun.IsPresent
        VisibleWindowMs = [Math]::Round($data[0], 1)
        FirstContentMs = [Math]::Round($data[1], 1)
        IdleWorkingSetMiB = [Math]::Round($data[2], 2)
        IdlePeakMiB = [Math]::Round($data[3], 2)
        IdlePrivateBytesMiB = [Math]::Round($data[4], 2)
        IdleCpuPercent = [Math]::Round($data[5], 3)
        InitialWorkingSetMiB = [Math]::Round($data[6], 2)
        FinalWorkingSetMiB = [Math]::Round($data[7], 2)
        WindowSeconds = [Math]::Min(15, $Seconds)
        SampleSeconds = $Seconds
    }
} finally {
    if ($previous -ne [IntPtr]::Zero) {
        $null = [WinOrdoMetrics]::SetThreadDpiAwarenessContext($previous)
    }
    Remove-Item -LiteralPath $root -Recurse -Force
}
