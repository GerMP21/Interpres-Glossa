// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `eco.interpres.Ble` interface. It has no way to write a characteristic.

use interpres_client::{
    ApiError, BleRadio, BleScan, BleService, BleTraffic, BleTrafficState, ErrorCode, StreamKind,
};
use zbus::{Connection, OwnedFd, fdo::DBusProxy, interface, message::Header, names::BusName};

#[cfg(feature = "ble-capture")]
use {
    crate::{ble::request, sessions::Recorder, traffic},
    interpres_client::BleTrafficProgress,
    serde_json::json,
    std::sync::Arc,
};

use super::{Context, sender};
use crate::ble::{Radio, subscription};

pub struct Ble {
    pub context: Context,
    /// Nothing if the flag is off.
    pub radio: Option<Radio>,
}

impl Ble {
    fn radio(&self) -> Result<&Radio, ApiError> {
        self.radio.as_ref().ok_or_else(|| {
            ApiError::new(
                ErrorCode::Unsupported,
                "Bluetooth is disabled in the configuration",
                "Set `ble = true` in `/etc/interpres/flags.toml` and restart the service.",
            )
        })
    }
}

#[cfg(not(feature = "ble-capture"))]
impl Ble {
    async fn capture(
        &self,
        _: &str,
        _: u16,
        _: &Header<'_>,
        _: &Connection,
    ) -> Result<BleTraffic, ApiError> {
        Err(ApiError::new(
            ErrorCode::Unsupported,
            "This build does not capture the Bluetooth traffic",
            "Install a build of Interpres that includes it.",
        ))
    }
}

#[cfg(feature = "ble-capture")]
impl Ble {
    async fn capture(
        &self,
        address: &str,
        seconds: u16,
        header: &Header<'_>,
        connection: &Connection,
    ) -> Result<BleTraffic, ApiError> {
        let radio = self.radio()?;
        let context = &self.context;
        let traffic = context.traffic.as_ref().ok_or_else(|| {
            ApiError::new(
                ErrorCode::Unsupported,
                "Capturing the Bluetooth traffic is disabled in the configuration",
                "Set `ble_capture = true` in `/etc/interpres/flags.toml` and restart the \
                 service.",
            )
        })?;
        let wrong = |message: String, action: &str| {
            Err(ApiError::new(ErrorCode::Unsupported, message, action))
        };
        let Some(chosen) = traffic::address(address) else {
            let message = format!("`{address}` is not the address of a device");
            return wrong(
                message,
                "Use one from `ble scan`, such as C4:11:22:33:44:55.",
            );
        };
        if !(1..=traffic::LONGEST).contains(&seconds) {
            let message = format!("A capture lasts from 1 to {} seconds", traffic::LONGEST);
            return wrong(message, "Choose another time.");
        }
        context.may_read(connection, header).await?;
        let address = address.to_ascii_uppercase();
        let sender = sender(header)?;
        let (bus, was_connected) = radio.is_connected(&address).await?;
        let dbus = DBusProxy::new(connection).await?;
        let label = super::describe(&dbus, sender).await;
        let reserved = traffic.start(sender.as_str(), &address)?;
        let mut record = request(&bus, &label, "ble.capture");
        record.parameters = json!({ "device": address, "seconds": seconds });
        let (signal, file) = context
            .operator
            .start_capture(record, ("trafico", "btsnoop"), traffic::largest(seconds))
            .await?;
        let mut result = BleTraffic {
            session: signal.session.clone(),
            file: signal.name.clone(),
            device: address,
            was_connected,
            end: traffic::End::Failed.as_str().into(),
            ..BleTraffic::default()
        };
        // A client that left before this was reserved would never stop it.
        let name = BusName::from(sender.to_owned());
        if !dbus.name_has_owner(name).await.unwrap_or(false) {
            let traffic = traffic.clone();
            let client = sender.to_string();
            tokio::spawn(async move { traffic.stop(&client).await });
        }
        let connect = Arc::clone(&context.adapters.traffic);
        let work = move || {
            let captured = traffic::capture(&connect, chosen, seconds, file, &reserved.running);
            // It stays reserved until its result is stored.
            (captured, reserved)
        };
        let (captured, _reserved) = match tokio::task::spawn_blocking(work).await {
            Ok((captured, reserved)) => {
                (captured.map_err(|e| signal.not_stored(&e)), Some(reserved))
            }
            Err(error) => {
                let action = "Restart the service and report it.";
                let error = ApiError::new(ErrorCode::Internal, error.to_string(), action);
                (Err(error), None)
            }
        };
        let mut error = match captured {
            Ok(captured) => {
                result.progress = BleTrafficProgress {
                    active: false,
                    seconds: captured.seconds,
                    packets: captured.packets,
                    others: captured.counts.others,
                    keys: captured.counts.keys,
                    lost: captured.counts.lost,
                };
                result.sha256 = captured.sha256;
                result.end = captured.end.as_str().into();
                captured.problem
            }
            Err(problem) => Some(problem),
        };
        if let Some(error) = &mut error {
            *error = error.clone().on_bus(&bus);
            result.problem.clone_from(&error.message);
            result.action.clone_from(&error.action);
        }
        let progress = &result.progress;
        let details = json!({
            "packets": progress.packets,
            "others": progress.others,
            "keys": progress.keys,
            "lost": progress.lost,
            "sha256": result.sha256,
            "was_connected": was_connected,
            "end": result.end,
        });
        let empty = progress.packets == 0;
        let (name, lost) = (result.file.clone(), progress.lost);
        if empty {
            result.file.clear();
        }
        let operator = &context.operator;
        let ended = operator.end_capture(signal, details, error.as_ref(), empty);
        ended.await?;
        if lost > 0 {
            let record = move |recorder: &mut Recorder| {
                recorder.loss(Some(&name), "traffic_overrun", Some(lost))
            };
            if let Err(error) = operator.recorder(record).await {
                eprintln!("interpres: cannot record a loss: {error}");
            }
        }
        match error {
            // There is no file to talk about.
            Some(error) if empty => Err(error),
            _ => Ok(result),
        }
    }
}

