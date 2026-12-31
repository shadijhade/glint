# Runs the debug build of Glint on a profile of its own, past the right end of the screens and without taking the
# keyboard, and saves pictures of its window. The profile that you use Glint with isn't touched.
#
#   cargo build --locked -p glint -p glint-studio
#   powershell -ExecutionPolicy Bypass -File handover\look\look.ps1 -Studio
#
# -Studio puts the studio that was just built into that profile, signed with this checkout's own key
# (scripts/sign-plugin.mjs --dev), and opens it. -Tour is what Glint does before the picture, as GLINT_SELFTEST=fly:
# has it (crates/glint-ui/src/selftest.rs). -More are more variables for Glint, such as @{ GLINT_LANGUAGE = "ar" }.
param(
    [switch]$Studio,
    [string]$Tour = "",
    [string]$Mode = "dark",
    [string]$Name = "glint",
    [int]$First = 8000,
    [int]$Every = 2000,
    [int]$Shots = 1,
    [string]$Folder = "$env:TEMP\glint-look",
    [hashtable]$More = @{}
)
$ErrorActionPreference = "Stop"
$repo = (Resolve-Path "$PSScriptRoot\..\..").Path
$built = "$repo\target\ui\debug"
$roaming = "$Folder\profile\Roaming"
$data = "$roaming\com.shado.shadui-ripgrep"
$sample = "$Folder\sample"
New-Item -ItemType Directory -Force $data, "$Folder\profile\Local", "$Folder\look", "$sample\Pictures", "$sample\Notes", "$sample\Music" | Out-Null
"Hello" | Set-Content "$sample\read me.txt"
"# Notes`n`nSome words." | Set-Content "$sample\notes.md"
"a,b`n1,2" | Set-Content "$sample\table.csv"
"fn main() {}" | Set-Content "$sample\main.rs"

if ($Studio) {
    if (-not $Tour) { $Tour = "wait,do:OpenStudio,wait,wait,wait" }
    $plugin = "$data\plugins\theme-studio"
    New-Item -ItemType Directory -Force $plugin | Out-Null
    Copy-Item "$PSScriptRoot\plugin.json" $plugin -Force
    Copy-Item "$built\glint-theme-studio.exe" $plugin -Force
    $signed = & node "$repo\scripts\sign-plugin.mjs" $plugin --dev
    $key = ($signed | Select-String "GLINT_PLUGIN_NATIVE_KEY=(.+)$").Matches[0].Groups[1].Value.Trim()
    $More["GLINT_PLUGIN_NATIVE_KEY"] = $key
    $state = '{"state":{"settings":{"theme":"' + $Mode + '"},"allowedPlugins":{"theme-studio":{"may":["looks"]}}},"version":0}'
    [IO.File]::WriteAllText("$data\state.json", $state)
}
if (-not $Tour) { $Tour = "wait,wait,wait" }

Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class GL {
    public delegate bool EnumProc(IntPtr hwnd, IntPtr l);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, IntPtr l);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out RECT r);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr hwnd, IntPtr hdc, uint flags);
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int w, int h, uint flags);
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
    public static IntPtr Find(uint pid) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((h, l) => {
            uint p; GetWindowThreadProcessId(h, out p);
            if (p == pid && IsWindowVisible(h)) {
                RECT r; GetWindowRect(h, out r);
                if (r.R - r.L > 400 && r.B - r.T > 300) { found = h; return false; }
            }
            return true;
        }, IntPtr.Zero);
        return found;
    }
}
"@
[void][GL]::SetProcessDPIAware()
# A copy, so that a build can write the program while this one runs.
$exe = "$built\Glint-look.exe"
Copy-Item "$built\Glint.exe" $exe -Force
$info = New-Object System.Diagnostics.ProcessStartInfo
$info.FileName = $exe
$info.UseShellExecute = $false
$info.RedirectStandardError = $true
$info.EnvironmentVariables["APPDATA"] = $roaming
$info.EnvironmentVariables["LOCALAPPDATA"] = "$Folder\profile\Local"
$info.EnvironmentVariables["GLINT_SELFTEST"] = "fly:$sample|$Tour"
$info.EnvironmentVariables["GLINT_SELFTEST_PAUSE"] = "1500"
foreach ($key in $More.Keys) { $info.EnvironmentVariables[$key] = [string]$More[$key] }
$process = [System.Diagnostics.Process]::Start($info)
$errors = $process.StandardError.ReadToEndAsync()
try {
    $hwnd = [IntPtr]::Zero
    for ($try = 0; $try -lt 150 -and $hwnd -eq [IntPtr]::Zero; $try++) {
        Start-Sleep -Milliseconds 200
        if ($process.HasExited) { break }
        $hwnd = [GL]::Find([uint32]$process.Id)
    }
    if ($hwnd -eq [IntPtr]::Zero) { "no window (ended: $($process.HasExited))"; return }
    # SWP_NOZORDER | SWP_NOACTIVATE.
    [void][GL]::SetWindowPos($hwnd, [IntPtr]::Zero, 9000, 100, 1500, 950, 0x0004 -bor 0x0010)
    Start-Sleep -Milliseconds $First
    for ($shot = 0; $shot -lt $Shots; $shot++) {
        if ($shot -gt 0) { Start-Sleep -Milliseconds $Every }
        $rect = New-Object GL+RECT
        [void][GL]::GetWindowRect($hwnd, [ref]$rect)
        $bitmap = New-Object System.Drawing.Bitmap ($rect.R - $rect.L), ($rect.B - $rect.T)
        $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
        $hdc = $graphics.GetHdc()
        $ok = [GL]::PrintWindow($hwnd, $hdc, 2)
        $graphics.ReleaseHdc($hdc); $graphics.Dispose()
        $out = "$Folder\look\${Name}_$shot.png"
        $bitmap.Save($out, [System.Drawing.Imaging.ImageFormat]::Png); $bitmap.Dispose()
        "saved $out printed=$ok"
    }
} finally {
    if (-not $process.HasExited) { $process.Kill() }
    $process.WaitForExit(3000) | Out-Null
    $text = $errors.Result
    if ($text) { ($text -split "`n" | Where-Object { $_ -match "panic|ERROR|Shader|error:" } | Select-Object -First 15) -join "`n" }
}
