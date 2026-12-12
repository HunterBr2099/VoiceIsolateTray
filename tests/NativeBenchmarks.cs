using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text.Json;

internal static class NativeBenchmarks
{
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)] private delegate nint Create();
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)] private delegate void Destroy(nint state);
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)] private delegate float Process(nint state, [Out] float[] output, [In] float[] input);

    public static void Run(string reportPath, string[] paths)
    {
        const int frames = 2048, rounds = 7;
        var random = new Random(93);
        var inputs = new float[frames][];
        for (int frame = 0; frame < frames; frame++)
        {
            inputs[frame] = new float[480];
            for (int i = 0; i < 480; i++)
            {
                int position = frame * 480 + i;
                float envelope = (frame / 60) % 3 == 0 ? 0 : 0.15f;
                inputs[frame][i] = 32768 * (envelope * MathF.Sin(position * 0.018f) +
                    envelope * 0.4f * MathF.Sin(position * 0.036f) + (random.NextSingle() * 2 - 1) * 0.025f);
            }
        }
        var libraries = paths.Select(path => NativeLibrary.Load(Path.GetFullPath(path))).ToArray();
        try
        {
            var create = libraries.Select(lib => Marshal.GetDelegateForFunctionPointer<Create>(NativeLibrary.GetExport(lib, "rnnoise_create"))).ToArray();
            var destroy = libraries.Select(lib => Marshal.GetDelegateForFunctionPointer<Destroy>(NativeLibrary.GetExport(lib, "rnnoise_destroy"))).ToArray();
            var process = libraries.Select(lib => Marshal.GetDelegateForFunctionPointer<Process>(NativeLibrary.GetExport(lib, "rnnoise_process_frame"))).ToArray();
            var expected = new float[frames * 480];
            var expectedVad = new float[frames];
            var differences = new double[paths.Length];
            var timings = paths.Select(_ => new List<double>()).ToArray();
            var output = new float[480];
            for (int library = 0; library < paths.Length; library++)
            {
                nint state = create[library]();
                if (state == 0) throw new OutOfMemoryException();
                try
                {
                    for (int frame = 0; frame < frames; frame++)
                    {
                        float vad = process[library](state, output, inputs[frame]);
                        if (!float.IsFinite(vad) || vad is < 0 or > 1) throw new Exception("Invalid VAD.");
                        if (library == 0) expectedVad[frame] = vad;
                        else if (vad != expectedVad[frame]) throw new Exception($"VAD mismatch: {paths[library]}, frame {frame}.");
                        for (int i = 0; i < output.Length; i++)
                        {
                            if (!float.IsFinite(output[i])) throw new Exception("Non-finite native output.");
                            int index = frame * 480 + i;
                            if (library == 0) expected[index] = output[i];
                            else differences[library] = Math.Max(differences[library], Math.Abs(output[i] - expected[index]) / 32768.0);
                        }
                    }
                }
                finally { destroy[library](state); }
                if (differences[library] != 0) throw new Exception($"Native output differs from baseline: {paths[library]}.");
            }
            // Alternate the order to reduce bias from warm-up and changing CPU frequency.
            for (int round = 0; round < rounds; round++)
            {
                for (int offset = 0; offset < paths.Length; offset++)
                {
                    int library = (round + offset) % paths.Length;
                    nint state = create[library]();
                    if (state == 0) throw new OutOfMemoryException();
                    try
                    {
                        for (int i = 0; i < 32; i++) process[library](state, output, inputs[i]);
                        var watch = Stopwatch.StartNew();
                        foreach (var input in inputs) process[library](state, output, input);
                        timings[library].Add(watch.Elapsed.TotalMilliseconds / frames);
                    }
                    finally { destroy[library](state); }
                }
            }
            var results = paths.Select((path, i) => new
            {
                Library = Path.GetFileName(path), FramesPerRound = frames, Rounds = rounds,
                MedianMsPerFrame = timings[i].Order().ElementAt(rounds / 2),
                MinMsPerFrame = timings[i].Min(), MaxMsPerFrame = timings[i].Max(),
                MaxNormalizedSampleDifference = differences[i], Measurements = timings[i]
            }).ToArray();
            string json = JsonSerializer.Serialize(new { Timestamp = DateTimeOffset.Now,
                Avx2 = System.Runtime.Intrinsics.X86.Avx2.IsSupported, Results = results,
                Note = "Synthetic offline, interleaved native-only comparison. Not speech quality or end-to-end latency." }, new JsonSerializerOptions { WriteIndented = true });
            File.WriteAllText(reportPath, json);
            Console.WriteLine(json);
        }
        finally { foreach (nint library in libraries) NativeLibrary.Free(library); }
    }
}
