$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class OperonSmokePicker {
 [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr window, int id);
 [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr window, uint message, IntPtr wparam, IntPtr lparam);
}
"@
$root = [System.Windows.Automation.AutomationElement]::RootElement
$title = New-Object System.Windows.Automation.PropertyCondition(
  [System.Windows.Automation.AutomationElement]::NameProperty, 'Select download folder for browser-check.txt')
for ($attempt = 0; $attempt -lt 80; $attempt++) {
  $dialog = $root.FindFirst([System.Windows.Automation.TreeScope]::Children, $title)
  if ($dialog -and $dialog.Current.ProcessId -eq [int]$env:OPERON_BROWSER_SMOKE_PID) {
    $window = [IntPtr]$dialog.Current.NativeWindowHandle
    $button = [OperonSmokePicker]::GetDlgItem($window, 2)
    if ([OperonSmokePicker]::PostMessage($window, 0x111, [IntPtr]2, $button)) {
      Write-Output 'dismissed native picker'
      exit 0
    }
  }
  Start-Sleep -Milliseconds 100
}
throw 'native folder picker was unavailable'
