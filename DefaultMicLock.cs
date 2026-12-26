using System;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;

namespace DefaultMicLock
{
    [ComImport, Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")]
    internal class MMDeviceEnumeratorComObject { }

    [ComImport, Guid("870AF99C-171D-4F9E-AF0D-E63DF40C2BC9")]
    internal class PolicyConfigClientComObject { }

    [Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    internal interface IMMDeviceEnumerator
    {
        int EnumAudioEndpoints(int dataFlow, int dwStateMask, out IMMDeviceCollection ppDevices);
        int GetDefaultAudioEndpoint(int dataFlow, int role, out IMMDevice ppEndpoint);
        int GetDevice([MarshalAs(UnmanagedType.LPWStr)] string pwstrId, out IMMDevice ppDevice);
        int RegisterEndpointNotificationCallback(IMMNotificationClient pClient);
        int UnregisterEndpointNotificationCallback(IMMNotificationClient pClient);
    }

    [Guid("0BD7A1BE-7A1A-44DB-8397-CC5392387B5E"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    internal interface IMMDeviceCollection
    {
        int GetCount(out uint pcDevices);
        int Item(uint nDevice, out IMMDevice ppDevice);
    }

    [Guid("D666063F-1587-4E43-81F1-B948E807363F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    internal interface IMMDevice
    {
        int Activate(ref Guid iid, int dwClsCtx, IntPtr pActivationParams, out IntPtr ppInterface);
        int OpenPropertyStore(int stgmAccess, out IPropertyStore ppProperties);
        int GetId([MarshalAs(UnmanagedType.LPWStr)] out string ppstrId);
        int GetState(out uint pdwState);
    }

    [Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    internal interface IPropertyStore
    {
        int GetCount(out uint cProps);
        int GetAt(uint iProp, out PROPERTYKEY pkey);
        int GetValue(ref PROPERTYKEY key, out PROPVARIANT pv);
    }

    [Guid("7991EEC9-7E89-4D85-8390-6C703CEC60C0"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    internal interface IMMNotificationClient
    {
        void OnDeviceStateChanged([MarshalAs(UnmanagedType.LPWStr)] string pwstrDeviceId, uint dwNewState);
        void OnDeviceAdded([MarshalAs(UnmanagedType.LPWStr)] string pwstrDeviceId);
        void OnDeviceRemoved([MarshalAs(UnmanagedType.LPWStr)] string pwstrDeviceId);
        void OnDefaultDeviceChanged(int flow, int role, [MarshalAs(UnmanagedType.LPWStr)] string pwstrDefaultDeviceId);
        void OnPropertyValueChanged([MarshalAs(UnmanagedType.LPWStr)] string pwstrDeviceId, PROPERTYKEY key);
    }

    [Guid("F8679F50-850A-41CF-9C72-430F290290C8"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    internal interface IPolicyConfig
    {
        int GetMixFormat(string pszDeviceName, IntPtr ppFormat);
        int GetDeviceFormat(string pszDeviceName, int bDefault, IntPtr ppFormat);
        int ResetDeviceFormat(string pszDeviceName);
        int SetDeviceFormat(string pszDeviceName, IntPtr pEndpointFormat, IntPtr pMixFormat);
        int GetProcessingPeriod(string pszDeviceName, int bDefault, IntPtr pmftDefaultPeriod, IntPtr pmftMinimumPeriod);
        int SetProcessingPeriod(string pszDeviceName, IntPtr pmftPeriod);
        int GetShareMode(string pszDeviceName, IntPtr pMode);
        int SetShareMode(string pszDeviceName, IntPtr mode);
        int GetPropertyValue(string pszDeviceName, ref PROPERTYKEY key, IntPtr pv);
        int SetPropertyValue(string pszDeviceName, ref PROPERTYKEY key, IntPtr pv);
        int SetDefaultEndpoint([MarshalAs(UnmanagedType.LPWStr)] string pszDeviceName, int role);
        int SetEndpointVisibility([MarshalAs(UnmanagedType.LPWStr)] string pszDeviceName, int bVisible);
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct PROPERTYKEY
    {
        public Guid fmtid;
        public uint pid;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct PROPVARIANT
    {
        public ushort vt;
        public ushort r1;
        public ushort r2;
        public ushort r3;
        public IntPtr val;
        public IntPtr p2;
    }

    internal class MicGuard : IMMNotificationClient
    {
        private const int eCapture = 1;
        private const uint DEVICE_STATE_ACTIVE = 1;
        private const string PreferredNameContains = "CABLE Output";

        private readonly IMMDeviceEnumerator _enumerator;
        private readonly object _lock = new object();
        private long _lastApplyTick = 0;

        public MicGuard(IMMDeviceEnumerator enumerator)
        {
            _enumerator = enumerator;
        }

        private string FindTargetCaptureId()
        {
            IMMDeviceCollection col;
            if (_enumerator.EnumAudioEndpoints(eCapture, (int)DEVICE_STATE_ACTIVE, out col) != 0 || col == null)
                return null;

            uint count;
            col.GetCount(out count);
            var key = new PROPERTYKEY { fmtid = new Guid("a45c254e-df1c-4efd-8020-67d146a850e0"), pid = 14 };
            for (uint i = 0; i < count; i++)
            {
                IMMDevice dev;
                if (col.Item(i, out dev) != 0 || dev == null) continue;
                IPropertyStore store;
                if (dev.OpenPropertyStore(0, out store) != 0 || store == null) continue;
                PROPVARIANT pv;
                if (store.GetValue(ref key, out pv) == 0 && pv.val != IntPtr.Zero)
                {
                    string name = Marshal.PtrToStringUni(pv.val);
                    if (!string.IsNullOrEmpty(name) && name.IndexOf(PreferredNameContains, StringComparison.OrdinalIgnoreCase) >= 0)
                    {
                        string id;
                        if (dev.GetId(out id) == 0 && !string.IsNullOrEmpty(id))
                            return id;
                    }
                }
            }
            return null;
        }

        public void EnforceNow()
        {
            lock (_lock)
            {
                long now = Environment.TickCount;
                if (Math.Abs(now - _lastApplyTick) < 300) return;

                string targetId = FindTargetCaptureId();
                if (string.IsNullOrEmpty(targetId)) return;

                bool needsFix = false;
                for (int role = 0; role <= 2; role++)
                {
                    IMMDevice cur;
                    if (_enumerator.GetDefaultAudioEndpoint(eCapture, role, out cur) != 0 || cur == null)
                    {
                        needsFix = true;
                        break;
                    }
                    string curId;
                    if (cur.GetId(out curId) != 0 || !string.Equals(curId, targetId, StringComparison.OrdinalIgnoreCase))
                    {
                        needsFix = true;
                        break;
                    }
                }

                if (!needsFix) return;

                try
                {
                    var policy = (IPolicyConfig)(new PolicyConfigClientComObject());
                    policy.SetDefaultEndpoint(targetId, 0); // eConsole
                    policy.SetDefaultEndpoint(targetId, 1); // eMultimedia
                    policy.SetDefaultEndpoint(targetId, 2); // eCommunications
                    _lastApplyTick = Environment.TickCount;
                }
                catch { }
            }
        }

        public void OnDefaultDeviceChanged(int flow, int role, string pwstrDefaultDeviceId)
        {
            if (flow != eCapture) return;
            ThreadPool.QueueUserWorkItem(_ =>
            {
                Thread.Sleep(150);
                EnforceNow();
            });
        }

        public void OnDeviceStateChanged(string pwstrDeviceId, uint dwNewState)
        {
            ThreadPool.QueueUserWorkItem(_ =>
            {
                Thread.Sleep(350);
                EnforceNow();
            });
        }

        public void OnDeviceAdded(string pwstrDeviceId)
        {
            ThreadPool.QueueUserWorkItem(_ =>
            {
                Thread.Sleep(350);
                EnforceNow();
            });
        }

        public void OnDeviceRemoved(string pwstrDeviceId) { }
        public void OnPropertyValueChanged(string pwstrDeviceId, PROPERTYKEY key) { }
    }

    internal static class Program
    {
        [STAThread]
        private static void Main()
        {
            bool createdNew;
            using (var mutex = new Mutex(true, "Local\\VoiceIsolate_DefaultMicLock_v1", out createdNew))
            {
                if (!createdNew) return;

                var enumerator = (IMMDeviceEnumerator)(new MMDeviceEnumeratorComObject());
                var guard = new MicGuard(enumerator);
                enumerator.RegisterEndpointNotificationCallback(guard);
                guard.EnforceNow();

                Application.Run();
                enumerator.UnregisterEndpointNotificationCallback(guard);
            }
        }
    }
}
