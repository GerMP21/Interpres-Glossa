// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `eco.interpres.Pwm` interface.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

use interpres_client::{ApiError, PwmChannel, PwmSignal};
use serde_json::json;
use zbus::{Connection, interface, message::Header};

use super::{Context, Device};
use crate::{
    authorization::WritePermit,
    bridges::{Protocol, PwmFacts},
    failures,
    pwm::{self, Adapter, LIMIT, Waveform},
    sessions::format::Request,
};

pub struct Pwm {
    pub context: Context,
    pub bus: String,
}

type Opened = (Device<Box<dyn Adapter>>, &'static PwmFacts, Request);

impl Pwm {
    fn device(&self, header: &Header<'_>, operation: &str) -> Result<Opened, ApiError> {
        let open = self.context.adapters.pwm.clone();
        let device = self
            .context
            .device(&self.bus, header, Protocol::Pwm, move |node| open(node))?;
        let facts =
            pwm::facts(device.bridge).map_err(|reason| failures::unsupported(&self.bus, reason))?;
        let request = Request {
            operation: operation.into(),
            ..device.request.clone()
        };
        Ok((device, facts, request))
    }

    /// What the bridge would make. Everything that can be refused is refused here.
    async fn rounded(
        &self,
        header: &Header<'_>,
        channel: u32,
        wanted: Waveform,
    ) -> Result<PwmSignal, ApiError> {
        let (device, facts, mut request) = self.device(header, "pwm.round")?;
        pwm::check(facts, channel, wanted)
            .map_err(|reason| failures::unsupported(&self.bus, reason))?;
        request.parameters = parameters(channel, wanted);
        let round =
            move |own: &mut Box<dyn Adapter>| pwm::round(&mut **own, facts, channel, wanted);
        self.context
            .operator
            .read(&device.worker, device.bridge, LIMIT, request, round)
            .await
    }

    async fn turn_off(&self, header: &Header<'_>, channel: u32) -> Result<(), ApiError> {
        let (device, _, mut request) = self.device(header, "pwm.release")?;
        request.parameters = json!({ "channel": channel });
        let release = move |own: &mut Box<dyn Adapter>| {
            let on = own.kept().contains(&channel);
            own.release(channel)?;
            Ok(pwm::Released(on.then_some(channel).into_iter().collect()))
        };
        self.context
            .operator
            .make_safe(&device.worker, device.bridge, LIMIT, request, release)
            .await
            .map(|_| ())
    }
}

fn parameters(channel: u32, wanted: Waveform) -> serde_json::Value {
    json!({
        "channel": channel,
        "period_ns": wanted.period_ns,
        "pulse_ns": wanted.pulse_ns,
    })
}

#[interface(name = "eco.interpres.Pwm")]
impl Pwm {
    /// Describes the channels of a bus that the caller acquired, and the signals of the
    /// caller. The values are the ones that the driver announces. Nobody measured them.
    async fn describe(
        &self,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<Vec<PwmChannel>, ApiError> {
        let (device, facts, request) = self.device(&header, "pwm.describe")?;
        let describe = move |own: &mut Box<dyn Adapter>| pwm::describe(&mut **own, facts);
        self.context
            .operator
            .read(&device.worker, device.bridge, LIMIT, request, describe)
            .await
            .map(|channels| channels.0)
    }

    /// The signal that the bridge would make if this one is asked, in nanoseconds. Its pin
    /// does not change. Show it to the user before `Set`, with what happens if the
    /// computer sleeps.
    async fn round(
        &self,
        channel: u32,
        period_ns: u64,
        pulse_ns: u64,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<PwmSignal, ApiError> {
        let wanted = Waveform {
            period_ns,
            pulse_ns,
        };
        self.rounded(&header, channel, wanted).await
    }

    /// Starts or changes a signal, until the caller releases the channel or the bus, or
    /// leaves. The caller must have declared the voltage. It goes on while the computer
    /// sleeps. Returns the signal that the driver announces.
    async fn set(
        &self,
        channel: u32,
        period_ns: u64,
        pulse_ns: u64,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<PwmSignal, ApiError> {
        let wanted = Waveform {
            period_ns,
            pulse_ns,
        };
        let shown = self.rounded(&header, channel, wanted).await?;
        let bus = self.bus.as_str();
        let (device, facts, mut request) = self.device(&header, "pwm.set")?;
        request.parameters = parameters(channel, wanted);
        request.parameters["real_period_ns"] = shown.period_ns.into();
        request.parameters["real_pulse_ns"] = shown.pulse_ns.into();
        let permit = self.context.permit(connection, &header, bus).await?;
        let sent = Arc::new(AtomicBool::new(false));
        let started = Arc::clone(&sent);
        let set = move |own: &mut Box<dyn Adapter>, permit: &WritePermit| {
            started.store(true, Ordering::Release);
            let time = Instant::now();
            let result = pwm::set(&mut **own, facts, wanted, &shown, permit);
            if time.elapsed() >= LIMIT {
                // Nobody waits any more, so nobody would know that it is on.
                own.release(channel)?;
            }
            result
        };
        let result = self
            .context
            .operator
            .write(permit, &device.worker, device.bridge, LIMIT, request, set)
            .await;
        // Leaving a doubtful output is worse than stopping it.
        if result.is_err()
            && sent.load(Ordering::Acquire)
            && let Err(error) = self.turn_off(&header, channel).await
        {
            eprintln!("interpres: channel {channel} of {bus} may still be on: {error}");
        }
        result
    }

    /// Stops a signal of the caller. Its pin is an input again.
    async fn release(
        &self,
        channel: u32,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<(), ApiError> {
        self.turn_off(&header, channel).await
    }
}
