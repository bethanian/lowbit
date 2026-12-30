<#
Pokes the resident process the way Windows does and checks that it recovers and does not grow.
Explorer itself is left alone: its restart is simulated by destroying the wallpaper window
and sending TaskbarCreated to lowbit only. Takes about 40 seconds.
#>
param([string]$Exe = "$PSScriptRoot\..\target\release\lowbit.exe")
Add-Type @"
using System; using System.Runtime.InteropServices;
public class Poke {
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindow(string c, string n);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr p, IntPtr a, string c, string n);
  [DllImport("user32.dll")] static extern IntPtr SendMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern uint RegisterWindowMessage(string s);
  [DllImport("user32.dll")] public static extern uint GetGuiResources(IntPtr p, uint f);
  public static IntPtr Host { get { return FindWindow("lowbit.host", null); } }
  public static IntPtr Surface { get { return FindWindowEx(FindWindow("Progman", null), IntPtr.Zero, "lowbit.surface", null); } }
  public static long Send(uint m, int w) { return (long)SendMessage(Host, m, (IntPtr)w, IntPtr.Zero); }
  public static bool Running { get { return (Send(0x8002, 0) & 1) == 1; } }
  public static void Kill() { SendMessage(Surface, 0x10, IntPtr.Zero, IntPtr.Zero); }
  public static void Taskbar() { SendMessage(Host, RegisterWindowMessage("TaskbarCreated"), IntPtr.Zero, IntPtr.Zero); }
}
"@
if (Get-Process lowbit -ErrorAction SilentlyContinue) { throw "Quit lowbit first." }
function Test([string]$Name, [bool]$Ok, [string]$Note = "") { "{0}  {1}  {2}" -f $(if ($Ok) { "pass" } else { "FAIL" }), $Name, $Note }
$App = Start-Process $Exe "--awake" -PassThru; Start-Sleep 2
Test "attaches under the icons" ([Poke]::Surface -ne 0)
Test "renders" ([Poke]::Running)
$Old = [Poke]::Surface; [Poke]::Kill(); Start-Sleep 1
Test "surface destroyed: rebuilt" ([Poke]::Surface -ne 0 -and [Poke]::Surface -ne $Old)
$Old = [Poke]::Surface; [Poke]::Taskbar(); Start-Sleep 1
Test "TaskbarCreated: rebuilt" ([Poke]::Surface -ne 0 -and [Poke]::Surface -ne $Old)
[void][Poke]::Send(0x2B1, 7); Start-Sleep -Milliseconds 300; $App.Refresh(); $Cpu = $App.TotalProcessorTime.TotalMilliseconds
$Slept = -not [Poke]::Running; Start-Sleep 10; $App.Refresh()
Test "session lock: suspended" $Slept "$($App.TotalProcessorTime.TotalMilliseconds - $Cpu) ms CPU in 10 s"
[void][Poke]::Send(0x2B1, 8); Start-Sleep -Milliseconds 300
Test "session unlock: resumed" ([Poke]::Running)
function Rebuild([int]$Count) { 1..$Count | ForEach-Object { [void][Poke]::Send(0x7E, 0); Start-Sleep -Milliseconds 60 }; Start-Sleep 2; $App.Refresh() }
Rebuild 25; $A = $App.PrivateMemorySize64 / 1MB; $Ha = $App.HandleCount; $Ua = [Poke]::GetGuiResources($App.Handle, 1)
Rebuild 100; $B = $App.PrivateMemorySize64 / 1MB; $Hb = $App.HandleCount; $Ub = [Poke]::GetGuiResources($App.Handle, 1)
Test "100 display changes: no growth" ($B - $A -lt 3 -and $Hb - $Ha -lt 15 -and $Ub - $Ua -lt 5) ("{0:n1} to {1:n1} MB, handles {2} to {3}, USER {4} to {5}" -f $A, $B, $Ha, $Hb, $Ua, $Ub)
Start-Process $Exe "--quit" -Wait
Test "quits cleanly" ($App.WaitForExit(3000) -and [Poke]::Surface -eq 0)
