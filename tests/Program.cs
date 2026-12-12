using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text.Json;
using VoiceIsolateTray.Core;

if (args.Length >= 3 && args[0] == "--native-bench")
{
    NativeBenchmarks.Run(args[1], args[2..]);
    return;
}

if (args.Length == 2 && args[0] == "--window-check")
{
    WindowChecks.Run(args[1]);
    return;
}

if (args.Length == 2 && args[0] == "--perf")
{
    PerformanceChecks.Run(args[1]);
    return;
}

if (args.Length == 2 && args[0] == "--probe")
{
    HardwareProbe.Run(args[1]);
    return;
}

if (args.Length >= 2 && args[0] == "--cable-latency")
{
    int minutes = args.Length > 2 ? int.Parse(args[2]) : 30;
    CableLatencyProbe.Run(args[1], minutes);
    return;
}

static void Check(bool condition, string message)
{
    if (!condition) throw new InvalidOperationException(message);
}

static float[] Read(AudioQueue queue, int samples)
{
    var bytes = new byte[samples * 4];
    Check(queue.Read(bytes, 0, bytes.Length) == bytes.Length, "Provider must keep playback alive on underrun.");
    return MemoryMarshal.Cast<byte, float>(bytes).ToArray();
}

static float[] Sine(int hz) => Enumerable.Range(0, 480).Select(i => 0.2f * MathF.Sin(i * MathF.Tau * hz / 48000)).ToArray();
Check(CableLatencyProbe.DetectTone(Sine(1000)) && !CableLatencyProbe.DetectTone(Sine(1200))
    && !CableLatencyProbe.DetectTone(new float[480]), "Probe must detect its tone and reject silence and off-frequency audio.");
Console.WriteLine("PASS synthetic cable-marker detection");

var queue = new AudioQueue(5);
AudioDevice[] routeInputs = [new("mic", "Headset", false), new("webcam", "Webcam", false)];
AudioDevice[] routeOutputs = [new("cable", "CABLE Input", true), new("speakers", "Speakers", false)];
Check(AudioDevices.CanStartAutomatically("mic", "cable", routeInputs, routeOutputs, [])
    && !AudioDevices.CanStartAutomatically("missing", "cable", routeInputs, routeOutputs, [])
    && !AudioDevices.CanStartAutomatically("mic", "speakers", routeInputs, routeOutputs, [])
    && !AudioDevices.CanStartAutomatically("mic", "cable", routeInputs, routeOutputs, ["cable"]),
    "Automatic capture requires the selected microphone and a non-default virtual output.");
var deviceEvents = new List<string?>();
var deviceNotifications = new AudioDeviceNotifications(deviceEvents.Add);
deviceNotifications.OnDeviceStateChanged("mic", NAudio.CoreAudioApi.DeviceState.Unplugged);
deviceNotifications.OnDeviceStateChanged("mic", NAudio.CoreAudioApi.DeviceState.Active);
deviceNotifications.OnDefaultDeviceChanged(NAudio.CoreAudioApi.DataFlow.Capture, NAudio.CoreAudioApi.Role.Console, "webcam");
Check(deviceEvents.SequenceEqual(new string?[] { null, "mic", null }),
    "Only an active endpoint reports a connection; changing the Windows default does not.");
Console.WriteLine("PASS audio device notification and automatic route safety");
Check(Read(queue, 3).All(x => x == 0) && queue.Underruns == 0, "Startup silence is not an underrun.");
queue.Write([1, 2, 3]);
Check(Read(queue, 2).SequenceEqual(new float[] { 1, 2 }), "FIFO order.");
queue.Write([4, 5, 6, 7, 8]);
Check(queue.Count == 5 && queue.DroppedSamples == 1, "Bounded queue must discard oldest data on overflow.");
Check(Read(queue, 7).SequenceEqual(new float[] { 4, 5, 6, 7, 8, 0, 0 }), "Wraparound and underrun zero fill.");
Check(queue.Underruns == 1, "Underrun telemetry.");
queue.Write([9, 10]);
var offset = Enumerable.Repeat((byte)0xAA, 16).ToArray();
queue.Read(offset, 4, 8);
Check(MemoryMarshal.Cast<byte, float>(offset.AsSpan(4, 8)).SequenceEqual(new float[] { 9, 10 }), "Provider offset.");
Check(offset[0] == 0xAA && offset[15] == 0xAA, "Read must respect buffer boundaries.");
try { queue.Read(new byte[3], 0, 3); throw new Exception("Unaligned read accepted."); }
catch (ArgumentException) { }
Console.WriteLine("PASS bounded queue, wraparound, offsets, overflow, underruns");

