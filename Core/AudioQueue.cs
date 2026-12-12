using System.Runtime.InteropServices;
using NAudio.Wave;

namespace VoiceIsolateTray.Core;

internal sealed class AudioQueue(int capacity = 1440) : IWaveProvider
{
    private readonly float[] data = capacity > 0 ? new float[capacity] : throw new ArgumentOutOfRangeException(nameof(capacity));
    private readonly object sync = new();
    private int head, count;
    private long dropped, underruns;
    private bool primed;
    public WaveFormat WaveFormat { get; } = WaveFormat.CreateIeeeFloatWaveFormat(48000, 1);
    public int Count { get { lock (sync) return count; } }
    public long DroppedSamples { get { lock (sync) return dropped; } }
    public long Underruns { get { lock (sync) return underruns; } }

    public void Write(ReadOnlySpan<float> samples)
    {
        lock (sync)
        {
            int skip = Math.Max(0, samples.Length - data.Length);
            dropped += skip;
            samples = samples[skip..];
            int overflow = Math.Max(0, count + samples.Length - data.Length);
            head = (head + overflow) % data.Length;
            count -= overflow;
            dropped += overflow;
            int tail = (head + count) % data.Length;
            int first = Math.Min(samples.Length, data.Length - tail);
            samples[..first].CopyTo(data.AsSpan(tail));
            samples[first..].CopyTo(data);
            count += samples.Length;
            primed = true;
        }
    }

    public int Read(byte[] buffer, int offset, int countBytes)
    {
        if (countBytes % 4 != 0) throw new ArgumentException("Reads must contain complete float samples.");
        var target = MemoryMarshal.Cast<byte, float>(buffer.AsSpan(offset, countBytes));
        lock (sync)
        {
            int take = Math.Min(target.Length, count);
            int first = Math.Min(take, data.Length - head);
            data.AsSpan(head, first).CopyTo(target);
            data.AsSpan(0, take - first).CopyTo(target[first..]);
            target[take..].Clear();
            head = (head + take) % data.Length;
            count -= take;
            if (primed && take < target.Length) underruns++;
        }
        return countBytes;
    }
}
