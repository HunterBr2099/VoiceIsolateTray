using System.Diagnostics;
using System.Runtime.InteropServices;
using NAudio.CoreAudioApi;
using NAudio.Wave;

namespace VoiceIsolateTray.Core;

internal sealed class AudioEngine : IDisposable
{
    private MMDevice? inputDevice, outputDevice, monitorDevice;
    private WasapiCapture? capture;
    private WasapiOut? playback, monitor;
    private FrameProcessor? processor;
    private AudioQueue? outputQueue, monitorQueue;
    private readonly FrameProcessor.FrameReady onFrame;
    private int muted;
    private readonly float[] silence = new float[480];
    private double dspMs, deviceLatencyMs;
    private volatile bool running;
    public event Action<Exception>? Failed;
    public event Action<Exception>? CaptureFailed;
    public bool Running => running;
    public bool Monitoring => monitor != null;
    public bool Muted { get => Volatile.Read(ref muted) != 0; set => Volatile.Write(ref muted, value ? 1 : 0); }
    public bool Enabled { get => processor?.Enabled ?? false; set { if (processor != null) processor.Enabled = value; } }
    public int Strength { set { if (processor != null) processor.Strength = value; } }
    public bool SpeechFocus { set { if (processor != null) processor.SpeechFocus = value; } }
    public float Level => Muted ? 0 : processor?.Level ?? 0;
    public float ReductionDb => processor?.ReductionDb ?? 0;
    public double DspMs => Volatile.Read(ref dspMs);
    public double EstimatedLatencyMs => deviceLatencyMs + 20 + (outputQueue?.Count ?? 0) / 48.0;
    public long DroppedSamples => outputQueue?.DroppedSamples ?? 0;
    public long Underruns => outputQueue?.Underruns ?? 0;

    public AudioEngine() => onFrame = PublishFrame;

    public void Start(Settings settings, bool mutedOnStart = false)
    {
        Stop();
        try
        {
            using var enumerator = new MMDeviceEnumerator();
            inputDevice = enumerator.GetDevice(settings.InputId ?? throw new InvalidOperationException("Select an input microphone."));
            outputDevice = enumerator.GetDevice(settings.OutputId ?? throw new InvalidOperationException("Select a virtual cable playback endpoint."));
            if (inputDevice.DataFlow != DataFlow.Capture || outputDevice.DataFlow != DataFlow.Render)
                throw new InvalidOperationException("Invalid capture/render endpoint direction.");
            if (AudioDevices.IsVirtual(inputDevice.FriendlyName))
                throw new InvalidOperationException("Choose a physical input microphone to avoid a routing loop.");
            processor = new FrameProcessor { Enabled = settings.Enabled, Strength = settings.Strength, SpeechFocus = settings.SpeechFocus };
            outputQueue = new AudioQueue(Math.Max(1440, settings.BufferMs * 48 * 2));
            playback = new WasapiOut(outputDevice, AudioClientShareMode.Shared, true, settings.BufferMs);
            playback.Init(outputQueue);
            playback.PlaybackStopped += PlaybackStopped;
            capture = new WasapiCapture(inputDevice, true, settings.BufferMs)
            {
                WaveFormat = WaveFormat.CreateIeeeFloatWaveFormat(48000, 1)
            };
            capture.DataAvailable += Captured;
            capture.RecordingStopped += CaptureStopped;
            Muted = mutedOnStart;
            running = true;
            playback.Play();
            capture.StartRecording();
            // NAudio owns its initialized IAudioClient instances; a fresh MMDevice.AudioClient is uninitialized.
            // shortcut: use requested buffers for the estimate, expose actual periods when adopting IAudioClient3.
            deviceLatencyMs = settings.BufferMs * 2;
        }
        catch
        {
            Stop();
            throw;
        }
    }

    private void Captured(object? sender, WaveInEventArgs e)
    {
        if (!running) return;
        long start = Stopwatch.GetTimestamp();
        processor!.Push(MemoryMarshal.Cast<byte, float>(e.Buffer.AsSpan(0, e.BytesRecorded)), onFrame);
        Volatile.Write(ref dspMs, Stopwatch.GetElapsedTime(start).TotalMilliseconds);
    }

    private void PublishFrame(ReadOnlySpan<float> frame)
    {
        if (Muted) frame = silence;
        outputQueue!.Write(frame);
        Volatile.Read(ref monitorQueue)?.Write(frame);
    }

    public void StartMonitor(string deviceId)
    {
        if (!running) throw new InvalidOperationException("Start audio before monitoring.");
        StopMonitor();
        using var enumerator = new MMDeviceEnumerator();
        monitorDevice = enumerator.GetDevice(deviceId);
        if (deviceId == outputDevice?.ID || monitorDevice.DataFlow != DataFlow.Render || AudioDevices.IsVirtual(monitorDevice.FriendlyName))
        {
            monitorDevice.Dispose();
            monitorDevice = null;
            throw new InvalidOperationException("Monitoring requires a separate physical headphone endpoint.");
        }
        try
        {
            var queue = new AudioQueue(2880);
            monitor = new WasapiOut(monitorDevice, AudioClientShareMode.Shared, true, 20);
            monitor.Init(new NAudio.Wave.SampleProviders.VolumeSampleProvider(queue.ToSampleProvider()) { Volume = 0.18f }.ToWaveProvider());
            monitor.PlaybackStopped += MonitorStopped;
            Volatile.Write(ref monitorQueue, queue);
            monitor.Play();
        }
        catch { StopMonitor(); throw; }
    }

    public void StopMonitor()
    {
        Volatile.Write(ref monitorQueue, null);
        if (monitor != null)
        {
            monitor.PlaybackStopped -= MonitorStopped;
            monitor.Dispose();
            monitor = null;
        }
        monitorDevice?.Dispose();
        monitorDevice = null;
    }

    private void CaptureStopped(object? sender, StoppedEventArgs e)
    {
        if (running && ReferenceEquals(sender, capture)) CaptureFailed?.Invoke(e.Exception ?? new IOException("Microphone stopped unexpectedly."));
    }
    private void PlaybackStopped(object? sender, StoppedEventArgs e)
    {
        if (running && ReferenceEquals(sender, playback)) Failed?.Invoke(e.Exception ?? new IOException("Virtual output stopped unexpectedly."));
    }
    private void MonitorStopped(object? sender, StoppedEventArgs e)
    {
        if (running && ReferenceEquals(sender, monitor)) Failed?.Invoke(e.Exception ?? new IOException("Monitor stopped unexpectedly."));
    }

    public void Stop()
    {
        running = false;
        // Join the capture thread before freeing native state or output buffers.
        if (capture != null)
        {
            capture.DataAvailable -= Captured;
            capture.RecordingStopped -= CaptureStopped;
            capture.Dispose();
            capture = null;
        }
        StopMonitor();
        if (playback != null)
        {
            playback.PlaybackStopped -= PlaybackStopped;
            playback.Dispose();
            playback = null;
        }
        processor?.Dispose();
        processor = null;
        inputDevice?.Dispose(); inputDevice = null;
        outputDevice?.Dispose(); outputDevice = null;
        outputQueue = null;
        Muted = false;
        dspMs = deviceLatencyMs = 0;
    }

    public void Dispose() => Stop();
}