var concurrent = new AudioQueue(1440);
var producer = Task.Run(() => { for (int i = 0; i < 2000; i++) concurrent.Write(new float[480]); });
var consumer = Task.Run(() => { var bytes = new byte[1920]; for (int i = 0; i < 2000; i++) concurrent.Read(bytes, 0, bytes.Length); });
Task.WaitAll(producer, consumer);
Check(concurrent.Count is >= 0 and <= 1440, "Concurrent queue capacity invariant.");
Console.WriteLine("PASS concurrent producer/consumer");

// Compare arbitrary oversized writes/partial reads against an independent FIFO model.
var ring = new AudioQueue(37);
var model = new Queue<float>();
var randomQueue = new Random(17);
long expectedDropped = 0;
for (int step = 0; step < 2000; step++)
{
    if (randomQueue.Next(2) == 0)
    {
        var values = Enumerable.Range(0, randomQueue.Next(100)).Select(i => (float)(step * 100 + i)).ToArray();
        foreach (float value in values)
        {
            if (model.Count == 37) { model.Dequeue(); expectedDropped++; }
            model.Enqueue(value);
        }
        ring.Write(values);
    }
    else
    {
        foreach (float actual in Read(ring, randomQueue.Next(60)))
            Check(actual == (model.Count > 0 ? model.Dequeue() : 0), "Random FIFO model mismatch.");
    }
    Check(ring.Count == model.Count && ring.DroppedSamples == expectedDropped, "Random FIFO counters.");
}
Console.WriteLine("PASS randomized FIFO model including oversized/empty writes and partial reads");

// Simulate 20 minutes with a slower consumer and occasional stalls, without waiting in real time.
var drifting = new AudioQueue(1440);
var driftFrame = new float[480];
var driftBytes = new byte[1920];
long samplePosition = 0;
for (int step = 0; step < 120_000; step++)
{
    for (int i = 0; i < driftFrame.Length; i++) driftFrame[i] = samplePosition++;
    drifting.Write(driftFrame);
    if (step % 200 != 0)
    {
        drifting.Read(driftBytes, 0, driftBytes.Length);
        float oldest = MemoryMarshal.Cast<byte, float>(driftBytes)[0];
        Check(samplePosition - oldest <= 1448, "Progressive backlog exceeded the 30 ms queue bound.");
    }
    Check(drifting.Count <= 1440, "Drift must not grow the queue indefinitely.");
}
Check(drifting.DroppedSamples > 0, "Drift fixture must exercise backlog recovery.");
Console.WriteLine("PASS simulated 20-minute clock drift/stalls: application queue remains bounded to 30 ms");

using (var processor = new FrameProcessor())
{
    int frames = 0;
    FrameProcessor.FrameReady sink = result =>
    {
        Check(result.Length == 480, "Exact RNNoise frame size.");
        foreach (float value in result) Check(float.IsFinite(value) && value is >= -1 and <= 1, "Finite/clipped output.");
        frames++;
    };
    processor.Push(new float[479], sink);
    Check(frames == 0, "Partial frames must be retained.");
    processor.Push(new float[2], sink);
    Check(frames == 1, "Fragmented frame assembly.");
    processor.Push(Enumerable.Repeat(float.NaN, 479).ToArray(), sink);
    Check(frames == 2, "Bad input sanitation and remainder accounting.");
    processor.Push(Enumerable.Repeat(float.PositiveInfinity, 480).ToArray(), sink);
    processor.Push(Enumerable.Repeat(3f, 480).ToArray(), sink);
    processor.Strength = -1; Check(processor.Strength == 0, "Lower intensity boundary.");
    processor.Strength = 101; Check(processor.Strength == 100, "Upper intensity boundary.");
}
Console.WriteLine("PASS native loading, frame assembly, input sanitation, strength limits");
Console.WriteLine($"Native backend: {NativeDenoiser.Backend}; loaded: {NativeDenoiser.IsLoaded}");

