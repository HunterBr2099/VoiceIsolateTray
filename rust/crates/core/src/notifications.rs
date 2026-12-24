use crate::devices::create_enumerator;
use std::sync::Arc;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::{
    DEVICE_STATE, DEVICE_STATE_ACTIVE, EDataFlow, ERole, IMMDeviceEnumerator,
    IMMNotificationClient, IMMNotificationClient_Impl,
};
use windows::core::{PCWSTR, Result};
use windows_core::implement;

type Callback = Arc<dyn Fn(Option<String>) + Send + Sync>;

#[implement(IMMNotificationClient)]
struct NotificationClient {
    on_change: Callback,
}

impl IMMNotificationClient_Impl for NotificationClient_Impl {
    fn OnDeviceStateChanged(&self, pwstrdeviceid: &PCWSTR, dwnewstate: DEVICE_STATE) -> Result<()> {
        if dwnewstate == DEVICE_STATE_ACTIVE {
            let id = unsafe { pwstrdeviceid.to_string().ok() };
            (self.on_change)(id);
        } else {
            (self.on_change)(None);
        }
        Ok(())
    }

    fn OnDeviceRemoved(&self, _pwstrdeviceid: &PCWSTR) -> Result<()> {
        (self.on_change)(None);
        Ok(())
    }

    fn OnDeviceAdded(&self, pwstrdeviceid: &PCWSTR) -> Result<()> {
        let id = unsafe { pwstrdeviceid.to_string().ok() };
        (self.on_change)(id);
        Ok(())
    }

    fn OnDefaultDeviceChanged(
        &self,
        _flow: EDataFlow,
        _role: ERole,
        _pwstrdefaultdeviceid: &PCWSTR,
    ) -> Result<()> {
        (self.on_change)(None);
        Ok(())
    }

    fn OnPropertyValueChanged(&self, _pwstrdeviceid: &PCWSTR, _key: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

/// Registers an `IMMNotificationClient` and unregisters it cleanly on Drop.
pub struct DeviceNotifier {
    enumerator: IMMDeviceEnumerator,
    client: IMMNotificationClient,
}

impl DeviceNotifier {
    pub fn register<F>(on_change: F) -> Result<Self>
    where
        F: Fn(Option<String>) + Send + Sync + 'static,
    {
        let enumerator = create_enumerator()?;
        let client: IMMNotificationClient = NotificationClient {
            on_change: Arc::new(on_change),
        }
        .into();
        // SAFETY: Valid COM enumerator and implemented IMMNotificationClient.
        unsafe {
            enumerator.RegisterEndpointNotificationCallback(&client)?;
        }
        Ok(Self { enumerator, client })
    }
}

impl Drop for DeviceNotifier {
    fn drop(&mut self) {
        // SAFETY: Unregisters the exact client registered in `register`.
        unsafe {
            let _ = self
                .enumerator
                .UnregisterEndpointNotificationCallback(&self.client);
        }
    }
}
