namespace VoiceIsolateTray.Core;

internal sealed class FrameProcessor : IDisposable
{
    private readonly NativeDenoiser denoiser = new();
    private readonly float[] frame = new float[480];
    private readonly float[] wet = new float[480];
    private readonly float[] dryDelay = new float[480];
    private readonly float[] output = new float[480];
    private int filled;
    private float mix = 0.8f;
    private float focusGain = 1;
    private float level, reduction, speech;
    private int enabled = 1, strength = 80, focus;
    public bool Enabled { get => Volatile.Read(ref enabled) != 0; set => Volatile.Write(ref enabled, value ? 1 : 0); }
    public int Strength { get => Volatile.Read(ref strength); set => Volatile.Write(ref strength, Math.Clamp(value, 0, 100)); }
    public bool SpeechFocus { get => Volatile.Read(ref focus) != 0; set => Volatile.Write(ref focus, value ? 1 : 0); }
    public float Level => Volatile.Read(ref level);
    public float ReductionDb => Volatile.Read(ref reduction);
    public float SpeechProbability => Volatile.Read(ref speech);

    // The output span belongs to this processor and is consumed synchronously, with no per-frame allocation.
    public delegate void FrameReady(ReadOnlySpan<float> samples);
    public void Push(ReadOnlySpan<float> samples, FrameReady onFrame)
    {
        foreach (float raw in samples)
        {
            frame[filled++] = float.IsFinite(raw) ? Math.Clamp(raw, -1, 1) * 32768f : 0;
            if (filled != 480) continue;
            ProcessFrame();
            onFrame(output);
            filled = 0;
        }
    }

    private void ProcessFrame()
    {
        float vad = denoiser.Process(frame, wet);
        float targetMix = Enabled ? Strength / 100f : 0;
        // A VAD gate suppresses non-speech; it cannot identify or separate speakers.
        float targetGain = SpeechFocus && targetMix > 0 ? 0.12f + 0.88f * Math.Clamp((vad - 0.10f) / 0.55f, 0, 1) : 1;
        double inputPower = 0, outputPower = 0;
        for (int i = 0; i < 480; i++)
        {
            mix += (targetMix - mix) * 0.004f;
            focusGain += (targetGain - focusGain) * (targetGain > focusGain ? 0.01f : 0.0005f);
            // Match RNNoise's 10 ms algorithmic delay to avoid comb filtering when mixing dry/wet.
            float dry = dryDelay[i];
            float clean = (dry + (wet[i] - dry) * mix) * focusGain / 32768f;
            output[i] = float.IsFinite(clean) ? Math.Clamp(clean, -1, 1) : 0;
            inputPower += dry * (double)dry / (32768.0 * 32768.0);
            outputPower += output[i] * (double)output[i];
            dryDelay[i] = frame[i];
        }
        Volatile.Write(ref level, (float)Math.Sqrt(inputPower / 480));
        Volatile.Write(ref reduction, inputPower > 1e-8 ? Math.Clamp((float)(10 * Math.Log10((inputPower + 1e-12) / (outputPower + 1e-12))), 0, 60) : 0);
        Volatile.Write(ref speech, vad);
    }

    public void Dispose() => denoiser.Dispose();
}
