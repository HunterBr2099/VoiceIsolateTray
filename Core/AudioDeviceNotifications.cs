using NAudio.CoreAudioApi;
using NAudio.CoreAudioApi.Interfaces;

namespace VoiceIsolateTray.Core;

internal sealed class AudioDeviceNotifications(Action<string?> changed) : IMMNotificationClient
{
    public void OnDeviceStateChanged(string id, DeviceState state) => changed(state == DeviceState.Active ? id : null);
    public void OnDeviceAdded(string id) => changed(id);
    public void OnDeviceRemoved(string id) => changed(null);
    public void OnDefaultDeviceChanged(DataFlow flow, Role role, string id) => changed(null);
    public void OnPropertyValueChanged(string id, PropertyKey key) { }
}
