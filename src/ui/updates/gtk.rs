use adw::{glib, gtk, prelude::*};
use gpui::App;

use super::{self as updates, UpdateStatus};

pub(in crate::ui) fn update_controls(cx: &mut App, link: Option<&gtk::LinkButton>) -> gtk::Box {
    let controls = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let status = gtk::Label::new(None);
    status.set_wrap(true);
    controls.append(&status);
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    buttons.set_halign(gtk::Align::Center);
    let check = gtk::Button::with_label("Check for Updates");
    let action = gtk::Button::new();
    action.add_css_class("suggested-action");
    buttons.append(&check);
    buttons.append(&action);
    if let Some(link) = link {
        buttons.append(link);
    }
    controls.append(&buttons);

    let app = cx.to_async();
    check.connect_clicked(move |_| app.update(updates::check));
    let app = cx.to_async();
    action.connect_clicked(move |_| {
        app.update(|cx| {
            if let Some((_, apply)) = cx.global::<UpdateStatus>().action() {
                apply(cx);
            }
        })
    });
    let update = |status: &gtk::Label,
                  check: &gtk::Button,
                  action: &gtk::Button,
                  link: Option<&gtk::LinkButton>,
                  cx: &App| {
        let state = cx.global::<UpdateStatus>();
        status.set_label(&state.description());
        check.set_sensitive(state.can_check());
        let label = state.action().map(|(label, _)| label);
        action.set_visible(label.is_some());
        action.set_label(label.unwrap_or_default());
        if let Some(link) = link {
            let compact = label.is_some();
            check.set_label(if compact {
                "Check"
            } else {
                "Check for Updates"
            });
            link.set_label(if compact {
                "Releases"
            } else {
                "GitHub Releases"
            });
        }
    };
    update(&status, &check, &action, link, cx);
    let refs = (status.downgrade(), check.downgrade(), action.downgrade());
    let link = link.map(gtk::LinkButton::downgrade);
    let subscription = cx.observe_global::<UpdateStatus>(move |cx| {
        if let (Some(status), Some(check), Some(action)) =
            (refs.0.upgrade(), refs.1.upgrade(), refs.2.upgrade())
        {
            let link = link.as_ref().and_then(glib::WeakRef::upgrade);
            update(&status, &check, &action, link.as_ref(), cx);
        }
    });
    controls.connect_destroy(move |_| {
        let _ = &subscription;
    });
    controls
}
