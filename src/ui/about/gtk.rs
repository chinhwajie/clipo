use adw::{gtk, prelude::*};
use gpui::App;

use crate::{
    core::updates::{CURRENT_VERSION, RELEASES_URL},
    ui::{
        gtk::{
            application_icon,
            window::{self, toolbar},
        },
        updates::gtk::update_controls,
        window::WindowId,
    },
};

pub(in crate::ui) fn show(cx: &mut App) {
    let window = window::create(cx, WindowId::About, 362, 208);
    window.set_resizable(false);
    let body = gtk::Box::new(gtk::Orientation::Vertical, 8);
    body.set_margin_top(12);
    body.set_margin_bottom(12);
    body.set_margin_start(12);
    body.set_margin_end(12);
    body.set_valign(gtk::Align::Center);

    let identity = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    identity.set_halign(gtk::Align::Center);
    identity.append(&application_icon(48));
    let labels = gtk::Box::new(gtk::Orientation::Vertical, 2);
    labels.set_valign(gtk::Align::Center);
    let title = gtk::Label::builder().label("Clipo").xalign(0.).build();
    title.add_css_class("title-3");
    labels.append(&title);
    let version = gtk::Label::builder()
        .label(format!("Version {CURRENT_VERSION}"))
        .xalign(0.)
        .build();
    version.add_css_class("dim-label");
    labels.append(&version);
    identity.append(&labels);
    body.append(&identity);
    let releases = gtk::LinkButton::with_label(RELEASES_URL, "GitHub Releases");
    body.append(&update_controls(cx, Some(&releases)));
    toolbar(&window, &adw::HeaderBar::new(), &body);
    window.present();
}
