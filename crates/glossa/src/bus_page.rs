// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The page of an open bus: its state, the voltage of its circuit and what its
//! protocol offers.

use std::{
    any::Any,
    cell::{OnceCell, RefCell},
    rc::Rc,
    sync::OnceLock,
};

use adw::{prelude::*, subclass::prelude::*};
use gtk::glib::{self, subclass::Signal};
use interpres_client::{ApiError, ErrorCode, RS232_MV, RS485_MV};

use crate::{
    adc, can,
    daemon::{Daemon, State},
    error_view::ErrorView,
    gpio, i2c, infrared,
    lease::Lease,
    logic, lora, modbus, onewire, pwm, sensors, spectrum, spi,
    text::{self, Protocol, fill, gettext},
    uart,
};

mod imp {
    use super::*;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/eco/interpres/Glossa/bus_page.ui")]
    pub struct BusPage {
        #[template_child]
        pub heading: TemplateChild<adw::WindowTitle>,
        #[template_child]
        pub banner: TemplateChild<adw::Banner>,
        #[template_child]
        pub layouts: TemplateChild<adw::MultiLayoutView>,
        #[template_child]
        pub sheet: TemplateChild<adw::BottomSheet>,
        #[template_child]
        pub side: TemplateChild<adw::OverlaySplitView>,
        #[template_child]
        pub summary: TemplateChild<gtk::Label>,
        #[template_child]
        pub settings: TemplateChild<gtk::Box>,
        #[template_child]
        pub reason: TemplateChild<gtk::Label>,
        #[template_child]
        pub circuit: TemplateChild<adw::PreferencesGroup>,
        #[template_child]
        pub voltage: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub declare: TemplateChild<gtk::Button>,
        #[template_child]
        pub error: TemplateChild<ErrorView>,
        #[template_child]
        pub body: TemplateChild<adw::Bin>,
        pub lease: OnceCell<Rc<Lease>>,
        pub protocol: OnceCell<Protocol>,
        /// The settings of the protocol, which can be locked.
        pub options: RefCell<Vec<gtk::Widget>>,
        /// The settings of the protocol in a few words.
        pub chosen: RefCell<String>,
        /// What the protocol needs while the page exists.
        pub kept: RefCell<Vec<Rc<dyn Any>>>,
        /// Lines that this page made outputs.
        pub outputs: RefCell<Vec<u32>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for BusPage {
        const NAME: &'static str = "GlossaBusPage";
        type Type = super::BusPage;
        type ParentType = adw::NavigationPage;

        fn class_init(class: &mut Self::Class) {
            ErrorView::ensure_type();
            class.bind_template();
        }

        fn instance_init(object: &glib::subclass::InitializingObject<Self>) {
            object.init_template();
        }
    }

    impl ObjectImpl for BusPage {
        fn signals() -> &'static [Signal] {
            static SIGNALS: OnceLock<Vec<Signal>> = OnceLock::new();
            SIGNALS.get_or_init(|| {
                let signal = |name| Signal::builder(name).build();
                vec![signal("outputs-changed"), signal("released")]
            })
        }
    }
    impl WidgetImpl for BusPage {}
    impl NavigationPageImpl for BusPage {}
}

