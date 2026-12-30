// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `eco.interpres.Lora` interface. The board is only asked for its state, so it needs
//! no permission to write.

use interpres_client::{
    ApiError, ErrorCode, LoraBoard, LoraCapture, LoraRequest, LoraStarted, StreamKind,
};
use serde_json::{Value, json};
use zbus::{Connection, OwnedFd, interface, message::Header};

use super::{Context, lock, sender};
use crate::{
    failures, jobs,
    lora::{self, Asked, Chosen, Last, Listening, Recording},
    sessions::format::Request,
    uart,
};

pub struct Lora {
    context: Context,
    bus: String,
    enabled: bool,
    last: Last,
    chosen: Chosen,
}

impl Lora {
    pub fn new(context: Context, bus: String, enabled: bool) -> Self {
        Self {
            context,
            bus,
            enabled,
            last: Last::default(),
            chosen: Chosen::default(),
        }
    }

    fn owned(&self, header: &Header<'_>) -> Result<(), ApiError> {
        let bus = self.bus.as_str();
        if !self.enabled {
            let mut error = failures::unsupported(bus, "The LoRa sensors are disabled");
            error.action = "Set `lora_sensors = true` in `/etc/interpres/flags.toml` and restart \
                            the service."
                .into();
            return Err(error);
        }
        let client = sender(header)?.as_str();
        lock(&self.context.state).access.check_owner(bus, client)
    }

    /// Fails if something uses the port. A reception that just ended is waited for.
    async fn check_free(&self) -> Result<(), ApiError> {
        if jobs::lock(&self.last).is_some() {
            self.context.captures.stop(&self.bus).await;
        }
        if self.context.captures.is_active(&self.bus) {
            let message = "The port is already in use";
            let action = "Wait until it ends, or stop it.";
            return Err(ApiError::new(ErrorCode::Busy, message, action).on_bus(&self.bus));
        }
        Ok(())
    }

    fn record(&self, operation: &str, parameters: Value) -> Request {
        let bus = self.bus.as_str();
        Request {
            client: lock(&self.context.state).access.status(bus).client,
            bus: bus.into(),
            bridge: bus.split('/').next().unwrap_or_default().into(),
            operation: operation.into(),
            parameters,
            ..Request::default()
        }
    }

    /// Opens the port and asks the board for its state, once the intent is on the disk.
    async fn ask(
        &self,
        header: &Header<'_>,
        connection: &Connection,
        running: jobs::Running<()>,
    ) -> Result<Asked, ApiError> {
        let bus = self.bus.as_str();
        let device = super::uart::device(&self.context, bus, header)?;
        let permission = self.context.permit_board(connection, header, bus);
        let permit = permission.await?.permit();
        let settings = lora::SETTINGS;
        let parameters = json!({ "baud": settings.baud, "format": settings.format() });
        let request = self.record("lora.open", parameters);
        let reader = self.context.adapters.lora.clone();
        // The board has its own limit, and the port another one.
        let limit = reader.limit + uart::LIMIT;
        let operator = &self.context.operator;
        operator
            .write(
                permit,
                &device.worker,
                device.bridge,
                limit,
                request,
                move |port, permit| lora::ask(port, permit, &reader, &running),
            )
            .await
    }
}

#[interface(name = "eco.interpres.Lora")]
impl Lora {
    /// Asks the board in a port that the caller acquired for its state, and releases the
    /// port. This sends bytes through the port, but nothing by radio.
    async fn describe(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<LoraBoard, ApiError> {
        self.owned(&header)?;
        let running = self.context.receivers.start(&self.bus)?;
        self.check_free().await?;
        let asked = self.ask(&header, connection, running).await?;
        let board = asked.board.clone();
        // It waits for the program to end.
        let _ = tokio::task::spawn_blocking(move || drop(asked)).await;
        Ok(board)
    }

    /// Starts to receive what LoRa nodes measure, through the board in a port that the
    /// caller acquired. Returns the board and a socket with every message, which ends with
    /// the reception. Only the messages of the chosen nodes go to a file of the session.
    /// The board is only asked for its state.
    async fn receive(
        &self,
        request: LoraRequest,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<(LoraStarted, OwnedFd), ApiError> {
        let bus = self.bus.as_str();
        self.owned(&header)?;
        lora::check(&request).map_err(|error| failures::unsupported(bus, error))?;
        // Whoever takes the bus back waits for this.
        let running = self.context.receivers.start(bus)?;
        self.check_free().await?;
        let asked = self.ask(&header, connection, running).await?;
        // It could be released while the board answered.
        let _running = self.context.receivers.start(bus)?;
        self.owned(&header)?;
        *jobs::lock(&self.last) = None;
        *jobs::lock(&self.chosen) = request.saved.iter().cloned().collect();
        let board = asked.board.clone();
        let listening = Listening::new(asked, request.seconds, Chosen::clone(&self.chosen));
        let parameters = json!({ "seconds": request.seconds, "chosen": request.saved });
        let record = self.record("lora.sensors", parameters);
        let operator = &self.context.operator;
        let kind = ("sensores-lora", "jsonl");
        let file = operator.start_capture(record, kind, lora::space(&request));
        let file = file.await?;
        let started = LoraStarted {
            session: file.0.session.clone(),
            file: file.0.name.clone(),
            board,
        };
        let last = Last::clone(&self.last);
        let recording = Recording::new(operator.clone(), file, request, &listening, last);
        let captures = &self.context.captures;
        let socket = captures.start(bus, StreamKind::LoraSensors, listening, recording);
        let socket = socket.map_err(|error| super::not_started(bus, &error))?;
        Ok((started, socket.into()))
    }

    /// Starts or stops saving a node in the reception in progress of the caller.
    async fn choose(
        &self,
        node: &str,
        saved: bool,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<(), ApiError> {
        let bus = self.bus.as_str();
        self.owned(&header)?;
        let receiving = jobs::lock(&self.last).is_none();
        if !receiving || !self.context.captures.is_active(bus) {
            let mut error = failures::unsupported(bus, "No LoRa nodes are being received");
            error.action = "Start a reception first.".into();
            return Err(error);
        }
        let mut all: Vec<_> = jobs::lock(&self.chosen).iter().cloned().collect();
        if saved == all.iter().any(|own| own == node) {
            return Ok(());
        }
        if saved {
            all.push(node.into());
            let checked = lora::check_chosen(&all);
            checked.map_err(|error| failures::unsupported(bus, error))?;
        }
        // First, so that the session says why there is something of this node.
        let record = self.record("lora.choose", json!({ "node": node, "saved": saved }));
        self.context.operator.ask(record, async { Ok(()) }).await?;
        let mut chosen = jobs::lock(&self.chosen);
        if saved {
            chosen.insert(node.into());
        } else {
            chosen.remove(node);
        }
        Ok(())
    }

    /// How the last reception of a bus that the caller acquired ended.
    async fn get_result(
        &self,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<LoraCapture, ApiError> {
        self.owned(&header)?;
        let last = jobs::lock(&self.last).clone();
        if let Some(last) = last {
            return Ok(last);
        }
        self.check_free().await?;
        let message = "No LoRa nodes were received through this port yet";
        Err(failures::unsupported(&self.bus, message))
    }

    /// Ends the reception of a bus that the caller acquired, once it is recorded.
    async fn stop(&self, #[zbus(header)] header: Header<'_>) -> Result<(), ApiError> {
        self.owned(&header)?;
        self.context.receivers.stop(&self.bus).await;
        self.context.captures.stop(&self.bus).await;
        Ok(())
    }
}
