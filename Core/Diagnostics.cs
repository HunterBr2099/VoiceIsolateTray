using System.Diagnostics;
using System.Reflection;
using System.Text.Json;
using NAudio.CoreAudioApi;

namespace VoiceIsolateTray.Core;

internal static class Diagnostics
{
    public static void Save(string path, AudioEngine? engine = null, double cpu = 0)
    {
        using var process = Process.GetCurrentProcess();
        var report = new
        {
            App = "VoiceIsolate Tray", Version = Assembly.GetExecutingAssembly().GetName().Version?.ToString(),
            Timestamp = DateTimeOffset.Now, OS = Environment.OSVersion.ToString(),
            Architecture = System.Runtime.InteropServices.RuntimeInformation.ProcessArchitecture.ToString(),
            LogicalProcessors = Environment.ProcessorCount,
            SelectedDspBackend = NativeDenoiser.Backend, NativeDspLoaded = NativeDenoiser.IsLoaded,
            WorkingSetMiB = process.WorkingSet64 / 1048576.0,
            CpuPercentOfWholeMachine = cpu,
            Audio = new
            {
                Running = engine?.Running ?? false, SampleRate = 48000, Channels = 1, FrameMs = 10,
                AlgorithmicDelayMs = 10, DspMsPerCallback = engine?.DspMs,
                EstimatedLatencyMs = engine?.Running == true ? engine.EstimatedLatencyMs : (double?)null,
                EstimateBasis = "Requested capture/render buffers + frame accumulation + model delay + current queue",
                EstimateExcludes = "Actual driver/hardware deviations, far cable endpoint, communications application",
                DroppedSamples = engine?.DroppedSamples, UnderrunReads = engine?.Underruns,
                Monitoring = engine?.Monitoring ?? false
            },
            CaptureDevices = AudioDevices.List(DataFlow.Capture), RenderDevices = AudioDevices.List(DataFlow.Render),
            Defaults = DefaultOutputs(), AudioRecordedOrTransmitted = false,
            RenderSessions = RenderSessions()
        };
        File.WriteAllText(path, JsonSerializer.Serialize(report, new JsonSerializerOptions { WriteIndented = true }));
    }

    private static object[] RenderSessions()
    {
        using var enumerator = new MMDeviceEnumerator();
        var rows = new List<object>();
        foreach (var device in enumerator.EnumerateAudioEndPoints(DataFlow.Render, DeviceState.Active))
        {
            using (device)
            {
                try
                {
                    var sessions = device.AudioSessionManager.Sessions;
                    for (int i = 0; i < sessions.Count; i++)
                    {
                        using var session = sessions[i];
                        uint pid = session.GetProcessID;
                        string name = "System";
                        if (pid != 0)
                        {
                            try { using var owner = Process.GetProcessById((int)pid); name = owner.ProcessName; }
                            catch (ArgumentException) { name = "Exited"; }
                        }
                        rows.Add(new { Endpoint = device.FriendlyName, Process = name, Pid = pid,
                            State = session.State.ToString(), Muted = session.SimpleAudioVolume.Mute,
                            Peak = session.AudioMeterInformation.MasterPeakValue });
                    }
                }
                catch (System.Runtime.InteropServices.COMException ex)
                {
                    rows.Add(new { Endpoint = device.FriendlyName, Error = ex.Message });
                }
            }
        }
        return rows.ToArray();
    }

    internal static string[] DefaultOutputs()
    {
        using var enumerator = new MMDeviceEnumerator();
        var result = new List<string>();
        foreach (var role in new[] { Role.Console, Role.Multimedia, Role.Communications })
        {
            try
            {
                using var device = enumerator.GetDefaultAudioEndpoint(DataFlow.Render, role);
                result.Add(device.ID);
            }
            catch (System.Runtime.InteropServices.COMException) { }
        }
        return result.Distinct().ToArray();
    }
}
