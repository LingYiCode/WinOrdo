# Interactive Windows smoke test. Observe only the window we open, in memory.
# Start on a normal desktop and leave the test window alone until it closes.
param(
    [string]$Exe = ".\target\release\winordo.exe",
    [ValidateRange(1, 100)][int]$Rounds = 10,
    [switch]$SkipGuide,
    [switch]$MeasureFrames,
    [switch]$MeasureNavigation,
    [switch]$MeasureInteractions,
    [switch]$CheckCpu,
    [switch]$CheckSettings,
    [switch]$MeasureSettings,
    [switch]$ReducedMotion,
    [switch]$CheckShortcuts,
    [switch]$CheckCompact,
    [switch]$CheckPrivileges
)
$ErrorActionPreference = 'Stop'
if ($MeasureInteractions -and ($MeasureNavigation -or $MeasureFrames -or $SkipGuide)) {
    throw 'Run -MeasureInteractions separately from search and navigation tests.'
}
if (($CheckSettings -or $MeasureSettings) -and ($MeasureInteractions -or $MeasureNavigation -or $MeasureFrames -or $SkipGuide -or ($CheckSettings -and ($MeasureSettings -or $ReducedMotion)))) {
    throw 'Run the settings checks separately. Only -MeasureSettings takes -ReducedMotion.'
}
if ($CheckCpu -and ($CheckSettings -or $MeasureSettings -or $MeasureInteractions -or $MeasureNavigation -or $MeasureFrames -or $SkipGuide -or $ReducedMotion)) {
    throw 'Run -CheckCpu separately from the other window tests.'
}
if (($CheckShortcuts -or $CheckCompact) -and (($CheckShortcuts -and $CheckCompact) -or $CheckCpu -or $CheckSettings -or $MeasureSettings -or $MeasureInteractions -or $MeasureNavigation -or $MeasureFrames -or $SkipGuide -or $ReducedMotion)) {
    throw 'Run -CheckShortcuts and -CheckCompact separately from each other and the other window tests.'
}
if ($CheckPrivileges -and ($CheckShortcuts -or $CheckCompact -or $CheckCpu -or $CheckSettings -or $MeasureSettings -or $MeasureInteractions -or $MeasureNavigation -or $MeasureFrames -or $SkipGuide -or $ReducedMotion)) {
    throw 'Run -CheckPrivileges separately from the other window tests.'
}
Add-Type -AssemblyName System.Drawing
if (-not ("WinOrdoSearchTest" -as [type])) {
    Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Threading;

public static class WinOrdoSearchTest {
    struct Rect { public int X,Y,W,H; }
    [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr h, ref Point point);
    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr h, out Rect area);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll", EntryPoint="PostMessageW", ExactSpelling=true)] static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] static extern bool PrintWindow(IntPtr h, IntPtr dc, uint flags);
    [DllImport("user32.dll")] static extern uint GetDpiForWindow(IntPtr h);

    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int height, uint flags);
    static void Background(IntPtr h) {
        // HWND_BOTTOM and SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE.
        SetWindowPos(h,(IntPtr)1,0,0,0,0,0x13);
        if (GetForegroundWindow()==h) throw new Exception("The test window unexpectedly has foreground focus.");
    }
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr mode);

    static IntPtr Window(Process child) {
        child.Refresh();
        if (child.HasExited) throw new Exception("WinOrdo exited early.");
        var h = child.MainWindowHandle;
        uint pid;
        if (h == IntPtr.Zero || GetWindowThreadProcessId(h, out pid) == 0 || pid != child.Id)
            throw new Exception("Expected a test window.");
        return h;
    }

    static void Send(Process child, uint msg, int code, int pos) {
        if (!PostMessage(Window(child), msg, (IntPtr)code, (IntPtr)pos))
            throw new Exception("Failed to post input to the test window.");
    }

    static void Key(Process child, int code) {
        Send(child, 0x100, code, 1);
        Send(child, 0x101, code, 1);
        Thread.Sleep(430);
    }

    static void WaitForWindow(Process child) {
        for (int i = 0; i < 200; i++) {
            child.Refresh();
            if (child.HasExited || child.MainWindowHandle != IntPtr.Zero) break;
            Thread.Sleep(50);
        }
        Background(Window(child));
        Thread.Sleep(1200);
    }

    // Check the blue, violet and teal panels away from the logo, dial and satellites.
    // The centre artwork can change independently of the current step.
    static int StepScore(Process child, int expected) {
        var h = Window(child);
        Rect r;
        if (!GetClientRect(h, out r)) throw new Exception("Missing tour bounds.");
        using (var frame = new Bitmap(r.W,r.H))
        using (var graphics = Graphics.FromImage(frame)) {
            var dc = graphics.GetHdc();
            try {
                if (!PrintWindow(h,dc,3)) throw new Exception("Could not observe the tour.");
            } finally { graphics.ReleaseHdc(dc); }
            double scale = GetDpiForWindow(h) / 96.0;
            int x = r.W/2 - (int)((357 - 122 - 96) * scale);
            int y = r.H/2 + (r.H/scale < 700 ? (int)(20 * scale) : 0);
            int score = 0;
            for (int dy = -20; dy <= 20; dy += 4)
                for (int dx = -10; dx <= 10; dx += 2) {
                    var p = frame.GetPixel(x+(int)(dx*scale),y+(int)(dy*scale));
                    if (expected == 1 && p.B-p.R>70 && p.G-p.R>30) score++;
                    if (expected == 2 && p.B-p.G>50 && p.G-p.R<25) score++;
                    if (expected == 3 && p.G-p.R>60 && p.B-p.G<22) score++;
                }
            return score;
        }
    }

    static void CheckStep(Process child, int expected) {
        int score = StepScore(child,expected);
        if (score<80) throw new Exception("Expected tour step " + expected + ", matched " + score + "/121.");
    }

    static void TourOption(Process child, bool density) {
        var h = Window(child);
        Rect r;
        if (!GetClientRect(h,out r)) throw new Exception("Missing window.");
        var scale=GetDpiForWindow(h)/96.0;
        // Welcome tour is centred with a smaller bottom inset on short windows.
        var dx=density ? 310 : 215;
        // Motion lives on Welcome. The density switch sits under the three
        // optional problem choices on Explore. Coordinates are relative to the panel centre.
        var dy=(r.H/scale < 700 ? 20 : 0) + (density ? 112 : 104);
        int pos = (r.W/2+(int)(dx*scale))+(r.H/2+(int)(dy*scale))*65536;
        Send(child,0x200,0,pos);
        Thread.Sleep(100);
        Send(child,0x201,1,pos);
        Thread.Sleep(50);
        Send(child,0x202,0,pos);
        Thread.Sleep(510);
    }

    // Isolate the Windows profile of each child without changing the test host.
    static ProcessStartInfo TestStart(string path, bool compact=false) {
        var start = new ProcessStartInfo(path,compact ? "--no-activate --compact-test" : "--no-activate");
        start.WorkingDirectory = System.IO.Path.GetDirectoryName(path);
        start.UseShellExecute = false;
        string profile = System.IO.Path.Combine(start.WorkingDirectory,"local");
        System.IO.Directory.CreateDirectory(profile);
        start.EnvironmentVariables["LOCALAPPDATA"] = profile;
        return start;
    }

    public static void Tour(string path, bool skip) {
        var start = TestStart(path);
        using (var child=Process.Start(start)) {
            try {
                WaitForWindow(child);
                CheckStep(child,1);
                if (skip) {
                    Key(child,27);
                } else {
                    TourOption(child,false);
                    Key(child,39);
                    CheckStep(child,2);
                    Key(child,37);
                    CheckStep(child,1);
                    Key(child,39);
                    CheckStep(child,2);
                    TourOption(child,true);
                    Key(child,39);
                    CheckStep(child,3);
                    Key(child,13);
                    Key(child,112);
                    CheckStep(child,1);
                    Key(child,27);
                }
            } finally {
                if (!child.HasExited) {
                    child.CloseMainWindow();
                    if (!child.WaitForExit(6000)) throw new Exception("Tour did not close.");
                }
            }
        }
    }

    // Count text contrast in the left part of the results, avoiding the
    // title bar, row count, status bar, and centred empty-state message.
    static int Ink(Process child, Bitmap frame, Graphics g) {
        var dc = g.GetHdc();
        try {
            if (!PrintWindow(Window(child), dc, 3)) throw new Exception("PrintWindow failed.");
        } finally { g.ReleaseHdc(dc); }
        int score = 0;
        for (int y = frame.Height*2/5; y < frame.Height*3/4; y += 5)
            for (int x = frame.Width/12; x < frame.Width/3; x += 5)
                if (Math.Abs(frame.GetPixel(x,y).G - frame.GetPixel(x,y+2).G) > 45) score++;
        return score;
    }

    // PostMessage only queues input. One PrintWindow sample can still see
    // the previous presentation when Windows delays a background redraw.
    static double ObserveList(Process child, Bitmap frame, Graphics g, bool populated,
                              int threshold, Stopwatch t) {
        int score;
        do {
            score = Ink(child, frame, g);
            if ((score > threshold) == populated)
                return t.Elapsed.TotalMilliseconds;
            Thread.Sleep(t.ElapsedMilliseconds > 200 ? 20 : 1);
        } while (t.ElapsedMilliseconds < 2000);
        throw new Exception(String.Format(
            "Expected a {0} list within 2 s. Text contrast score {1}, threshold {2}.",
            populated ? "populated" : "blank", score, threshold));
    }

    static double Change(Process child, Bitmap frame, Graphics g, int key, int threshold) {
        Thread.Sleep(100);
        var t = Stopwatch.StartNew();
        if (key == '~') Send(child, 0x102, key, 1);
        else {
            Send(child, 0x100, key, 1);
            Send(child, 0x101, key, 1);
        }
        return ObserveList(child, frame, g, key != '~', threshold, t);
    }

    static void Click(Process child, int x, int y) {
        if (GetForegroundWindow()==Window(child)) throw new Exception("Test received foreground focus.");
        int pos=x+y*65536;
        Send(child,0x200,0,pos);
        Thread.Sleep(55);
        Send(child,0x201,1,pos);
        Thread.Sleep(48);
        Send(child,0x202,0,pos);
        Thread.Sleep(450);
    }

    // Locate the light theme's solid blue root inside the diagram only.
    // Measure its width to infer the current zoom. Read the window once,
    // outside the timed transitions. No service names are collected.
    static Point RootButton(Process child) {
        var h=Window(child);
        Rect r;
        double scale=GetDpiForWindow(h)/96.0;
        if (!GetClientRect(h,out r)) throw new Exception("Missing diagram bounds.");
        using(var bmp=new Bitmap(r.W,r.H))
        using(var g=Graphics.FromImage(bmp)) {
            var dc=g.GetHdc();
            try {
                if(!PrintWindow(h,dc,3)) throw new Exception("Could not observe diagram.");
            } finally { g.ReleaseHdc(dc); }
            int left=r.W, top=r.H, right=0, bottom=0;
            for (int x=(int)(225*scale);x<r.W-(int)(28*scale);x+=2) {
                int count=0, lo=r.H, hi=0;
                for(int y=(int)(205*scale);y<r.H-(int)(124*scale);y+=2){
                    Color p=bmp.GetPixel(x,y);
                    // The root is the only large, opaque blue area. Allow
                    // palette tuning without hard-coding a single RGB value.
                    if(p.B<160 || p.B-p.R<115 || p.B-p.G<75 || p.G-p.R<25) continue;
                    count++;
                    lo=Math.Min(lo,y);
                    hi=Math.Max(hi,y);
                }
                if(count<14*scale) continue;
                left=Math.Min(left,x);
                right=Math.Max(right,x);
                top=Math.Min(top,lo);
                bottom=Math.Max(bottom,hi);
            }
            var width=right-left+2;
            if(width<84*scale || width>215*scale || Math.Abs((bottom-top)*194.0/width-78)>9)
                throw new Exception("Expected a visible service root. Check the local SCM inventory.");
            var dx=Math.Max(15*scale,22.0*width/194);
            return new Point(right+(int)Math.Round(dx),(top+bottom)/2);
        }
    }

    public static void Interactions(string path,int rounds) {
        var start = TestStart(path);
        start.EnvironmentVariables["WINORDO_FRAME_METRICS"]="1";
        using(var child=Process.Start(start)) {
            try {
                WaitForWindow(child);
                CheckStep(child,1);
                for(int i=0;i<rounds;i++){
                    Key(child,39); CheckStep(child,2);
                    Key(child,39); CheckStep(child,3);
                    Key(child,37); CheckStep(child,2);
                    Key(child,37); CheckStep(child,1);
                }
                Key(child,27);
                var h=Window(child);
                Rect r;
                double scale=GetDpiForWindow(h)/96.0;
                if(!GetClientRect(h,out r) || r.W/scale<880 || r.H/scale<580)
                    throw new Exception("This test requires at least 880 x 580 logical pixels.");
                Click(child,(int)((r.W/scale<1000?330:501)*scale),(int)(73*scale));
                Thread.Sleep(650);
                var junction=RootButton(child);
                // Intentionally keep the exact same pointer coordinates for
                // collapse and reopen. A jumping toggle will fail this check.
                for(int i=0;i<rounds*2;i++) Click(child,junction.X,junction.Y);
            } finally {
                if(!child.HasExited) {
                    child.CloseMainWindow();
                    if(!child.WaitForExit(6000)) throw new Exception("Could not close interaction test.");
                }
            }
        }
    }

    // Compare small regions in our own window. Never persist screen data
    // or return names, process identifiers or other inventory information.
    static long Region(Process child, int x, int y, int width, int height, bool checkWhite = false, bool countBlue = false) {
        var h=Window(child);
        Rect area;
        if(!GetClientRect(h,out area)) throw new Exception("Missing test window.");
        double dpi=GetDpiForWindow(h)/96.0;
        using (var frame=new Bitmap(area.W,area.H))
        using (var graphics=Graphics.FromImage(frame)) {
            var dc=graphics.GetHdc();
            try {
                if(!PrintWindow(h,dc,3)) throw new Exception("Could not read the test window.");
            } finally { graphics.ReleaseHdc(dc); }
            long result=0;
            for(int j=(int)(y*dpi); j<(int)((y+height)*dpi); j++)
                for(int i=(int)(x*dpi); i<(int)((x+width)*dpi); i++) {
                    var pixel=frame.GetPixel(i,j);
                    if (countBlue) {
                        if (pixel.B-pixel.R>100 && pixel.B-pixel.G>60) result++;
                        continue;
                    }
                    int green=pixel.G;
                    if (checkWhite && green < 245) return 0;
                    result=unchecked(result*31+green);
                }
            return checkWhite ? 1 : result;
        }
    }

    static void ExpectFile(string file,string value) {
        if(!System.IO.File.ReadAllText(file).Contains(value)) throw new Exception("Missing " + value);
    }

    // A background PrintWindow call can briefly see a transitional frame.
    // Only compare two consecutive, identical presentations of the timestamp.
    static long RefreshStamp(Process child) {
        long last=0;
        for(int i=0;i<20;i++) {
            long current=Region(child,245,278,122,22);
            if(current!=0 && current==last) return current;
            last=current;
            Thread.Sleep(75);
        }
        throw new Exception("The last refresh timestamp did not settle.");
    }

    static long WaitForRead(Process child, long previous, int timeoutMs) {
        var timer=Stopwatch.StartNew();
        do {
            long current=RefreshStamp(child);
            if(current!=previous) return current;
            Thread.Sleep(125);
        } while(timer.ElapsedMilliseconds<timeoutMs);
        throw new Exception("The last refresh timestamp did not advance.");
    }

    static void SettingsControls(Process child, double dpi, string data) {
        string config=System.IO.Path.Combine(data,"config.toml");
        string prefs=System.IO.Path.Combine(data,"interface.toml");
        string updates=System.IO.Path.Combine(data,"updates.toml");
        Key(child,35); // End opens About.
        Click(child,(int)(817*dpi),(int)(305*dpi));
        ExpectFile(updates,"automatic = true");
        Click(child,(int)(817*dpi),(int)(305*dpi));
        ExpectFile(updates,"automatic = false");
        Key(child,36);
        Click(child,(int)(91*dpi),(int)(260*dpi));
        Func<long> preview = () => Region(child,260,328,180,40); // First sample row
        long initial=preview();
        // A held Enter can outlive Quick Jump. Check only the offline preview.
        Send(child,0x100,13,0x40000001);
        Thread.Sleep(550);
        long repeated=preview();
        Send(child,0x101,13,1);
        if(repeated!=initial) throw new Exception("Held Enter activated the settings preview.");
        Click(child,(int)(740*dpi),(int)(221*dpi));
        ExpectFile(prefs,"reduced_motion = true");
        if(initial==preview()) throw new Exception("The motion preview did not change.");
        Key(child,13);
        if(initial!=preview()) throw new Exception("Enter did not switch the preview back.");
        Key(child,37);
        ExpectFile(prefs,"reduced_motion = false");
        Key(child,37);
        if(System.IO.File.ReadAllText(prefs).Contains("reduced_motion")) throw new Exception("System motion override remained.");
        Key(child,39);
        Key(child,40);
        Click(child,(int)(541*dpi),(int)(219*dpi));
        ExpectFile(config,"refresh_seconds = 30");
        // A read-only temporary config must not advance the active selection.
        System.IO.File.SetAttributes(config,System.IO.FileAttributes.ReadOnly);
        try {
            Key(child,39);
            ExpectFile(config,"refresh_seconds = 30");
            Key(child,27);
        } finally {
            System.IO.File.SetAttributes(config,System.IO.FileAttributes.Normal);
        }
        Key(child,37);
        ExpectFile(config,"refresh_seconds = 15");
        Thread.Sleep(4750);
        long first=RefreshStamp(child);
        var sinceF5=Stopwatch.StartNew();
        Key(child,116);
        long manual=WaitForRead(child,first,4000);
        // The old deadline is about 10 s after F5. The new deadline cannot
        // be earlier than 15 s after F5, even when the machine is busy.
        while(sinceF5.ElapsedMilliseconds<13000) Thread.Sleep(100);
        if(RefreshStamp(child)!=manual) throw new Exception("Old timer fired after F5.");
        WaitForRead(child,manual,8000);
        // Give the read time to finish and a new period to start.
        Thread.Sleep(900);
        Click(child,(int)(294*dpi),(int)(219*dpi));
        ExpectFile(config,"refresh_seconds = 0");
        long stopped=RefreshStamp(child);
        Thread.Sleep(16800);
        if(stopped!=RefreshStamp(child)) throw new Exception("Manual mode failed to cancel a scheduled read.");
        Click(child,(int)(773*dpi),(int)(278*dpi));
        WaitForRead(child,stopped,4000);
        Key(child,112);
        CheckStep(child,1);
        Key(child,27);
        Key(child,39);
        ExpectFile(config,"refresh_seconds = 15");
        Key(child,37);
        ExpectFile(config,"refresh_seconds = 0");
        Key(child,36); // Home returns to Appearance.
        string looks=System.IO.Path.Combine(data,"appearance.toml");
        long theme=Region(child,270,245,120,28);
        Click(child,(int)(782*dpi),(int)(345*dpi));
        ExpectFile(looks,"accent = \"lagoon\"");
        if(theme==Region(child,270,245,120,28)) throw new Exception("The theme sample did not adopt the accent.");
        Click(child,(int)(775*dpi),(int)(451*dpi));
        ExpectFile(looks,"large_rows = true");
        ExpectFile(looks,"accent = \"lagoon\"");
        System.IO.File.SetAttributes(looks,System.IO.FileAttributes.ReadOnly);
        try {
            Click(child,(int)(736*dpi),(int)(345*dpi));
            ExpectFile(looks,"accent = \"lagoon\"");
            Key(child,27);
        } finally {
            System.IO.File.SetAttributes(looks,System.IO.FileAttributes.Normal);
        }
        // Saving the next setting also verifies that the failed swatch did
        // not change the in-memory preference.
        Click(child,(int)(651*dpi),(int)(451*dpi));
        ExpectFile(looks,"large_rows = false");
        ExpectFile(looks,"accent = \"lagoon\"");
        ExpectFile(prefs,"reduced_motion = false");
    }

    static void Tabs(Process child, int count) {
        for (int i=0; i<count; i++) Key(child,9);
    }

    static void GuideKeyboard(Process child, string data) {
        string config = System.IO.Path.Combine(data,"config.toml");
        string prefs = System.IO.Path.Combine(data,"interface.toml");
        ExpectFile(config,"language = \"zh\"");
        ExpectFile(config,"theme = \"light\"");
        ExpectFile(prefs,"guide_completed = true");
        ExpectFile(prefs,"reduced_motion = false");
        ExpectFile(prefs,"dense_rows = false");

        Key(child,112); // F1 replays Welcome with focus on the dialog.
        CheckStep(child,1);
        Action<int,int,int> choose = (step,tabs,key) => {
            Tabs(child,tabs);
            CheckStep(child,step); // Never activate a control outside the expected guide page.
            Key(child,key);
        };
        choose(1,4,13); // English, Enter
        ExpectFile(config,"language = \"en\"");
        choose(1,3,32); // Dark, Space
        ExpectFile(config,"theme = \"dark\"");
        ExpectFile(config,"language = \"en\"");
        choose(1,3,13); // Reduced motion, Enter
        ExpectFile(prefs,"reduced_motion = true");
        Key(child,39); // Right moves to Explore and resets focus to the dialog.
        CheckStep(child,2);
        choose(2,6,32); // Compact rows, Space
        ExpectFile(prefs,"dense_rows = true");
        ExpectFile(prefs,"reduced_motion = true");
        Key(child,27);
        if (StepScore(child,2)>=80) throw new Exception("Esc did not dismiss the replayed tour.");
    }

    static void CheckCompact(Process child, IntPtr h, double dpi) {
        int width=(int)(805*dpi), height=(int)(396*dpi);
        Rect area;
        // Compensate once for the difference between outer and client dimensions.
        Action<int,int> resize = (w,hgt) => {
            if (!SetWindowPos(h,(IntPtr)1,0,0,w,hgt,0x12)) throw new Exception("Cannot resize test window.");
            Thread.Sleep(450);
        };
        resize(width,height);
        if (!GetClientRect(h,out area)) throw new Exception("Missing test window.");
        int extraWidth=width-area.W, extraHeight=height-area.H;
        Action<int> resizeClient = clientHeight => {
            resize(width+extraWidth,(int)(clientHeight*dpi)+extraHeight);
            if (!GetClientRect(h,out area) || Math.Abs(area.W/dpi-805)>1 || Math.Abs(area.H/dpi-clientHeight)>1)
                throw new Exception("Expected an 805 by " + clientHeight + " client area. Build with --features frame-metrics.");
        };
        resizeClient(396);

        // Look for the blue top border of each focused control, away from its text.
        Action<int,int,int,string> focus = (x,y,w,name) => {
            if (Region(child,x,y-4,w,8,countBlue:true)<w*dpi*0.6)
                throw new Exception("Focus outside the compact viewport: " + name);
        };
        // The chart's peak shortcut depends on event counts. Tab only, and
        // distinguish Timeline's focus border from blue bars by its white inset.
        Click(child,(int)(43*dpi),(int)(74*dpi)); // Overview
        Tabs(child,18);
        Func<bool> historyVisible = () => Region(child,310,315,66,8,countBlue:true)>=66*dpi*0.6
            && Region(child,310,324,66,2,true)==1;
        for (int i=0; i<5 && !historyVisible(); i++) Key(child,9);
        if (!historyVisible()) throw new Exception("Timeline focus did not scroll into the compact overview.");

        Click(child,area.W-(int)(40*dpi),(int)(74*dpi)); // Settings
        Key(child,35); // End
        focus(40,281,125,"About category");
        if (Region(child,204,287,7,12,countBlue:true)<12*dpi*0.75)
            throw new Exception("The six settings categories should fit without a scrollbar.");
        // Read only the active pane. The Shortcuts title stays above its scrolling list.
        Func<long> settingsBody = () => Region(child,235,196,180,34);
        Action<string,bool> pageSettings = (section,pinned) => {
            long top=settingsBody(), header=Region(child,235,156,125,25);
            Key(child,34);
            if (settingsBody()==top || (pinned && Region(child,235,156,125,25)!=header))
                throw new Exception("Cannot page through " + section);
            Key(child,33);
            if (settingsBody()!=top) throw new Exception("Page Up did not restore " + section);
        };
        pageSettings("About",false);
        Key(child,38);
        pageSettings("Access & data",false);
        Key(child,38);
        pageSettings("Shortcuts",true);
        Key(child,36); // Home
        focus(40,149,125,"Appearance category");
        pageSettings("Appearance",false);

        // Only the shorter viewport needs to scroll the categories.
        resizeClient(370);
        Key(child,35);
        focus(40,262,125,"About in the scrolling rail");
        // WM_MOUSEWHEEL takes screen coordinates. Post only to this background window.
        var wheel = new Point((int)(72*dpi),(int)(217*dpi));
        Send(child,0x200,0,(wheel.X & 65535) | (wheel.Y<<16));
        if (!ClientToScreen(h,ref wheel)) throw new Exception("Missing settings window.");
        Thread.Sleep(200);
        for (int tick=0; tick<7; tick++) {
            if (GetForegroundWindow()==h) throw new Exception("Test received foreground focus.");
            Send(child,0x20A,120<<16,(wheel.X & 65535) | (wheel.Y<<16));
            Thread.Sleep(72);
        }
        Send(child,0x200,0,5 | (5<<16));
        Thread.Sleep(610);
        // The blank right side of About loses its selection tint after scrolling away.
        if (Region(child,155,265,14,10,true)!=1) throw new Exception("Cannot scroll away from About.");
        Tabs(child,15);
        focus(40,262,125,"About after manual scrolling");
        // Sample the right focus edge clear of the scrollbar, even while it fades.
        if (Region(child,198,269,7,12,countBlue:true)<12*dpi*0.75)
            throw new Exception("Settings scrollbar overlaps the About focus border.");

        resizeClient(396);
        Click(child,area.W-(int)(92*dpi),(int)(185*dpi)); // Local release notes
        Func<long> title = () => Region(child,145,47,148,24);
        Func<long> paragraph = () => Region(child,111,98,272,33);
        long heading=title(), first=paragraph();
        Key(child,34); // Page Down
        if (title()!=heading || paragraph()==first) throw new Exception("Release notes did not page down.");
        Key(child,36); // Home
        if (title()!=heading || paragraph()!=first) throw new Exception("Home did not restore the opening paragraph.");
        Key(child,27);
        focus(692,169,64,"release notes after Escape");
        // A held Escape must not drop focus onto About's network action.
        Send(child,0x100,27,0x40000001);
        Send(child,0x101,27,1);
        Thread.Sleep(320);
        focus(692,169,64,"release notes after held Escape");
        Key(child,13); // Only the verified local notes button may be activated.
        if (title()!=heading || paragraph()!=first) throw new Exception("Enter did not reopen the local release notes.");
        Key(child,27);
        focus(692,169,64,"release notes after reopening");

        Tabs(child,2); // Automatic checks switch. Only Tab through links, never open them.
        for (int link=0; link<6; link++) {
            Key(child,9);
            focus(252+182*(link%3),317,130,"project link " + (link+1));
        }
        // The warning count is machine-dependent. Look for its text before tabbing.
        bool hasLimitations = Region(child,610,373,48,14,true)==0;
        Key(child,9);
        if (hasLimitations) {
            focus(610,366,48,"Data limitations in the footer");
            Key(child,9);
        }
        focus(720,366,56,"About and version in the footer");
        // Open Quick jump via its button and select only the navigator row.
        Action<string> jump = query => {
            Click(child,(int)(599*dpi),(int)(25*dpi));
            foreach (char c in query) Send(child,0x102,c,1);
            Thread.Sleep(430);
            // Sample the gap between icon and title, clear of variable task and service names.
            if (Region(child,154,134,5,12,true)!=0 || Region(child,154,179,5,12,true)!=1)
                throw new Exception("Expected the first Quick jump row for " + query);
            Click(child,(int)(350*dpi),(int)(141*dpi));
        };
        jump("Components");
        focus(616,317,130,"Components after Quick jump");
        long destination=settingsBody();
        Key(child,33); // Page Up after a deep link must move the same pane.
        if (settingsBody()==destination) throw new Exception("Quick jump content did not page up.");

        // Exact options reveal their whole group without applying the option.
        string data = System.IO.Path.Combine(child.StartInfo.WorkingDirectory,"winordo-data");
        jump("Dark");
        focus(318,195,240,"App theme after Quick jump");
        jump("Compact rows");
        focus(318,298,240,"Compact rows after Quick jump");
        ExpectFile(System.IO.Path.Combine(data,"config.toml"),"theme = \"light\"");
        ExpectFile(System.IO.Path.Combine(data,"interface.toml"),"dense_rows = false");

        Key(child,112); // F1
        CheckStep(child,1);
        Tabs(child,7);
        focus(615,277,90,"Dark theme");
        Tabs(child,3);
        focus(663,280,50,"Reduced motion");
        // The scrollbar must stay to the right of the gap between theme and motion controls.
        if (Region(child,722,265,5,4,true)!=1) throw new Exception("Guide scrollbar overlaps the controls.");
        Key(child,27);
    }

    public static void CheckShortcuts(string path, bool compact) {
        var start = TestStart(path,compact);
        if (compact) start.EnvironmentVariables["WINORDO_FRAME_METRICS"]="1";
        using (var child = Process.Start(start)) {
            try {
                WaitForWindow(child);
                var h = Window(child);
                double dpi = GetDpiForWindow(h)/96.0;
                if (compact) {
                    CheckCompact(child,h,dpi);
                    return;
                }
                if (!SetWindowPos(h,(IntPtr)1,0,0,(int)(880*dpi),(int)(590*dpi),0x12))
                    throw new Exception("Cannot resize shortcut test window.");
                Thread.Sleep(450);
                Rect area;
                if (!GetClientRect(h,out area)||Math.Abs(area.W/dpi-880)>8||Math.Abs(area.H/dpi-590)>8)
                    throw new Exception("Requires room for 880 by 590 logical pixels.");
                Action<int,int> click = (x,y) => Click(child,(int)(x*dpi),(int)(y*dpi));
                Func<long> heading = () => Region(child,16,111,90,24);

                // Open Ctrl+K via its button. Never change the desktop's modifier state.
                long home = heading();
                click(670,25);
                // Sample the blank centre of each row, away from labels and icons.
                Func<int,bool> selected = row => Region(child,350,158+45*row,36,12,true)==0;
                if (!selected(0) || selected(1)) throw new Exception("Quick jump did not open on the first item.");
                Key(child,9); // Tab
                if (selected(0) || !selected(1)) throw new Exception("Tab did not select the next item.");
                Key(child,34); // Page Down
                if (selected(1) || !selected(6)) throw new Exception("Page Down did not advance the selection.");
                // A typed query removes the placeholder and reveals the clear icon.
                // Neither check depends on the inventory or the number of results.
                if (Region(child,280,98,90,18,true)!=0 || Region(child,656,98,20,18,true)!=1)
                    throw new Exception("Expected an empty quick jump input.");
                foreach (char c in "windows") Send(child,0x102,c,1);
                Thread.Sleep(430);
                if (Region(child,280,98,90,18,true)!=1 || Region(child,656,98,20,18,true)!=0)
                    throw new Exception("Quick jump lost text input after Tab and Page Down.");
                Key(child,27);
                if (heading()!=home) throw new Exception("Esc did not return to the overview.");

                // On Services, Tab through Back and Search to Quick jump.
                // Verify its top focus border before sending Enter to the test window.
                click(121,73);
                long services = heading();
                Func<bool> quickFocused = () => Region(child,666,5,16,8,true)==0;
                if (services==home || quickFocused()) throw new Exception("Expected Services with no quick jump focus.");
                for (int i=0; i<3; i++) Key(child,9);
                if (!quickFocused()) throw new Exception("Tab did not focus Quick jump.");
                Action reopen = () => {
                    Key(child,13);
                    if (!selected(0) || selected(1)) throw new Exception("Enter did not open Quick jump.");
                };
                reopen();
                Key(child,27);
                if (heading()!=services || !quickFocused()) throw new Exception("Esc lost the Quick jump button focus.");
                reopen();
                click(60,122); // Backdrop over the non-interactive page heading.
                if (heading()!=services) throw new Exception("Clicking outside did not cancel Quick jump.");
                reopen(); // Mouse dismissal hides the keyboard ring, but keeps the opener focused.
                Key(child,13); // Select the first page, Overview, without restoring the opener.
                if (heading()!=home || quickFocused()) throw new Exception("Selecting a result did not transfer focus to Overview.");

                // A space must reach the input without changing Enter's destination.
                click(670,25);
                Key(child,9);
                if (selected(0) || !selected(1)) throw new Exception("Expected Services in Quick jump.");
                Send(child,0x102,' ',1); // WM_CHAR
                Thread.Sleep(250);
                if (Region(child,280,98,90,18,true)!=1 || Region(child,656,98,20,18,true)!=0)
                    throw new Exception("Quick jump did not receive the space.");
                Key(child,13);
                if (heading()!=services) throw new Exception("A space changed the Quick jump destination.");

                // Compare the unfocused search field, independent of installed services.
                Func<long> query = () => Region(child,324,15,165,20);
                long blank = query();
                click(440,25);
                foreach (char c in "network") Send(child,0x102,c,1);
                click(121,73); // Select the current Services tab again.
                long filtered = query();
                if (filtered==blank) throw new Exception("The Services tab lost the search filter.");
                click(670,25);
                Key(child,9);
                if (selected(0) || !selected(1)) throw new Exception("Expected Services in Quick jump.");
                Key(child,13);
                if (heading()!=services || query()!=filtered)
                    throw new Exception("Quick jump reset the current Services filter.");

                click(255,73); // Calendar, month view
                Func<long> date = () => Region(child,611,161,90,20);
                long today = date();
                long month = Region(child,413,112,90,22);
                Key(child,37); // Left
                long yesterday = date();
                if (yesterday==today) throw new Exception("Left did not change the selected date.");
                Key(child,38); // Up
                long earlier = date();
                if (earlier==yesterday || earlier==today) throw new Exception("Up did not move to the previous week.");
                Key(child,40); // Down
                if (date()!=yesterday) throw new Exception("Down did not reverse the week change.");
                Key(child,36); // Home
                if (date()!=today) throw new Exception("Home did not restore today's date.");
                Key(child,33); // Page Up
                if (date()==today || Region(child,413,112,90,22)==month)
                    throw new Exception("Page Up did not change the calendar month.");
                Key(child,36);
                if (date()!=today || Region(child,413,112,90,22)!=month)
                    throw new Exception("Home did not restore today's month and date.");

                // Only open the initial form and cancel it. Never preview or submit a task.
                click(196,75);
                long tasks = heading();
                // The Tasks tab tooltip can cast a faint shadow on the toolbar.
                // Probe the path label to its left, ignoring near-white variations.
                Func<bool> pathLabel = () => Region(child,144,129,43,13,true)==0;
                if (pathLabel()) throw new Exception("Expected a clear task toolbar.");
                // Tab to New task. Both edges must change while the solid fill
                // stays unchanged. Never send Enter to an unverified control.
                Func<long> topEdge = () => Region(child,802,104,26,5);
                Func<long> bottomEdge = () => Region(child,802,136,26,5);
                Func<long> fill = () => Region(child,802,110,26,3);
                long top = topEdge(), bottom = bottomEdge(), blue = fill();
                for (int i=0; i<16; i++) Key(child,9);
                long focusedTop = topEdge(), focusedBottom = bottomEdge();
                if (focusedTop==top || focusedBottom==bottom || fill()!=blue || heading()!=tasks || pathLabel())
                    throw new Exception("Tab did not focus New task.");
                Key(child,13);
                if (heading()==tasks || !pathLabel())
                    throw new Exception("The new task editor did not open.");
                Key(child,27);
                if (heading()!=tasks || pathLabel())
                    throw new Exception("Esc did not cancel the new task editor.");
                if (topEdge()!=focusedTop || bottomEdge()!=focusedBottom || fill()!=blue)
                    throw new Exception("Esc lost the New task button focus.");
                Key(child,13);
                if (heading()==tasks || !pathLabel())
                    throw new Exception("Enter did not reopen the new task editor.");
                click(166,498); // Cancel at the lower left of the initial form.
                if (heading()!=tasks || pathLabel())
                    throw new Exception("Cancel did not close the new task editor.");

                GuideKeyboard(child,System.IO.Path.Combine(start.WorkingDirectory,"winordo-data"));
            } finally {
                if (!child.HasExited) {
                    child.CloseMainWindow();
                    if (!child.WaitForExit(6000)) throw new Exception("Could not close shortcut test.");
                }
            }
        }
    }

    // Exercise the short-window layout without depending on specific CPU values.
    // Pin the top readings before filtering. Background sampling continues.
    public static double CheckCpu(string path) {
        var start = TestStart(path);
        using (var child = Process.Start(start)) {
            try {
                WaitForWindow(child);
                var h = Window(child);
                double dpi = GetDpiForWindow(h)/96.0;
                if (!SetWindowPos(h,(IntPtr)1,0,0,(int)(880*dpi),(int)(590*dpi),0x12))
                    throw new Exception("Cannot resize CPU test window.");
                Thread.Sleep(450);
                Rect area;
                if (!GetClientRect(h,out area)||Math.Abs(area.W/dpi-880)>8||Math.Abs(area.H/dpi-590)>8)
                    throw new Exception("Requires room for 880 by 590 logical pixels.");
                Action<int,int> click = (x,y) => {
                    Click(child,(int)(x*dpi),(int)(y*dpi));
                    Send(child,0x200,0,(int)(4*dpi)+(int)(110*dpi)*65536);
                    Thread.Sleep(230);
                };
                click(121,73); // Services
                click(325,122); // Usage, in the switch beside the Services heading
                Thread.Sleep(3400);
                long inactive = Region(child,45,158,70,20);
                click(104,168); // Switch from service CPU to system CPU
                long active = Region(child,45,158,70,20);
                if (active==inactive) throw new Exception("CPU scope did not change.");
                long live = Region(child,741,158,91,20);
                click(815,277); // Pause
                if (live==Region(child,741,158,91,20)) throw new Exception("No selected timestamp.");
                long pinned = Region(child,32,156,670,25);
                long filter = Region(child,126,265,56,20);
                click(153,275); // Shared only
                if (filter==Region(child,126,265,56,20)) throw new Exception("Filter did not change.");
                if (pinned!=Region(child,32,156,670,25)) throw new Exception("Filter changed the top readings.");
                Thread.Sleep(3400);
                if (pinned!=Region(child,32,156,670,25)) throw new Exception("Paused readings advanced.");
                click(803,277); // Live
                if (live!=Region(child,741,158,91,20)) throw new Exception("Live action did not return.");
                click(786,169); // Start a one-off comparison
                if (active==Region(child,45,158,70,20)) throw new Exception("Missing CPU overlay.");
                Key(child,27);
                Thread.Sleep(3200);
                if (active!=Region(child,45,158,70,20)) throw new Exception("Cancelled comparison reappeared.");
                click(786,169);
                // Keep the observation inside the countdown, outside entrance and exit animations.
                child.Refresh();
                var before = child.TotalProcessorTime;
                var watch = Stopwatch.StartNew();
                Thread.Sleep(2100);
                child.Refresh();
                double usage = (child.TotalProcessorTime-before).TotalMilliseconds*100 /
                    (watch.Elapsed.TotalMilliseconds*Environment.ProcessorCount);
                Thread.Sleep(1100);
                // A result has a tall light panel. A progress or error dialog is much shorter.
                if (active==Region(child,45,158,70,20)||Region(child,132,184,6,6,true)!=1)
                    throw new Exception("Expected a CPU ranking.");
                Key(child,27);
                if (active!=Region(child,45,158,70,20)) throw new Exception("Could not close CPU results.");
                return usage;
            } finally {
                if (!child.HasExited) {
                    child.CloseMainWindow();
                    if (!child.WaitForExit(6000)) throw new Exception("Could not close CPU test.");
                }
            }
        }
    }

    // A marked launch can only save the next-start preference. Never run an
    // unmarked process or send input outside our own background test window.
    static void CheckPrivileges(Process child, Rect area, double dpi) {
        var start = child.StartInfo;
        string file = System.IO.Path.Combine(start.EnvironmentVariables["LOCALAPPDATA"],"WinOrdo","elevation.toml");
        string data = System.IO.Path.Combine(start.WorkingDirectory,"winordo-data");
        int x=(int)Math.Round(area.W/dpi/2)+311, y=(int)Math.Round(area.H/dpi/2)-110;
        Action<int,int> click = (a,b) => Click(child,(int)(a*dpi),(int)(b*dpi));
        Func<int,int,bool> on = (a,b) => Region(child,a-14,b-7,28,14,countBlue:true)>110*dpi*dpi;
        Action unsaved = () => {
            if (System.IO.File.Exists(file)) throw new Exception("Admin preference written before Finish.");
        };
        Action stage = () => {
            CheckStep(child,1);
            Key(child,39);
            CheckStep(child,2);
            Key(child,39);
            CheckStep(child,3);
            unsaved();
            if (on(x,y)) throw new Exception("Admin startup must default to off.");
            // Confirm the focus ring moved to this switch before pressing Space.
            // The next control checks for updates and must stay off.
            Tabs(child,2);
            long before=Region(child,x-24,y-16,48,32);
            Key(child,9);
            if (before==Region(child,x-24,y-16,48,32)) throw new Exception("Admin switch did not receive Tab focus.");
            Key(child,32);
            if (!on(x,y)) throw new Exception("Space did not select admin startup.");
            unsaved();
        };
        stage();
        click(x,y-45); // Skip
        ExpectFile(System.IO.Path.Combine(data,"interface.toml"),"guide_completed = true");
        unsaved();
        Key(child,112); // F1 must not restore a discarded choice.
        stage();
        Key(child,39); // Arrow navigation alone must not commit the switch.
        CheckStep(child,3);
        unsaved();
        Key(child,13); // Explicitly finish with focus on the guide itself.
        string consent=System.IO.File.ReadAllText(file);
        if (!consent.Contains("request_uac_for") ||
            !(consent.Contains("'"+start.FileName+"'") || consent.Contains("\""+start.FileName.Replace("\\","\\\\")+"\"")))
            throw new Exception("Missing consent for the test executable.");
        ExpectFile(System.IO.Path.Combine(data,"updates.toml"),"automatic = false");

        click(840,74);
        Key(child,35);
        Key(child,38); // Access & data
        int sx=(int)Math.Round(area.W/dpi)-51;
        if (!on(sx,204)) throw new Exception("Saved choice missing from Access & data.");
        click(sx,204);
        if (on(sx,204)) throw new Exception("The admin startup switch stayed on.");
        ExpectFile(file,"request_uac_for = []");
    }

    public static void Settings(string path,int rounds,bool measure,bool privileges) {
        var start = TestStart(path);
        if(measure) start.EnvironmentVariables["WINORDO_FRAME_METRICS"]="1";
        using(var child=Process.Start(start)){
            try {
                WaitForWindow(child);
                var h=Window(child);
                double dpi=GetDpiForWindow(h)/96.0;
                if(!SetWindowPos(h,(IntPtr)1,0,0,(int)(880*dpi),(int)(590*dpi),0x12))
                    throw new Exception("Could not resize settings window.");
                Thread.Sleep(450);
                Rect area;
                if(!GetClientRect(h,out area)||Math.Abs(area.W/dpi-880)>8||Math.Abs(area.H/dpi-590)>8)
                    throw new Exception("Requires a desktop with room for 880 by 590 logical pixels.");
                if (privileges) {
                    CheckPrivileges(child,area,dpi);
                    return;
                }
                Click(child,(int)(840*dpi),(int)(74*dpi));
                if(measure) {
                    for(int i=0;i<rounds;i++) {
                        // The 42px items in the compact rail have a 4px gap.
                        // Profile the pointer path separately from instant keyboard changes.
                        foreach(int index in new[]{1,2,3,4,5,4,3,2,1,0})
                            Click(child,(int)(91*dpi),(int)((213+46*index)*dpi));
                        foreach(int k in new[]{40,40,40,40,40,38,38,38,38,38}) Key(child,k);
                    }
                } else {
                    SettingsControls(child,dpi,System.IO.Path.Combine(start.WorkingDirectory,"winordo-data"));
                }
            } finally {
                if(!child.HasExited){
                    child.CloseMainWindow();
                    if(!child.WaitForExit(6000)) throw new Exception("Could not close settings test.");
                }
            }
        }
    }

    public static void Navigation(string path,int rounds) {
        var start = TestStart(path);
        start.EnvironmentVariables["WINORDO_FRAME_METRICS"]="1";
        using(var child=Process.Start(start)){
            try {
                WaitForWindow(child);
                var h=Window(child);
                Rect area;
                double dpi=GetDpiForWindow(h)/96.0;
                if(!GetClientRect(h,out area) || area.W/dpi < 800)
                    throw new Exception("Navigation requires 800 logical pixels.");
                // Only the read-only top navigation strip of this isolated
                // process. Never send keys to the foreground window.
                var tabs=area.W/dpi<1000 ? new[]{118,189,330,399,46}:new[]{188,305,501,605,71};
                for(int i=0;i<rounds;i++){
                    foreach(int x in tabs){
                        if(GetForegroundWindow()==h) throw new Exception("Test received foreground focus.");
                        int pos=(int)(x*dpi)+(int)(73*dpi)*65536;
                        Send(child,0x200,0,pos);
                        Thread.Sleep(70);
                        Send(child,0x201,1,pos);
                        Thread.Sleep(48);
                        Send(child,0x202,0,pos);
                        Thread.Sleep(390);
                    }
                }
            } finally {
                if(!child.HasExited){
                    child.CloseMainWindow();
                    if(!child.WaitForExit(6000))throw new Exception("Could not close navigation test.");
                }
            }
        }
    }

    public static double[] Run(string path, int rounds, bool frames) {
        var start = TestStart(path);
        if (frames) start.EnvironmentVariables["WINORDO_FRAME_METRICS"]="1";
        using (var child = Process.Start(start)) {
            try {
                WaitForWindow(child);
                Thread.Sleep(800);
                var h = Window(child);
                Rect area;
                if (!GetClientRect(h, out area) || area.W < 600 || area.H < 400)
                    throw new Exception("The window is too small to sample.");
                int pos = area.W / 2 + (int)(26 * GetDpiForWindow(h) / 96) * 65536;
                Send(child, 0x200, 0, pos);
                Send(child, 0x201, 1, pos);
                Thread.Sleep(50);
                Send(child, 0x202, 0, pos);
                Thread.Sleep(120);
                foreach (char c in "windows") Send(child, 0x102, c, 1);
                Thread.Sleep(500);
                using (var frame = new Bitmap(area.W, area.H))
                using (var graphics = Graphics.FromImage(frame)) {
                    int baseline = Ink(child, frame, graphics);
                    if (baseline < 12) throw new Exception("No readable Windows results.");
                    int threshold = baseline / 5;
                    if (frames) {
                        // Do not block presentation with PrintWindow during
                        // the measured input burst. Verify the result at the end.
                        for (int i=0; i<rounds; i++) {
                            Send(child,0x102,'~',1);
                            Thread.Sleep(111);
                            Send(child,0x100,8,1);
                            Send(child,0x101,8,1);
                            Thread.Sleep(111);
                        }
                        ObserveList(child,frame,graphics,true,threshold,Stopwatch.StartNew());
                        var last = Stopwatch.StartNew();
                        Send(child,0x102,'~',1);
                        Thread.Sleep(220);
                        ObserveList(child,frame,graphics,false,threshold,last);
                        Key(child,27);
                        ObserveList(child,frame,graphics,true,threshold,Stopwatch.StartNew());
                        return null;
                    }
                    var samples = new List<double>();
                    for (int i = 0; i < rounds; i++) {
                        samples.Add(Change(child, frame, graphics, '~', threshold));
                        samples.Add(Change(child, frame, graphics, 8, threshold));
                    }
                    Change(child, frame, graphics, '~', threshold);
                    double escape = Change(child, frame, graphics, 27, threshold);
                    samples.Sort();
                    return new double[] {samples[samples.Count/2],
                        samples[(int)Math.Ceiling(samples.Count*0.95)-1], escape};
                }
            } finally {
                if (!child.HasExited) {
                    child.CloseMainWindow();
                    child.WaitForExit(5000);
                }
            }
        }
    }
}
'@
}
$app = Get-Item -LiteralPath $Exe
if ($app.VersionInfo.ProductName -ne 'WinOrdo') { throw "Expected a WinOrdo build." }
# Launch the executable in an empty, uniquely named folder. The current
# portable preferences and SQLite history are outside the test directory.
$root = Join-Path ([IO.Path]::GetTempPath()) ("WinOrdo-test-" + [Guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $root
$previous = [WinOrdoSearchTest]::SetThreadDpiAwarenessContext([IntPtr](-4))
try {
    $file = Join-Path $root 'WinOrdo.exe'
    $data = Join-Path $root 'winordo-data'
    $prefs = Join-Path $data 'interface.toml'
    # Keep isolated UI tests offline, even when a long test spans the first minute.
    $null = New-Item -ItemType Directory -Path $data
    Set-Content -LiteralPath (Join-Path $data 'updates.toml') -Encoding Ascii -Value 'automatic = false'
    Copy-Item -LiteralPath $app.FullName -Destination $file
    if ($CheckPrivileges) {
        Set-Content -LiteralPath $prefs -Encoding Ascii -Value 'reduced_motion = true'
        Set-Content -LiteralPath (Join-Path $data 'config.toml') -Encoding Ascii -Value @('theme = "light"', 'language = "zh"')
    } elseif ($CheckCpu -or $CheckShortcuts -or $CheckCompact -or $CheckSettings -or $MeasureSettings) {
        $value = ($ReducedMotion.IsPresent -or $CheckCompact).ToString().ToLowerInvariant()
        Set-Content -LiteralPath $prefs -Encoding Ascii -Value @('guide_completed = true', ("reduced_motion = " + $value))
        Set-Content -LiteralPath (Join-Path $data 'config.toml') -Encoding Ascii -Value @('theme = "light"', 'refresh_seconds = 0')
        if ($CheckShortcuts -or $CheckCompact) {
            Add-Content -LiteralPath (Join-Path $data 'config.toml') -Encoding Ascii -Value 'language = "zh"'
            Add-Content -LiteralPath $prefs -Encoding Ascii -Value 'dense_rows = false'
        }
    } elseif ($MeasureInteractions) {
        $value = $ReducedMotion.IsPresent.ToString().ToLowerInvariant()
        Set-Content -LiteralPath $prefs -Encoding Ascii -Value ("reduced_motion = " + $value)
        Set-Content -LiteralPath (Join-Path $data 'config.toml') -Encoding Ascii -Value 'theme = "light"'
    } elseif ($SkipGuide -or $MeasureNavigation) {
        Set-Content -LiteralPath $prefs -Encoding Ascii -Value 'guide_completed = true'
    } else {
        [WinOrdoSearchTest]::Tour($file, $true)
        if ((Get-Content -LiteralPath $prefs -Raw) -notmatch 'guide_completed = true') {
            throw 'Skipping the welcome tour did not persist.'
        }
        Remove-Item -LiteralPath $prefs
        [WinOrdoSearchTest]::Tour($file, $false)
        $content = Get-Content -LiteralPath $prefs -Raw
        if ($content -notmatch 'guide_completed = true' -or $content -notmatch 'dense_rows = true' -or $content -notmatch 'reduced_motion = false') {
            throw 'Welcome tour did not save the selection and finish by keyboard.'
        }
    }
    if ($CheckShortcuts -or $CheckCompact) {
        [WinOrdoSearchTest]::CheckShortcuts($file, $CheckCompact.IsPresent)
    } elseif ($CheckCpu) {
        $cpu = [WinOrdoSearchTest]::CheckCpu($file)
    } elseif ($CheckSettings -or $MeasureSettings -or $CheckPrivileges) {
        [WinOrdoSearchTest]::Settings($file, $Rounds, $MeasureSettings.IsPresent, $CheckPrivileges.IsPresent)
    } elseif ($MeasureInteractions) {
        [WinOrdoSearchTest]::Interactions($file, $Rounds)
    } elseif ($MeasureNavigation) {
        $value = $ReducedMotion.IsPresent.ToString().ToLowerInvariant()
        Add-Content -LiteralPath $prefs -Encoding Ascii -Value ("reduced_motion = " + $value)
        [WinOrdoSearchTest]::Navigation($file, $Rounds)
    } else {
        $metrics = [WinOrdoSearchTest]::Run($file, $Rounds, $MeasureFrames.IsPresent)
    }
    if (Test-Path -LiteralPath (Join-Path $data 'history.sqlite3')) {
        throw 'Navigation unexpectedly created a history database.'
    }
    if ($CheckCompact) {
        if (!(Test-Path -LiteralPath (Join-Path $data 'frame-metrics.json'))) { throw 'Build with --features frame-metrics.' }
        [pscustomobject]@{ OverviewVisible=$true; AboutVisible=$true; NotesPaging=$true; ProjectLinks=6; GuideTheme=$true; GuideMotion=$true }
    } elseif ($CheckShortcuts) {
        [pscustomobject]@{ QuickTab=$true; QuickPageDown=$true; QuickInput=$true; QuickSpace=$true; QuickEscape=$true; QuickFocus=$true; SamePageFilter=$true; CalendarArrows=$true; CalendarPageUp=$true; CalendarHome=$true; EditorCancel=$true; EditorFocus=$true; GuideKeyboard=$true }
    } elseif ($CheckCpu) {
        [pscustomobject]@{ CpuScope=$true; Pause=$true; Filter=$true; Cancel=$true; Ranking=$true; CountdownProcessCpuPercent=[Math]::Round($cpu,3) }
    } elseif ($CheckPrivileges) {
        [pscustomobject]@{ AdminDefaultOff=$true; SkipDiscarded=$true; ExplicitFinish=$true; AccessRevoked=$true }
    } elseif ($CheckSettings) {
        [pscustomobject]@{ Preview=$true; Keyboard=$true; FailedSave=$true; F5=$true; AutoRefresh=$true; Manual=$true; Replay=$true; Accent=$true; ListText=$true }
    } elseif ($MeasureFrames -or $MeasureNavigation -or $MeasureInteractions -or $MeasureSettings) {
        $report = Join-Path $data 'frame-metrics.json'
        if (!(Test-Path -LiteralPath $report)) { throw 'Build the test EXE with --features frame-metrics.' }
        $summary = Get-Content -LiteralPath $report -Raw | ConvertFrom-Json
        if ($summary.DrawFrames -lt 2 -or $summary.InputFrames -lt 1) { throw 'Missing GPUI metrics.' }
        if ($MeasureInteractions -or $MeasureSettings) {
            if ($MeasureSettings) {
                $keys = $summary.SettingsKeys
                if ($keys.Started -ne 10*$Rounds -or $keys.Completed -ne 10*$Rounds -or
                        $keys.Frames -ne $keys.Completed -or $keys.IntermediateFrames -ne 0) {
                    throw "Every settings shortcut should settle on its first frame."
                }
            }
            $expected = if ($MeasureSettings) { @{Settings = 10*$Rounds} } else { @{Guide = 2+4*$Rounds; Branches = 2*$Rounds} }
            foreach ($key in $expected.Keys) {
                $result = $summary.$key
                if ($result.Started -ne $expected[$key] -or $result.Completed -ne $expected[$key]) {
                    throw "$key did not complete every interaction. Recorded $($result.Completed) of $($expected[$key])."
                }
                if ($ReducedMotion -and $result.Frames -ne $result.Completed) {
                    throw "$key should finish in one reduced-motion frame."
                }
                if (!$ReducedMotion -and $result.IntermediateFrames -lt $result.Completed) {
                    throw "$key had too few intermediate frames."
                }
            }
        }
        if ($MeasureNavigation) {
            if ($summary.PageChanges -ne 5*$Rounds -or $summary.CompletedChanges -ne 5*$Rounds) {
                throw "Top navigation did not complete every transition."
            }
            if ($ReducedMotion -and $summary.TransitionFrames -ne $summary.CompletedChanges) {
                throw "Reduced-motion transitions should finish in one frame."
            }
            if (!$ReducedMotion -and $summary.IntermediateFrames -lt $summary.CompletedChanges) {
                throw "Expected an animated transition between pages."
            }
        }
        $summary
    } else {
        [pscustomobject]@{
            GuideTested = -not $SkipGuide
            Samples = 2 * $Rounds
            InputToObservedListP50Ms = [Math]::Round($metrics[0], 1)
            InputToObservedListP95Ms = [Math]::Round($metrics[1], 1)
            EscRestoredResultsMs = [Math]::Round($metrics[2], 1)
        }
    }
} finally {
    if ($previous -ne [IntPtr]::Zero) {
        $null = [WinOrdoSearchTest]::SetThreadDpiAwarenessContext($previous)
    }
    Remove-Item -LiteralPath $root -Recurse -Force
}
