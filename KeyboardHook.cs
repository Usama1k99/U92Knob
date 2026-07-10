using System.Diagnostics;
using System.Runtime.InteropServices;

namespace SonarKnob;

/// <summary>
/// Global low-level keyboard hook (WH_KEYBOARD_LL) that intercepts the three
/// media volume keys. The callback runs on the thread that installed the hook,
/// so it must be installed on the UI thread that pumps the message loop.
/// </summary>
internal sealed class KeyboardHook : IDisposable
{
    public const int VK_VOLUME_MUTE = 0xAD;
    public const int VK_VOLUME_DOWN = 0xAE;
    public const int VK_VOLUME_UP = 0xAF;

    private const int WH_KEYBOARD_LL = 13;
    private const int WM_KEYDOWN = 0x0100;
    private const int WM_KEYUP = 0x0101;
    private const int WM_SYSKEYDOWN = 0x0104;
    private const int WM_SYSKEYUP = 0x0105;

    private readonly LowLevelKeyboardProc _proc;
    private readonly HashSet<int> _swallowKeyUp = new();
    private IntPtr _hook = IntPtr.Zero;

    /// <summary>
    /// Invoked on key-down of a volume key. Return <c>true</c> to swallow the key
    /// (we handled it), <c>false</c> to let Windows process it normally.
    /// </summary>
    public Func<int, bool>? OnVolumeKeyDown;

    public KeyboardHook() => _proc = HookCallback;

    public void Install()
    {
        using var proc = Process.GetCurrentProcess();
        using var module = proc.MainModule!;
        _hook = SetWindowsHookEx(WH_KEYBOARD_LL, _proc, GetModuleHandle(module.ModuleName), 0);
        if (_hook == IntPtr.Zero)
            throw new InvalidOperationException($"SetWindowsHookEx failed (Win32 {Marshal.GetLastWin32Error()}).");
    }

    private IntPtr HookCallback(int nCode, IntPtr wParam, IntPtr lParam)
    {
        if (nCode >= 0)
        {
            int msg = (int)wParam;
            int vk = Marshal.ReadInt32(lParam); // KBDLLHOOKSTRUCT.vkCode is the first DWORD.

            if (vk is VK_VOLUME_UP or VK_VOLUME_DOWN or VK_VOLUME_MUTE)
            {
                if (msg is WM_KEYDOWN or WM_SYSKEYDOWN)
                {
                    bool handled = false;
                    try { handled = OnVolumeKeyDown?.Invoke(vk) ?? false; }
                    catch { handled = false; }

                    if (handled)
                    {
                        _swallowKeyUp.Add(vk);   // also swallow the matching key-up
                        return (IntPtr)1;
                    }
                }
                else if (msg is WM_KEYUP or WM_SYSKEYUP)
                {
                    if (_swallowKeyUp.Remove(vk))
                        return (IntPtr)1;
                }
            }
        }

        return CallNextHookEx(_hook, nCode, wParam, lParam);
    }

    public void Dispose()
    {
        if (_hook != IntPtr.Zero)
        {
            UnhookWindowsHookEx(_hook);
            _hook = IntPtr.Zero;
        }
    }

    private delegate IntPtr LowLevelKeyboardProc(int nCode, IntPtr wParam, IntPtr lParam);

    [DllImport("user32.dll", SetLastError = true)]
    private static extern IntPtr SetWindowsHookEx(int idHook, LowLevelKeyboardProc lpfn, IntPtr hMod, uint dwThreadId);

    [DllImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool UnhookWindowsHookEx(IntPtr hhk);

    [DllImport("user32.dll")]
    private static extern IntPtr CallNextHookEx(IntPtr hhk, int nCode, IntPtr wParam, IntPtr lParam);

    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Auto)]
    private static extern IntPtr GetModuleHandle(string lpModuleName);
}
