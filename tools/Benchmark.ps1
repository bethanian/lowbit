<#
Measures the resident process on a live desktop: CPU, GPU, memory and handles.
Scenes run one after another because they share one GPU; about a minute in total.
  powershell -ExecutionPolicy Bypass -File tools\Benchmark.ps1 [-Exe path] [-Seconds 10]
Your settings file is set aside while it runs and put back afterwards.
#>
param([string]$Exe = "$PSScriptRoot\..\target\release\lowbit.exe", [int]$Seconds = 10, [int]$Fps = 30, [int]$Pixel = 2)
$ErrorActionPreference = "Stop"
Add-Type @"
using System; using System.Runtime.InteropServices;
public class Host {
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindow(string c, string n);
  [DllImport("user32.dll")] static extern IntPtr SendMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  public static long Status() { return (long)SendMessage(FindWindow("lowbit.host", null), 0x8002, IntPtr.Zero, IntPtr.Zero); }
}
"@
if (Get-Process lowbit -ErrorAction SilentlyContinue) { throw "Quit lowbit first." }
$Ini = "$env:APPDATA\lowbit\lowbit.ini"
$Kept = if (Test-Path $Ini) { Get-Content $Ini -Raw }
New-Item -ItemType Directory -Force (Split-Path $Ini) | Out-Null
$Kernel = 2, 1, 1, 4; $Levels = 3, 3, 4, 3

function Measure-Run([string]$Name, [int]$Scene, [string]$Mode, [bool]$Paused) {
    $Lines = @("scene = $Scene", "fps = $Fps", "paused = $($Paused.ToString().ToLower())")
    $Lines += 0..3 | ForEach-Object { "look$_ = $_ $Pixel $($Kernel[$_]) $($Levels[$_]) 1 1 1" }
    [IO.File]::WriteAllLines($Ini, $Lines)
    $App = Start-Process $Exe $Mode -PassThru
    try {
        Start-Sleep 3
        $Frames = [Host]::Status() -shr 1; $App.Refresh(); $Cpu = $App.TotalProcessorTime.TotalSeconds; $Clock = [Diagnostics.Stopwatch]::StartNew()
        $Gpu = (Get-Counter "\GPU Engine(pid_$($App.Id)_*engtype_3D)\Utilization Percentage" -MaxSamples $Seconds -ErrorAction SilentlyContinue |
            ForEach-Object { ($_.CounterSamples | Measure-Object CookedValue -Sum).Sum } | Measure-Object -Average).Average
        $Span = $Clock.Elapsed.TotalSeconds; $Drawn = ([Host]::Status() -shr 1) - $Frames
        $App.Refresh(); $Busy = $App.TotalProcessorTime.TotalSeconds - $Cpu
        $Vram = ((Get-Counter "\GPU Process Memory(pid_$($App.Id)_*)\Dedicated Usage" -ErrorAction SilentlyContinue).CounterSamples | Measure-Object CookedValue -Sum).Sum
        [pscustomobject]@{
            Run = $Name
            Fps = [math]::Round($Drawn / $Span, 1)
            "CPU %" = [math]::Round($Busy / $Span / [Environment]::ProcessorCount * 100, 3)
            "GPU %" = [math]::Round($Gpu, 2)
            "Private MB" = [math]::Round($App.PrivateMemorySize64 / 1MB, 1)
            "VRAM MB" = [math]::Round($Vram / 1MB, 1)
            Handles = $App.HandleCount
        }
    } finally {
        Start-Process $Exe "--quit" -Wait
        if (-not $App.WaitForExit(4000)) { $App.Kill() }
    }
}
try {
    $Names = "Aphelion", "Descent", "Night Line", "Medusa"
    $(0..3 | ForEach-Object { Measure-Run $Names[$_] $_ "--awake" $false }
      Measure-Run "Paused" 0 "--awake" $true) | Format-Table -AutoSize
} finally {
    if ($null -ne $Kept) { [IO.File]::WriteAllText($Ini, $Kept) } else { Remove-Item $Ini }
}