/// Takes back what a client that already left had just obtained.
async fn check_present(
    context: &Context,
    dbus: &DBusProxy<'_>,
    header: &Header<'_>,
) -> Result<(), ApiError> {
    let sender = sender(header)?;
    let name = BusName::from(sender.to_owned());
    if !dbus.name_has_owner(name).await.unwrap_or(false) {
        context.leave(sender.as_str()).await;
    }
    Ok(())
}

#[interface(name = "eco.interpres.Ble")]
impl Ble {
    /// Whether the Bluetooth radio can be used, and what to do if not.
    async fn get_radio(&self) -> Result<BleRadio, ApiError> {
        self.radio()?.radio().await
    }

    /// Starts to look for devices, until the caller stops it or leaves.
    async fn start_scan(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<(), ApiError> {
        let radio = self.radio()?;
        self.context.may_read(connection, &header).await?;
        let sender = sender(&header)?;
        let dbus = DBusProxy::new(connection).await?;
        let label = super::describe(&dbus, sender).await;
        radio.start_scan(sender.as_str(), &label).await?;
        check_present(&self.context, &dbus, &header).await
    }

    /// What the scan of the caller has heard until now.
    async fn get_devices(&self, #[zbus(header)] header: Header<'_>) -> Result<BleScan, ApiError> {
        let client = sender(&header)?.as_str();
        self.radio()?.devices(client).await
    }

    /// Ends the scan of the caller, and records what it heard.
    async fn stop_scan(&self, #[zbus(header)] header: Header<'_>) -> Result<BleScan, ApiError> {
        let client = sender(&header)?.as_str();
        self.radio()?.stop_scan(client).await
    }

    /// Connects to a device that was heard, and returns its services. It belongs to
    /// the caller until it disconnects or leaves.
    async fn connect(
        &self,
        address: String,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<Vec<BleService>, ApiError> {
        let radio = self.radio()?;
        self.context.may_read(connection, &header).await?;
        let sender = sender(&header)?;
        let dbus = DBusProxy::new(connection).await?;
        let label = super::describe(&dbus, sender).await;
        let services = radio.connect(sender.as_str(), &label, &address).await?;
        check_present(&self.context, &dbus, &header).await?;
        Ok(services)
    }

    /// Leaves a device. A connection that another program made stays.
    async fn disconnect(
        &self,
        address: String,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<(), ApiError> {
        let client = sender(&header)?.as_str();
        self.context.leave_device(client, &address).await
    }

    /// Reads a characteristic of a device of the caller, by its handle.
    async fn read(
        &self,
        address: String,
        characteristic: u16,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<Vec<u8>, ApiError> {
        let client = sender(&header)?.as_str();
        self.radio()?.read(client, &address, characteristic).await
    }

    /// Asks a device to notify a characteristic, which writes one descriptor of the
    /// device and nothing else. Returns a socket with one record for each notification.
    async fn subscribe(
        &self,
        address: String,
        characteristic: u16,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<OwnedFd, ApiError> {
        let radio = self.radio()?;
        let context = &self.context;
        let client = sender(&header)?.as_str();
        let bus = radio
            .check_subscription(client, &address, characteristic)
            .await?;
        let name = subscription(&bus, &address, characteristic);
        if context.captures.is_active(&name) {
            let message = "This client is already subscribed";
            let action = "End that subscription first.";
            return Err(ApiError::new(ErrorCode::Busy, message, action).on_bus(bus));
        }
        let session = context.operator.session(&bus).await?;
        let permit = context
            .authorizer
            .permit_subscription(connection, &header, &bus, session)
            .await?;
        let (notifications, recording) = radio
            .subscribe(permit, client, &address, characteristic)
            .await?;
        let socket = context
            .captures
            .start(&name, StreamKind::Messages, notifications, recording)
            .map_err(|error| super::not_started(&bus, &error))?;
        let dbus = DBusProxy::new(connection).await?;
        check_present(context, &dbus, &header).await?;
        Ok(socket.into())
    }

    /// Records the traffic of one device to a file of the session, and answers when it
    /// ends. It never has other devices nor keys: it counts them.
    async fn capture_traffic(
        &self,
        address: String,
        seconds: u16,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<BleTraffic, ApiError> {
        self.capture(&address, seconds, &header, connection).await
    }

    /// The capture of traffic in progress, of any client. Whoever uses this computer can
    /// know it.
    fn get_traffic(&self) -> BleTrafficState {
        #[cfg(feature = "ble-capture")]
        if let Some(traffic) = &self.context.traffic {
            return traffic.state();
        }
        BleTrafficState::default()
    }

    /// Ends the capture of traffic of the caller, once it is recorded.
    async fn stop_traffic(&self, #[zbus(header)] header: Header<'_>) -> Result<(), ApiError> {
        let _client = sender(&header)?.as_str();
        #[cfg(feature = "ble-capture")]
        if let Some(traffic) = &self.context.traffic
            && !traffic.stop(_client).await
        {
            return Err(ApiError::new(
                ErrorCode::NotAcquired,
                "Another client is capturing this traffic",
                "Stop it there.",
            ));
        }
        Ok(())
    }

    /// Ends a subscription of the caller, once everything is recorded.
    async fn unsubscribe(
        &self,
        address: String,
        characteristic: u16,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<(), ApiError> {
        let client = sender(&header)?.as_str();
        let name = self
            .radio()?
            .unsubscribe(client, &address, characteristic)?;
        self.context.captures.stop(&name).await;
        Ok(())
    }
}
