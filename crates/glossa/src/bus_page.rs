// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: GPL-3.0-or-later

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
use interpres_api::{ApiError, ErrorCode, RS232_MV, RS485_MV};

use crate::{
    adc, can,
    daemon::{Daemon, State},
    error_view::ErrorView,
    gpio, i2c,
    lease::Lease,
    modbus,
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
        pub voltage_bar: TemplateChild<gtk::Box>,
        #[template_child]
        pub voltage: TemplateChild<gtk::Label>,
        #[template_child]
        pub declare: TemplateChild<gtk::Button>,
        #[template_child]
        pub error: TemplateChild<ErrorView>,
        #[template_child]
        pub body: TemplateChild<adw::Bin>,
        pub lease: OnceCell<Rc<Lease>>,
        pub protocol: OnceCell<Protocol>,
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
        // The others are only read.
        let writes = matches!(
            protocol,
            Protocol::I2c | Protocol::Gpio | Protocol::Uart | Protocol::Modbus
        );
        own.voltage_bar.set_visible(writes);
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
        daemon.follow(&page, Self::update);
        let body = match protocol {
            Protocol::I2c => Some(i2c::view(&page)),
            Protocol::Gpio => Some(gpio::view(&page)),
            Protocol::Adc => Some(adc::view(&page)),
            Protocol::Can => Some(can::view(&page)),
            Protocol::Modbus => Some(modbus::view(&page)),
            Protocol::Uart => Some(uart::view(&page)),
            _ => None,
        };
        own.body.set_child(body.as_ref());
        page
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
        self.imp().voltage.set_label(&label);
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
