using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text.Json;
using NAudio.CoreAudioApi;
using NAudio.Wave;
using VoiceIsolateTray.Core;

internal static class HardwareProbe
{
    public static void Run(string reportPath)
    {
        var input = AudioDevices.List(DataFlow.Capture).FirstOrDefault(d => !d.Virtual)
            ?? throw new InvalidOperationException("No physical microphone available.");
        var output = AudioDevices.List(DataFlow.Render).FirstOrDefault(d => d.Name.StartsWith("CABLE Input", StringComparison.OrdinalIgnoreCase))
            ?? throw new InvalidOperationException("No regular CABLE Input endpoint available.");
        if (Diagnostics.DefaultOutputs().Contains(output.Id))
            throw new InvalidOperationException("Test cable must not be a default output.");
        using var enumerator = new MMDeviceEnumerator();
        using var microphone = enumerator.GetDevice(input.Id);
        using var cable = enumerator.GetDevice(output.Id);
        using var capture = new WasapiCapture(microphone, true, 10) { WaveFormat = WaveFormat.CreateIeeeFloatWaveFormat(48000, 1) };
        using var playback = new WasapiOut(cable, AudioClientShareMode.Shared, true, 10);
        using var processor = new FrameProcessor();
        using var failed = new ManualResetEventSlim(false);
        Exception? error = null;
        long capturedSamples = 0, frames = 0;
        double dspMs = 0;
        // Real microphone samples are processed and discarded; ONLY silence is written into the cable.
        var silence = new BufferedWaveProvider(WaveFormat.CreateIeeeFloatWaveFormat(48000, 1))
        { ReadFully = true, BufferDuration = TimeSpan.FromMilliseconds(30) };
        FrameProcessor.FrameReady sink = samples => { frames++; };
        capture.DataAvailable += (_, e) =>
        {
            var start = Stopwatch.GetTimestamp();
            capturedSamples += e.BytesRecorded / 4;
            processor.Push(MemoryMarshal.Cast<byte, float>(e.Buffer.AsSpan(0, e.BytesRecorded)), sink);
            dspMs += Stopwatch.GetElapsedTime(start).TotalMilliseconds;
        };
        capture.RecordingStopped += (_, e) => { if (e.Exception != null) { error = e.Exception; failed.Set(); } };
        playback.PlaybackStopped += (_, e) => { if (e.Exception != null) { error = e.Exception; failed.Set(); } };
        playback.Init(silence);
        using var process = Process.GetCurrentProcess();
        var cpuStart = process.TotalProcessorTime;
        var duration = Stopwatch.StartNew();
        playback.Play();
        capture.StartRecording();
        failed.Wait(TimeSpan.FromSeconds(5));
        capture.Dispose(); // Joins callback thread before reading statistics or destroying the processor.
        playback.Stop();
        duration.Stop();
        if (error != null) throw error;
        if (frames < 100) throw new InvalidOperationException($"Only {frames} frames captured in 5 seconds.");
        var report = new
        {
            Timestamp = DateTimeOffset.Now, Input = input.Name, Output = output.Name,
            DspBackend = NativeDenoiser.Backend,
            CapturedSamples = capturedSamples, ProcessedFrames = frames, Seconds = duration.Elapsed.TotalSeconds,
            DspMeanMsPerFrame = dspMs / frames,
            CpuPercentOfWholeMachine = 100 * (process.TotalProcessorTime - cpuStart).TotalSeconds / duration.Elapsed.TotalSeconds / Environment.ProcessorCount,
            RequestedCaptureBufferMs = 10, RequestedRenderBufferMs = 10,
            AudioSaved = false, MicrophoneRoutedToCable = false, CableReceivedOnlySilence = true,
            Note = "Live WASAPI capture + RNNoise discarded locally. Simultaneous silent cable playback. Not an end-to-end latency or screen-share duplication test."
        };
        string json = JsonSerializer.Serialize(report, new JsonSerializerOptions { WriteIndented = true });
        File.WriteAllText(reportPath, json);
        Console.WriteLine(json);
        Console.WriteLine("PASS live shared WASAPI microphone conversion, native DSP, and silent virtual output initialization");
    }
}
