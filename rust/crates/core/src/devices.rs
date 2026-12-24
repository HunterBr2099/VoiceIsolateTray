use serde::Serialize;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::{
    DEVICE_STATE_ACTIVE, EDataFlow, ERole, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
    eCapture, eCommunications, eConsole, eMultimedia, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, STGM_READ,
};
use windows::core::PWSTR;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataFlow {
    Render,
    Capture,
}

impl DataFlow {
    pub fn to_win32(self) -> EDataFlow {
        match self {
            DataFlow::Render => eRender,
            DataFlow::Capture => eCapture,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
    #[serde(rename = "Virtual")]
    pub is_virtual: bool,
}

pub fn ensure_com_mta() {
    // SAFETY: Safe to call per-thread; S_FALSE / RPC_E_CHANGED_MODE are benign if already initialized.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

pub fn is_virtual(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    ["cable", "vb-audio", "voicemeeter", "virtual", "vac "]
        .iter()
        .any(|hint| lower.contains(hint))
}

pub fn can_start_automatically(
    input_id: &str,
    output_id: &str,
    inputs: &[AudioDevice],
    outputs: &[AudioDevice],
    default_outputs: &[String],
) -> bool {
    inputs.iter().any(|d| d.id == input_id && !d.is_virtual)
        && outputs.iter().any(|d| d.id == output_id && d.is_virtual)
        && !default_outputs.iter().any(|id| id == output_id)
}

pub fn create_enumerator() -> windows::core::Result<IMMDeviceEnumerator> {
    ensure_com_mta();
    // SAFETY: Standard COM activation of MMDeviceEnumerator.
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

pub fn get_device_id(device: &IMMDevice) -> windows::core::Result<String> {
    // SAFETY: GetId returns a CoTaskMem-allocated null-terminated UTF-16 string.
    unsafe {
        let pwstr: PWSTR = device.GetId()?;
        let s = pwstr.to_string().unwrap_or_default();
        CoTaskMemFree(Some(pwstr.0 as *const _));
        Ok(s)
    }
}

pub fn get_friendly_name(device: &IMMDevice) -> String {
    // SAFETY: OpenPropertyStore + GetValue for PKEY_Device_FriendlyName.
    unsafe {
        let Ok(store) = device.OpenPropertyStore(STGM_READ) else {
            return String::from("(Unknown device)");
        };
        let Ok(prop) = store.GetValue(&PKEY_Device_FriendlyName) else {
            return String::from("(Unknown device)");
        };
        prop.to_string()
    }
}

pub fn list_devices(flow: DataFlow) -> windows::core::Result<Vec<AudioDevice>> {
    let enumerator = create_enumerator()?;
    // SAFETY: Enumerates active endpoints and extracts ID + friendly name.
    unsafe {
        let collection = enumerator.EnumAudioEndpoints(flow.to_win32(), DEVICE_STATE_ACTIVE)?;
        let count = collection.GetCount()?;
        let mut devices = Vec::with_capacity(count as usize);
        for i in 0..count {
            if let Ok(device) = collection.Item(i) {
                let id = get_device_id(&device).unwrap_or_default();
                let name = get_friendly_name(&device);
                let virt = is_virtual(&name);
                devices.push(AudioDevice {
                    id,
                    name,
                    is_virtual: virt,
                });
            }
        }
        Ok(devices)
    }
}

pub fn default_outputs() -> Vec<String> {
    let Ok(enumerator) = create_enumerator() else {
        return Vec::new();
    };
    let mut result = Vec::new();
    let roles: [ERole; 3] = [eConsole, eMultimedia, eCommunications];
    for role in roles {
        // SAFETY: Query default render endpoint per role; missing endpoint is ignored.
        unsafe {
            if let Ok(dev) = enumerator.GetDefaultAudioEndpoint(eRender, role)
                && let Ok(id) = get_device_id(&dev)
                && !result.contains(&id)
            {
                result.push(id);
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn virtual_detection_and_autostart_rules() {
        assert!(is_virtual("CABLE Input (VB-Audio Virtual Cable)"));
        assert!(!is_virtual("Headset Microphone (Fuxi-H3 Plus)"));

        let inputs = vec![AudioDevice {
            id: "mic".into(),
            name: "Fuxi-H3".into(),
            is_virtual: false,
        }];
        let outputs = vec![AudioDevice {
            id: "cable".into(),
            name: "CABLE Input".into(),
            is_virtual: true,
        }];
        assert!(can_start_automatically("mic", "cable", &inputs, &outputs, &["speakers".into()]));
        assert!(!can_start_automatically("mic", "cable", &inputs, &outputs, &["cable".into()]));
    }
}
