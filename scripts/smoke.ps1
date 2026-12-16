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
}
'@
Add-Type -AssemblyName System.Windows.Forms
$env:AVENZIA_MOCK_SHELL='1'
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
  Remove-Item Env:AVENZIA_MOCK_SHELL
}
