// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: GPL-3.0-or-later

//! An error, always shown in the same way.

use gtk::{glib, prelude::*, subclass::prelude::*};
use interpres_client::ApiError;

use crate::text::{self, fill, gettext};

mod imp {
    use super::*;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/eco/interpres/Glossa/error_view.ui")]
    pub struct ErrorView {
        #[template_child]
        pub title: TemplateChild<gtk::Label>,
        #[template_child]
        pub bus: TemplateChild<gtk::Label>,
        #[template_child]
        pub action: TemplateChild<gtk::Label>,
        #[template_child]
        pub expander: TemplateChild<gtk::Expander>,
        #[template_child]
        pub details: TemplateChild<gtk::Label>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ErrorView {
        const NAME: &'static str = "GlossaErrorView";
        type Type = super::ErrorView;
        type ParentType = gtk::Box;

        fn class_init(class: &mut Self::Class) {
            class.bind_template();
        }

        fn instance_init(object: &glib::subclass::InitializingObject<Self>) {
            object.init_template();
        }
    }

    impl ObjectImpl for ErrorView {}
    impl WidgetImpl for ErrorView {}
    impl BoxImpl for ErrorView {}
}

glib::wrapper! {
    pub struct ErrorView(ObjectSubclass<imp::ErrorView>)
        @extends gtk::Box, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Orientable;
}

impl Default for ErrorView {
    fn default() -> Self {
        glib::Object::new()
    }
}

impl ErrorView {
    /// Shows what failed, where and what to do.
    pub fn show_error(&self, error: &ApiError) {
        let own = self.imp();
        let (title, action) = text::error(error.code);
        own.title.set_label(&title);
        own.bus.set_visible(error.bus.is_some());
        let bus = error.bus.as_deref().unwrap_or_default();
        own.bus
            .set_label(&fill(&gettext("Bus: {bus}"), &[("bus", bus)]));
        own.action.set_label(&action);
        // They stay in English, so that they can be searched for and reported.
        let mut details = format!(
            "{}\n{}\n{}",
            error.code.as_str(),
            error.message,
            error.action
        );
        if let Some(errno) = error.errno {
            details += &format!("\nerrno {errno}");
        }
        own.details.set_label(&details);
        own.expander.set_expanded(false);
        self.set_visible(true);
        // The bus too, because there can be several.
        let place = if error.bus.is_some() {
            format!("{} ", own.bus.label())
        } else {
            String::new()
        };
        crate::widgets::announce(
            self,
            &format!("{title}. {place}{action}"),
            gtk::AccessibleAnnouncementPriority::High,
        );
    }

    /// Shows the error of a result, or hides the previous one.
    pub fn report<T>(&self, result: Result<T, ApiError>) -> Option<T> {
        match result {
            Ok(value) => {
                self.set_visible(false);
                Some(value)
            }
            Err(error) => {
                self.show_error(&error);
                None
            }
        }
    }
}
