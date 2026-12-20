param(
  [Parameter(Mandatory=$true)][int]$ProcessId
)
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class FoliaWin32Top {
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hWnd, IntPtr hWndInsertAfter, int X, int Y, int cx, int cy, uint uFlags);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);
}
"@
$hwnd = (Get-Process -Id $ProcessId -ErrorAction Stop).MainWindowHandle
if ($hwnd -eq [IntPtr]::Zero) { throw "process $ProcessId has no main window" }
[FoliaWin32Top]::ShowWindow($hwnd, 9) | Out-Null # SW_RESTORE
# HWND_TOP, SWP_NOMOVE | SWP_NOSIZE. Z-order is enough for the occlusion watcher;
# the Electron side is captured through CDP and does not need to stay on top.
$ok = [FoliaWin32Top]::SetWindowPos($hwnd, [IntPtr]::Zero, 0, 0, 0, 0, 0x0001 -bor 0x0002)
if (-not $ok) { throw "SetWindowPos failed" }
"top"
