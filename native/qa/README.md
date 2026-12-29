# Windows manual capture QA (no game required)

This reproduction uses a tiny, original, dependency-free D3D11 test program to generate real DXGI Present events. It opens a 64×32 non-activating window in the bottom-right of the work area, has no input hooks or networking, and exits by itself after 24 seconds. It is not a game benchmark. Do not run somebody else's executable as a test target.

Prerequisites: Windows desktop with a D3D11-capable adapter, the Visual Studio C++ x64 developer tools, the built FrameScope package, and the trusted PresentMon CLI from the main README. No administrator elevation is required for the same-account QA scenario; if ETW is unavailable, report the error rather than enabling additional privileges.

1. In the **x64 Native Tools Command Prompt for VS**, use the repository root as the current directory and compile the sample into a new scratch directory (not source control):

   ```bat
   set "QA_DIR=%TEMP%\framescope-qa-%RANDOM%-%RANDOM%"
   mkdir "%QA_DIR%"
   cd /d "%QA_DIR%"
   rem Replace REPO_PATH with the repository's absolute path.
   cl /nologo /EHsc /O2 /W4 /Fe:FrameScopeQA-Gfx.exe "REPO_PATH\native\qa\qa-present.cpp" user32.lib
   ```

2. From a separate PowerShell terminal in the built package's directory, use a unique new location for the QA records:

   ```powershell
   $records = Join-Path $env:TEMP ('framescope-records-' + [guid]::NewGuid().ToString('N'))
   .\framescope-core.exe record --presentmon .\tools\PresentMon-2.6.1-x64.exe --process FrameScopeQA-Gfx.exe --records $records
   ```

3. After the recorder starts (around 1–2 seconds), run only the compiled sample from the first command prompt. Return to the recorder terminal after 4–5 seconds, then press **Enter** to Stop. The recorder should exit with code 0 and save Record 1. Let the sample exit by itself (24 seconds). Repeat with the same $records path; the second capture should become Record 2.

4. Verify that both captures list and compare them in reverse order. Your existing recordings and settings remain untouched:

   ```powershell
   .\framescope-core.exe list --records $records
   $a = Join-Path $records 'record-0002\frames.csv'
   $b = Join-Path $records 'record-0001\frames.csv'
   $report = Join-Path $records 'qa-report'
   .\framescope-core.exe report --a $a --b $b --web-dir . --output $report
   ```

   Open the generated report's index.html locally. A should be Record 2; B should be Record 1. Both should have positive frame counts and real frame-time data. The measured FPS depends on your machine, refresh rate, and compositor.

5. To test the negative case, start recording the deliberately absent target `FrameScopeQA-Absent.exe` in the same scratch records folder, wait 2 seconds, Stop. The program must return an error without adding a completed record to the list.

6. For native GUI integration, first make a fresh copy of the complete built package (including its tools and web files) into a unique scratch directory, then run that copy's framescope.exe. Select `FrameScopeQA-Gfx.exe`, click **Play** before starting the sample, then **Stop** after a few seconds. Repeat three times, ensuring previous sample process has exited before relaunching it. Compare Record 3 with Record 1. Check that the generated report reflects exactly that order. Do not use any existing production or game records for this test.

## Interpretation

This tests manual capture, unique numbering, same-user ETW permissions, native integration, saved record comparison, and graceful Stop. It does not establish real-game compatibility, long-session behavior, or gameplay overhead. Do not use `--restart_as_admin`, terminate unrelated PresentMon sessions, or launch a user game as part of this QA.

For a real browser check of the offline viewer, see `tests/browser-smoke.cjs` (Node.js 24 and an installed Chrome/Chromium; isolated headless profile).