glib::wrapper! {
    pub struct BusPage(ObjectSubclass<imp::BusPage>)
        @extends adw::NavigationPage, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl BusPage {
    #[must_use]
    pub fn new(daemon: &Daemon, bus: &str, protocol: Protocol) -> Self {
        let page: Self = glib::Object::new();
        let own = page.imp();
        page.set_title(&protocol.name());
        own.heading.set_title(&protocol.name());
        own.heading.set_subtitle(bus);
        // The others are only read. An analyzer only listens, but a high voltage
        // destroys it.
        let writes = matches!(
            protocol,
            Protocol::I2c
                | Protocol::Gpio
                | Protocol::Uart
                | Protocol::Modbus
                | Protocol::Spi
                | Protocol::Logic
                | Protocol::OneWire
                | Protocol::Pwm
        );
        own.circuit.set_visible(writes);
        own.lease
            .set(Rc::new(Lease::new(daemon, bus)))
            .unwrap_or_else(|_| unreachable!("the page is new"));
        own.protocol.set(protocol).expect("the page is new");
        own.declare.connect_clicked(glib::clone!(
            #[weak]
            page,
            move |_| {
                glib::spawn_future_local(async move {
                    let result = page.declare_voltage().await;
                    page.report(result);
                });
            }
        ));
        // It would open by itself when the window becomes narrow again.
        own.layouts.connect_layout_name_notify(glib::clone!(
            #[weak(rename_to = sheet)]
            own.sheet,
            move |_| sheet.set_open(false)
        ));
        daemon.follow(&page, Self::update);
        let body = match protocol {
            Protocol::I2c => i2c::view(&page),
            Protocol::Gpio => gpio::view(&page),
            Protocol::Adc => adc::view(&page),
            Protocol::Can => can::view(&page),
            Protocol::Modbus => modbus::view(&page),
            Protocol::Uart => uart::view(&page),
            Protocol::Spi => spi::view(&page),
            Protocol::Logic => logic::view(&page),
            Protocol::OneWire => onewire::view(&page),
            Protocol::Pwm => pwm::view(&page),
            Protocol::Infrared => infrared::view(&page),
            Protocol::Radio => spectrum::view(&page),
            Protocol::Sensors => sensors::view(&page),
            Protocol::Lora => lora::view(&page),
        };
        own.body.set_child(Some(&body));
        let any = writes || !own.options.borrow().is_empty();
        own.sheet.set_reveal_bottom_bar(any);
        own.sheet.set_can_open(any);
        own.side.set_show_sidebar(any);
        page
    }

    /// Adds settings of the protocol to the common place.
    pub fn add_settings(&self, group: &impl IsA<gtk::Widget>) {
        self.imp().settings.append(group);
        self.imp().options.borrow_mut().push(group.clone().upcast());
    }

    /// Says in a few words what is chosen in those settings.
    pub fn summarize(&self, chosen: &str) {
        self.imp().chosen.replace(chosen.to_owned());
        self.show_summary();
    }

    /// Leaves the settings of the protocol visible but off, with the reason, or on
    /// again without one. The voltage can always be declared.
    pub fn lock_settings(&self, reason: Option<&str>) {
        let own = self.imp();
        for group in own.options.borrow().iter() {
            group.set_sensitive(reason.is_none());
        }
        own.reason.set_visible(reason.is_some());
        own.reason.set_label(reason.unwrap_or_default());
    }

    /// Opens the settings where they are not always visible.
    pub fn open_settings(&self) {
        self.imp().sheet.set_open(true);
    }

    fn show_summary(&self) {
        let own = self.imp();
        let mut parts = Vec::new();
        if own.circuit.is_visible() {
            parts.push(own.voltage.title().to_string());
        }
        parts.extend(Some(own.chosen.borrow().clone()).filter(|text| !text.is_empty()));
        own.summary.set_label(&parts.join(" · "));
    }

    #[must_use]
    pub fn lease(&self) -> &Rc<Lease> {
        self.imp().lease.get().expect("new sets it")
    }

    /// Keeps something until the page is closed.
    pub fn keep(&self, value: Rc<dyn Any>) {
        self.imp().kept.borrow_mut().push(value);
    }

    /// Lines that are outputs because of this page.
    #[must_use]
    pub fn outputs(&self) -> Vec<u32> {
        self.imp().outputs.borrow().clone()
    }

    pub fn set_outputs(&self, outputs: Vec<u32>) {
        if *self.imp().outputs.borrow() != outputs {
            self.imp().outputs.replace(outputs);
        }
        self.emit_by_name::<()>("outputs-changed", &[]);
    }

    /// Gives the bus back, which turns every output into an input.
    ///
    /// # Errors
    ///
    /// Fails if one of them could not, so it may still be active.
    pub async fn release(&self) -> Result<(), ApiError> {
        let done = self.lease().release().await;
        self.show_voltage();
        self.emit_by_name::<()>("released", &[]);
        self.report(done.clone());
        done
    }

    /// Runs `action` after the outputs change.
    pub fn connect_outputs_changed(&self, action: impl Fn(&Self) + 'static) {
        self.connect_closure(
            "outputs-changed",
            false,
            glib::closure_local!(move |page: &Self| action(page)),
        );
    }

    /// Runs `action` after the bus was given back.
    pub fn connect_released(&self, action: impl Fn(&Self) + 'static) {
        self.connect_closure(
            "released",
            false,
            glib::closure_local!(move |page: &Self| action(page)),
        );
    }

    /// Whether the bus can be used now.
    #[must_use]
    pub fn is_ready(&self) -> bool {
        let state = self.lease().daemon().state();
        let equipment = state.equipment();
        equipment.is_some_and(|e| e.bridge_of(self.lease().bus()).is_some())
    }

    /// Shows the error of a result, or hides the previous one.
    pub fn report<T>(&self, result: Result<T, ApiError>) -> Option<T> {
        // The bridge may have been away for less than an update.
        if let Err(error) = &result
            && [ErrorCode::NotAcquired, ErrorCode::Disconnected].contains(&error.code)
        {
            self.lease().forget();
            self.show_voltage();
        }
        self.imp().error.report(result)
    }

    /// Asks for the voltage if nobody declared it. Without an answer, it returns
    /// false.
    ///
    /// # Errors
    ///
    /// Fails if the bus cannot be taken.
    pub async fn ensure_voltage(&self) -> Result<bool, ApiError> {
        if self.lease().voltage().is_none() {
            self.declare_voltage().await?;
        }
        Ok(self.lease().voltage().is_some())
    }

    fn protocol(&self) -> Protocol {
        *self.imp().protocol.get().expect("new sets it")
    }

    fn update(&self, state: &State) {
        let own = self.imp();
        let problem = match state {
            State::Connecting | State::Unavailable(_) => Some(gettext(
                "There is no connection with Interpres. Trying again…",
            )),
            State::Connected(equipment) if equipment.bridge_of(self.lease().bus()).is_none() => {
                self.lease().forget();
                Some(gettext("The bridge is not connected."))
            }
            State::Connected(_) => None,
        };
        own.banner.set_revealed(problem.is_some());
        if let Some(problem) = problem {
            own.banner.set_title(&problem);
        }
        self.show_voltage();
    }

    fn show_voltage(&self) {
        let known = text::voltage(self.lease().voltage().as_ref());
        let label = fill(&gettext("Voltage: {voltage}"), &[("voltage", &known)]);
        self.imp().voltage.set_title(&label);
        self.show_summary();
    }

    /// Asks for the voltage of the circuit and declares it.
    async fn declare_voltage(&self) -> Result<(), ApiError> {
        let dialog = adw::AlertDialog::builder()
            .heading(gettext("Voltage of the circuit"))
            .body(gettext(
                "Measure it before you choose. A wrong voltage can destroy the device or the \
                 bridge. Choosing it here does not change the voltage of the bridge.",
            ))
            .close_response("cancel")
            .build();
        dialog.add_response("cancel", &gettext("Cancel"));
        let levels: &[u32] = match self.protocol() {
            Protocol::Modbus => &[RS485_MV, RS232_MV],
            Protocol::Uart => &[3300, 5000, RS232_MV, RS485_MV],
            _ => &[3300, 5000],
        };
        for level in levels {
            dialog.add_response(&level.to_string(), &text::level(*level));
        }
        // It is only offered first: nothing is declared until somebody confirms it.
        let usual = crate::preferences::Preferences::default().usual_voltage();
        if let Some(usual) = usual.filter(|usual| levels.contains(usual)) {
            let usual = usual.to_string();
            dialog.set_default_response(Some(&usual));
            dialog.set_response_appearance(&usual, adw::ResponseAppearance::Suggested);
        }
        crate::widgets::wrap_answers(&dialog);
        let answer = dialog.choose_future(Some(self)).await;
        let Ok(millivolts) = answer.parse() else {
            return Ok(());
        };
        let result = self.lease().declare(millivolts).await;
        self.show_voltage();
        result.map(|_| ())
    }
}
