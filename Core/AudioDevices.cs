using NAudio.CoreAudioApi;

namespace VoiceIsolateTray.Core;

internal sealed record AudioDevice(string Id, string Name, bool Virtual)
{
    public override string ToString() => Name;
}

internal static class AudioDevices
{
    internal static bool CanStartAutomatically(string inputId, string outputId, IEnumerable<AudioDevice> inputs,
        IEnumerable<AudioDevice> outputs, IEnumerable<string> defaultOutputs) =>
        inputs.Any(device => device.Id == inputId && !device.Virtual)
        && outputs.Any(device => device.Id == outputId && device.Virtual)
        && !defaultOutputs.Contains(outputId);

    // Endpoint names are hints only: an unrecognized cable is selectable with an explicit routing confirmation.
    public static bool IsVirtual(string name) => new[] { "CABLE", "VB-Audio", "VoiceMeeter", "Virtual", "VAC " }
        .Any(hint => name.Contains(hint, StringComparison.OrdinalIgnoreCase));

    public static AudioDevice[] List(DataFlow flow)
    {
        using var enumerator = new MMDeviceEnumerator();
        var collection = enumerator.EnumerateAudioEndPoints(flow, DeviceState.Active);
        var devices = new List<AudioDevice>();
        foreach (var device in collection)
        {
            using (device) devices.Add(new(device.ID, device.FriendlyName, IsVirtual(device.FriendlyName)));
        }
        return devices.ToArray();
    }
}