using (var processor = new FrameProcessor { Enabled = false })
{
    var samples = new float[480];
    var previous = new float[480];
    int frameIndex = 0;
    double maxError = 0;
    FrameProcessor.FrameReady sink = result =>
    {
        if (frameIndex >= 20)
            for (int i = 0; i < result.Length; i++) maxError = Math.Max(maxError, Math.Abs(result[i] - previous[i]));
    };
    for (; frameIndex < 80; frameIndex++)
    {
        for (int i = 0; i < 480; i++) samples[i] = 0.2f * MathF.Sin((frameIndex * 480 + i) * 0.13f);
        processor.Push(samples, sink);
        samples.CopyTo(previous, 0);
    }
    Check(maxError < 0.00001, $"Bypass must preserve delayed input; max error {maxError}.");
}
Console.WriteLine("PASS sample-accurate bypass after transition, with one-frame alignment");

double inputPower = 0, outputPower = 0;
const int frameCount = 1000;
using (var processor = new FrameProcessor { Strength = 100 })
{
    var random = new Random(42);
    var samples = new float[480];
    int index = 0;
    FrameProcessor.FrameReady sink = result =>
    {
        if (index < 100) return;
        foreach (float value in result) outputPower += value * (double)value;
    };
    // Warm up JIT/native FFT initialization before timing and allocation measurement.
    for (int i = 0; i < 30; i++) processor.Push(samples, sink);
    var allocations = GC.GetAllocatedBytesForCurrentThread();
    var watch = Stopwatch.StartNew();
    for (; index < frameCount; index++)
    {
        for (int i = 0; i < samples.Length; i++)
        {
            samples[i] = (random.NextSingle() * 2 - 1) * 0.04f;
            if (index >= 100) inputPower += samples[i] * (double)samples[i];
        }
        processor.Push(samples, sink);
    }
    watch.Stop();
    var allocated = GC.GetAllocatedBytesForCurrentThread() - allocations;
    double db = 10 * Math.Log10(inputPower / Math.Max(outputPower, 1e-20));
    Check(db > 6, $"Expected broadband synthetic noise reduction >6 dB, got {db:F1} dB.");
    Check(allocated < 4096, $"Audio path allocated {allocated} bytes in {frameCount} frames.");
    var report = new
    {
        Timestamp = DateTimeOffset.Now, Frames = frameCount, AudioSeconds = frameCount / 100.0,
        ElapsedMs = watch.Elapsed.TotalMilliseconds, MsPerFrame = watch.Elapsed.TotalMilliseconds / frameCount,
        RealTimeFactor = watch.Elapsed.TotalSeconds / (frameCount / 100.0),
        ManagedAllocatedBytes = allocated, SyntheticNoiseReductionDb = db,
        Note = "Synthetic offline test. Not physical microphone CPU or measured end-to-end latency."
    };
    Console.WriteLine(JsonSerializer.Serialize(report, new JsonSerializerOptions { WriteIndented = true }));
    Console.WriteLine("PASS synthetic noise reduction and bounded managed allocations");
    if (args.Length == 1) File.WriteAllText(args[0], JsonSerializer.Serialize(report, new JsonSerializerOptions { WriteIndented = true }));
}

using (var processor = new FrameProcessor { SpeechFocus = true, Strength = 100 })
{
    int frames = 0;
    processor.Push(new float[480 * 100], samples =>
    {
        foreach (float sample in samples) Check(float.IsFinite(sample) && Math.Abs(sample) < 0.001, "Focus on silence remains stable.");
        frames++;
    });
    Check(frames == 100 && processor.SpeechProbability is >= 0 and <= 1, "Speech focus VAD range.");
}
Console.WriteLine("PASS speech focus stability");

using (var engine = new AudioEngine())
{
    try { engine.Start(new Settings()); throw new Exception("Missing route accepted."); }
    catch (InvalidOperationException) { }
    Check(!engine.Running && !engine.Monitoring, "Failed starts must leave the engine stopped.");
    engine.Stop(); engine.Stop();
}
Console.WriteLine("PASS failed start cleanup and idempotent stop");
Console.WriteLine("ALL CHECKS PASSED");
