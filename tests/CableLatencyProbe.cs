using System.Collections.Concurrent;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text.Json;
using NAudio.CoreAudioApi;
using NAudio.Wave;
using VoiceIsolateTray.Core;

internal static class CableLatencyProbe
{
    private const int Rate = 48000, Frame = 480, MarkerPeriod = 500;
    private static readonly float[] Silence = new float[Frame];
    private static readonly float[] Tone = Enumerable.Range(0, Frame)
        .Select(i => MathF.Sin(i * MathF.Tau * 1000 / Rate)).ToArray();
    private static readonly float[] Cosine = Enumerable.Range(0, Frame)
        .Select(i => MathF.Cos(i * MathF.Tau * 1000 / Rate)).ToArray();
    private static readonly float[] Marker = Tone.Select(x => x * 0.2f).ToArray();

    public static void Run(string reportPath, int minutes)
    {
        if (minutes is < 1 or > 240) throw new ArgumentOutOfRangeException(nameof(minutes), "Duration must be 1–240 minutes.");
        using var mutex = new Mutex(true, @"Local\VoiceIsolateTray-33403EB8", out bool firstInstance);
        if (!firstInstance) throw new InvalidOperationException("Exit VoiceIsolate before probing the shared cable.");
        var render = AudioDevices.List(DataFlow.Render).SingleOrDefault(x => x.Name == "CABLE Input (VB-Audio Virtual Cable)")
            ?? throw new InvalidOperationException("Standard VB-CABLE playback endpoint not found.");
        var record = AudioDevices.List(DataFlow.Capture).SingleOrDefault(x => x.Name == "CABLE Output (VB-Audio Virtual Cable)")
            ?? throw new InvalidOperationException("Standard VB-CABLE recording endpoint not found.");
        if (Diagnostics.DefaultOutputs().Contains(render.Id))
            throw new InvalidOperationException("Refusing probe: CABLE Input is a default Windows output.");

        using var enumerator = new MMDeviceEnumerator();
        using var renderDevice = enumerator.GetDevice(render.Id);
        using var captureDevice = enumerator.GetDevice(record.Id);
        int buffer = Settings.Load().BufferMs;
        var queue = new AudioQueue(Math.Max(1440, buffer * 48 * 2));
        using var processor = new FrameProcessor { Enabled = false, Strength = 0 };
        using var playback = new WasapiOut(renderDevice, AudioClientShareMode.Shared, true, buffer);
        using var capture = new WasapiCapture(captureDevice, true, buffer) { WaveFormat = WaveFormat.CreateIeeeFloatWaveFormat(Rate, 1) };
        using var failed = new ManualResetEventSlim();
        var errors = new ConcurrentQueue<string>();
        var starts = new ConcurrentDictionary<int, long>();
        var results = new ConcurrentDictionary<int, double>();
        var carry = new float[Frame];
        int carryCount = 0, lateFramesSkipped = 0, ending = 0;
        long origin = 0;
        FrameProcessor.FrameReady onFrame = queue.Write;
        capture.DataAvailable += (_, e) =>
        {
            var input = MemoryMarshal.Cast<byte, float>(e.Buffer.AsSpan(0, e.BytesRecorded));
            for (int offset = 0; offset < input.Length;)
            {
                int copy = Math.Min(Frame - carryCount, input.Length - offset);
                input.Slice(offset, copy).CopyTo(carry.AsSpan(carryCount));
                carryCount += copy; offset += copy;
                if (carryCount != Frame) continue;
                carryCount = 0;
                long tick = Stopwatch.GetTimestamp();
                long start = Volatile.Read(ref origin);
                if (start == 0) continue;
                int marker = (int)(Stopwatch.GetElapsedTime(start, tick).TotalSeconds / 5);
                if (results.ContainsKey(marker) || !starts.TryGetValue(marker, out long sent)) continue;
                double delay = Stopwatch.GetElapsedTime(sent, tick).TotalMilliseconds;
                if (delay >= 0 && delay < 2000 && DetectTone(carry)) results.TryAdd(marker, delay);
            }
        };
        void Stopped(object? sender, StoppedEventArgs e)
        {
            if (Volatile.Read(ref ending) != 0) return;
            errors.Enqueue(e.Exception?.Message ?? "WASAPI stream stopped unexpectedly.");
            failed.Set();
        }
        capture.RecordingStopped += Stopped;
        playback.PlaybackStopped += Stopped;
        playback.Init(queue);
        capture.StartRecording();
        playback.Play();

        long begin = Stopwatch.GetTimestamp();
        Volatile.Write(ref origin, begin);
        try
        {
            for (int i = 0; i < minutes * 6000 && !failed.IsSet; i++)
            {
                double wait = i * 10 - Stopwatch.GetElapsedTime(begin).TotalMilliseconds;
                if (wait >= 1 && failed.Wait((int)wait)) break;
                int expectedNow = (int)(Stopwatch.GetElapsedTime(begin).TotalMilliseconds / 10);
                if (expectedNow - i > 3)
                {
                    lateFramesSkipped += expectedNow - i;
                    i = expectedNow;
                    if (i >= minutes * 6000) break;
                }
                int phase = i % MarkerPeriod;
                // Leave the first second for stream initialization and the last seconds for marker arrival.
                bool marker = phase is >= 100 and < 110;
                if (marker) starts.TryAdd(i / MarkerPeriod, Stopwatch.GetTimestamp());
                processor.Push(marker ? Marker : Silence, onFrame);
            }
        }
        finally
        {
            Volatile.Write(ref ending, 1);
            capture.Dispose(); // Join capture callbacks before taking the report snapshot.
            playback.Stop();
        }

        var points = results.OrderBy(x => x.Key).Select(x => new { ElapsedSeconds = x.Key * 5 + 1, LatencyMs = x.Value }).ToArray();
        var windows = points.GroupBy(x => x.ElapsedSeconds / 60)
            .Select(g => new { Minute = g.Key, Detected = g.Count(), MedianMs = Percentile(g.Select(x => x.LatencyMs), .5) }).ToArray();
        var report = new
        {
            Timestamp = DateTimeOffset.Now, RequestedMinutes = minutes, ElapsedSeconds = Stopwatch.GetElapsedTime(begin).TotalSeconds,
            Render = render.Name, Capture = record.Name, RequestedBufferMs = buffer,
            MarkersExpected = minutes * 12, MarkersSent = starts.Count, MarkersDetected = points.Length,
            MarkersMissed = starts.Count - points.Length, ProducerLateFramesSkipped = lateFramesSkipped,
            MedianLatencyMs = Percentile(points.Select(x => x.LatencyMs), .5),
            P95LatencyMs = Percentile(points.Select(x => x.LatencyMs), .95),
            MedianChangeMs = windows.Length > 1 ? windows[^1].MedianMs - windows[0].MedianMs : null,
            QueueDroppedSamples = queue.DroppedSamples, QueueUnderrunReads = queue.Underruns,
            Errors = errors.ToArray(), Windows = windows, Points = points,
            Note = "Synthetic sample enqueue to CABLE Output callback. Includes callback scheduling but excludes physical mic, OBS and calls. Bypass retains frame alignment; no audio saved."
        };
        string json = JsonSerializer.Serialize(report, new JsonSerializerOptions { WriteIndented = true });
        File.WriteAllText(reportPath, json);
        Console.WriteLine($"CABLE probe: {points.Length}/{starts.Count} markers; median {report.MedianLatencyMs:F1} ms; p95 {report.P95LatencyMs:F1} ms.");
        if (!errors.IsEmpty || points.Length == 0) throw new InvalidOperationException("Probe incomplete; inspect the report.");
    }

    internal static bool DetectTone(ReadOnlySpan<float> samples)
    {
        double real = 0, imaginary = 0;
        for (int i = 0; i < Frame; i++)
        {
            real += samples[i] * Cosine[i];
            imaginary += samples[i] * Tone[i];
        }
        return real * real + imaginary * imaginary > 25;
    }

    private static double? Percentile(IEnumerable<double> values, double percentile)
    {
        var sorted = values.Order().ToArray();
        return sorted.Length == 0 ? null : sorted[(int)Math.Ceiling(percentile * sorted.Length) - 1];
    }
}
