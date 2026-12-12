using System.Reflection;
using System.Runtime.InteropServices;
using System.Runtime.Intrinsics.X86;
using System.Security.Cryptography;

namespace VoiceIsolateTray.Core;

internal sealed class NativeDenoiser : IDisposable
{
    internal const int FrameSize = 480;
    private nint state;
    private static readonly object LoadLock = new();
    private static nint library;
    internal static string Backend => Avx2.IsSupported ? "AVX2 (Zen 2 tuning)" : "x64";
    internal static bool IsLoaded => library != 0;

    public NativeDenoiser()
    {
        lock (LoadLock)
        {
            if (library == 0)
            {
                // IsSupported also checks OS support before selecting the AVX2 instruction set.
                string resourceName = Avx2.IsSupported ? "rnnoise-avx2.dll" : "rnnoise.dll";
                using var resource = Assembly.GetExecutingAssembly().GetManifestResourceStream(resourceName)
                    ?? throw new FileNotFoundException("Embedded RNNoise library missing.");
                using var data = new MemoryStream();
                resource.CopyTo(data);
                var bytes = data.ToArray();
                var hash = Convert.ToHexString(SHA256.HashData(bytes));
                var directory = Path.Combine(Settings.DirectoryPath, "native", hash);
                Directory.CreateDirectory(directory);
                var path = Path.Combine(directory, "rnnoise.dll");
                if (!File.Exists(path) || Convert.ToHexString(SHA256.HashData(File.ReadAllBytes(path))) != hash)
                {
                    var temp = path + $".{Environment.ProcessId}.tmp";
                    File.WriteAllBytes(temp, bytes);
                    File.Move(temp, path, true);
                }
                library = NativeLibrary.Load(path);
                NativeLibrary.SetDllImportResolver(typeof(NativeDenoiser).Assembly,
                    (name, _, _) => name == "rnnoise" ? library : 0);
            }
            // RNNoise v0.1 initializes a shared FFT table on the first processed frame.
            state = rnnoise_create();
            if (state == 0) throw new OutOfMemoryException("RNNoise initialization failed.");
            var silence = new float[FrameSize];
            rnnoise_process_frame(state, silence, silence);
        }
    }

    public float Process(float[] input, float[] output)
    {
        ObjectDisposedException.ThrowIf(state == 0, this);
        if (input.Length != FrameSize || output.Length != FrameSize)
            throw new ArgumentException("RNNoise needs exactly 480 samples.");
        return rnnoise_process_frame(state, output, input);
    }

    public void Dispose()
    {
        if (state == 0) return;
        rnnoise_destroy(state);
        state = 0;
    }

    [DllImport("rnnoise", CallingConvention = CallingConvention.Cdecl)]
    private static extern nint rnnoise_create();
    [DllImport("rnnoise", CallingConvention = CallingConvention.Cdecl)]
    private static extern void rnnoise_destroy(nint state);
    [DllImport("rnnoise", CallingConvention = CallingConvention.Cdecl)]
    private static extern float rnnoise_process_frame(nint state, [Out] float[] output, [In] float[] input);
}
