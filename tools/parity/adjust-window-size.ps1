param(
  [Parameter(Mandatory=$true)][int]$ProcessId,
  [Parameter(Mandatory=$true)][int]$X,
  [Parameter(Mandatory=$true)][int]$Y,
  [Parameter(Mandatory=$true)][int]$DeltaWidth,
  [Parameter(Mandatory=$true)][int]$DeltaHeight
)
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class FoliaWin32Adjust {
  public struct RECT { public int Left; public int Top; public int Right; public int Bottom; }
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT rect);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hWnd, IntPtr hWndInsertAfter, int X, int Y, int cx, int cy, uint uFlags);
}
"@
$deadline = (Get-Date).AddSeconds(30)
$hwnd = [IntPtr]::Zero
while ((Get-Date) -lt $deadline) {
  $hwnd = (Get-Process -Id $ProcessId -ErrorAction Stop).MainWindowHandle
  if ($hwnd -ne [IntPtr]::Zero) { break }
  Start-Sleep -Milliseconds 300
}
if ($hwnd -eq [IntPtr]::Zero) { throw "process $ProcessId has no main window" }
$rect = New-Object FoliaWin32Adjust+RECT
if (-not [FoliaWin32Adjust]::GetWindowRect($hwnd, [ref]$rect)) { throw "GetWindowRect failed" }
$width = $rect.Right - $rect.Left + $DeltaWidth
$height = $rect.Bottom - $rect.Top + $DeltaHeight
# SWP_NOZORDER | SWP_NOACTIVATE
$ok = [FoliaWin32Adjust]::SetWindowPos($hwnd, [IntPtr]::Zero, $X, $Y, $width, $height, 0x0004 -bor 0x0010)
if (-not $ok) { throw "SetWindowPos failed" }
"$width x $height"
