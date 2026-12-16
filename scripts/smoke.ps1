$ErrorActionPreference = 'Stop'
# A private mock taskbar allows the recovery test to run without Explorer.
Add-Type @'
using System;
using System.Runtime.InteropServices;
public class TrayTest {
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowW(string cls,string caption);
 [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr hwnd,uint msg,IntPtr wp,IntPtr lp);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)]
 public static extern IntPtr CreateWindowExW(uint ex,string cls,string name,uint style,int x,int y,int w,int h,IntPtr parent,IntPtr menu,IntPtr module,IntPtr data);
 [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
 [DllImport("user32.dll")] public static extern bool DestroyWindow(IntPtr hwnd);
 [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr hwnd,int id);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern IntPtr SendMessageTimeoutW(
   IntPtr hwnd,uint msg,IntPtr wp,string text,uint flags,uint timeout,out IntPtr result);
}
'@
Add-Type -AssemblyName System.Windows.Forms
$env:AVENZIA_MOCK_SHELL='1'
$env:AVENZIA_SMOKE_PANIC=Join-Path $env:RUNNER_TEMP 'avenzia-panic.txt'
$zero=[IntPtr]::Zero
$tray=[TrayTest]::CreateWindowExW(128,'Static','AvenziaMockTray',0x10000000,0,0,10,10,$zero,$zero,$zero,$zero)
if ($tray -eq $zero) { throw 'Mock tray creation failed' }
function Wait-Tray([bool]$visible) {
  for ($i=0; $i -lt 100; $i++){
    [Windows.Forms.Application]::DoEvents()
    if ([TrayTest]::IsWindowVisible($tray) -eq $visible) {return}
    Start-Sleep -Milliseconds 100
  }
  throw "Expected taskbar visibility $visible"
}
function Wait-Panel([string]$class, [string]$caption, [int]$child) {
  for ($i=0; $i -lt 100; $i++) {
    [Windows.Forms.Application]::DoEvents()
    $window=[TrayTest]::FindWindowW($class,$caption)
    if ($window -ne $zero -and [TrayTest]::IsWindowVisible($window) -and
        [TrayTest]::GetDlgItem($window,$child) -ne $zero) {
      return $window
    }
    Start-Sleep -Milliseconds 100
  }
  $present = $window -ne $zero
  $visible = $present -and [TrayTest]::IsWindowVisible($window)
  $p.Refresh()
  $exit = if ($p.HasExited) { '0x{0:X8}' -f $p.ExitCode } else { 'running' }
  if (Test-Path $env:AVENZIA_SMOKE_PANIC) { Get-Content $env:AVENZIA_SMOKE_PANIC | Write-Host }
  throw "Panel $class control $child missing (present: $present, visible: $visible, dock: $exit)"
}
function Post-Dock([uint32]$message, [int]$parameter) {
  if (![TrayTest]::PostMessageW($dock,$message,[IntPtr]$parameter,$zero)) {
    throw "Posting to the dock failed: $message/$parameter"
  }
}
try {
  Wait-Tray $true
  $p=Start-Process ./target/release/avenzia-dock.exe -PassThru
  Wait-Tray $false
  $p.Refresh()
  $dock=[TrayTest]::FindWindowW('AvenziaGlassDockWindow','Avenzia GlassDock')
  if ($dock -eq $zero) { throw 'Dock window missing' }
  foreach ($value in @($true,$false)) {
    if (![TrayTest]::PostMessageW($dock,0x0312,[IntPtr]1,$zero)) { throw 'Hotkey dispatch failed' }
    Wait-Tray $value
  }
  'WM_HOTKEY toggle OK'
  Post-Dock 0x0312 2
  $launcher=Wait-Panel 'AvenziaSearch' 'Avenzia GlassDock' 1
  $searchInput=[TrayTest]::GetDlgItem($launcher,1)
  foreach ($value in @('avenzia-ci-missing-app','')) {
    $result=$zero
    if ([TrayTest]::SendMessageTimeoutW($searchInput,0x000C,$zero,$value,2,3000,[ref]$result) -eq $zero) {
      throw 'Launcher search did not respond'
    }
  }
  [void][TrayTest]::PostMessageW($launcher,0x0010,$zero,$zero)
  Post-Dock 0x8014 202
  $controls=Wait-Panel 'AvenziaGlassPanel' 'Avenzia · Panneau' 207
  [void][TrayTest]::PostMessageW($controls,0x0010,$zero,$zero)
  Post-Dock 0x8014 201
  $settings=Wait-Panel 'AvenziaGlassPanel' 'Avenzia · Panneau' 1
  foreach ($id in @(216,217)) {
    if ([TrayTest]::GetDlgItem($settings,$id) -eq $zero) { throw "Missing setting $id" }
  }
  Post-Dock 0x8014 218
  $live=Wait-Panel 'AvenziaGlassPanel' 'Avenzia · Panneau' 205
  [void][TrayTest]::PostMessageW($live,0x0010,$zero,$zero)
  'Live panel and refraction and audio settings OK'
  'App launcher, Control Center and settings are shown'
  $start=$p.TotalProcessorTime
  Start-Sleep -Seconds 5
  $p.Refresh()
  if ($p.HasExited) {throw 'Unexpected shutdown'}
  $memory=[math]::Round($p.WorkingSet64/1MB,2)
  $cpu=($p.TotalProcessorTime-$start).TotalMilliseconds
  "Dock main process on CI, working set $memory MiB, CPU $cpu ms over 5 s" | Tee-Object -FilePath $env:GITHUB_STEP_SUMMARY -Append
  Stop-Process -Id $p.Id -Force
  Wait-Tray $true
  'Crash recovery OK on mock taskbar'
} finally {
  if ($p -and !$p.HasExited) {Stop-Process -Id $p.Id -Force}
  [void][TrayTest]::DestroyWindow($tray)
  Remove-Item Env:AVENZIA_MOCK_SHELL, Env:AVENZIA_SMOKE_PANIC
}
