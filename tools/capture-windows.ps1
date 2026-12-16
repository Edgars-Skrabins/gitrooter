param(
    [Parameter(Mandatory = $true)][int]$ProcessId,
    [Parameter(Mandatory = $true)][string]$OutDir,
    [string]$Prefix = "window",
    [int]$Width = 0,
    [int]$Height = 0
)

Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
using System.Collections.Generic;
public static class GitRooterCapture {
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int cx, int cy, uint f);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, System.Text.StringBuilder s, int n);
  public struct RECT { public int L, T, R, B; }
  public static List<IntPtr> For(uint pid) {
    var list = new List<IntPtr>();
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); if (p == pid && IsWindowVisible(h)) list.Add(h); return true; }, IntPtr.Zero);
    return list;
  }
}
"@

New-Item -ItemType Directory -Force $OutDir | Out-Null
$index = 0
foreach ($handle in [GitRooterCapture]::For([uint32]$ProcessId)) {
    if ($Width -gt 0 -and $Height -gt 0) {
        [void][GitRooterCapture]::SetWindowPos($handle, [IntPtr]::Zero, 0, 0, $Width, $Height, 0x16)
        Start-Sleep -Milliseconds 1500
    }
    $rect = New-Object GitRooterCapture+RECT
    [void][GitRooterCapture]::GetWindowRect($handle, [ref]$rect)
    $w = $rect.R - $rect.L
    $h = $rect.B - $rect.T
    if ($w -lt 50 -or $h -lt 50) { continue }
    $title = New-Object System.Text.StringBuilder 256
    [void][GitRooterCapture]::GetWindowText($handle, $title, 256)
    $bitmap = New-Object System.Drawing.Bitmap $w, $h
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $hdc = $graphics.GetHdc()
    [void][GitRooterCapture]::PrintWindow($handle, $hdc, 2)
    $graphics.ReleaseHdc($hdc)
    $graphics.Dispose()
    $path = Join-Path $OutDir "$Prefix-$index.png"
    $bitmap.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
    $bitmap.Dispose()
    "$path $w x $h $($title.ToString())"
    $index++
}
