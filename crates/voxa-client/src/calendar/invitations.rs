use super::*;
use crate::{app::VoxaApp, ui::Action, updater::ShowFill};

/// Edits a copy so Cancel and Android's Back button leave the draft intact.
#[derive(Default)]
pub struct InvitePicker {
    existing: Option<EventId>,
    picked: Vec<String>,
    search: String,
    requested: bool,
}

impl InvitePicker {
    pub(super) fn existing(id: EventId) -> Self {
        Self { existing: Some(id), ..Default::default() }
    }

    pub(super) fn draft(invitees: &[String]) -> Self {
        Self { picked: invitees.to_vec(), ..Default::default() }
    }
}

pub(super) fn pick(s: &mut Session, ctx: &egui::Context, ch: ChannelId) {
    let (online, offline) = crate::ui::messages_people(s);
    let cal = if ch == SERVER_CALENDAR { &mut s.server_cal_ui } else { &mut s.cal_ui };
    let Some(mut picker) = cal.picker.take() else { return };
    if !picker.requested {
        s.conn.send(C2S::GetPeople);
        picker.requested = true;
    }
    let id = picker.existing.or_else(|| cal.form.as_ref().map(|f| f.id)).unwrap_or_default();
    let event = s.calendars.get(&ch).and_then(|data| data.events.iter().find(|e| e.id == id));
    if id != 0 && event.is_none_or(|e| e.ends_at() <= now()) {
        return;
    }
    let eligible = |uid: &String| !s.blocks.contains(uid) && !event.is_some_and(|e| my_answer(e, uid).is_some());
    picker.picked.retain(eligible);
    let mut open = true;
    let (mut done, mut cancel) = (false, false);
    egui::Window::new(t!("Invite people"))
        .id(egui::Id::unique(("event_people", ch, id)))
        .open(&mut open)
        .collapsible(false)
        .default_width(410.0)
        .show_centered(ctx, |ui| {
            let title = cal.form.as_ref().map(|f| &f.title).or_else(|| event.map(|e| &e.title));
            if let Some(title) = title.filter(|t| !t.trim().is_empty()) {
                ui.label(RichText::new(title).strong());
            }
            ui.weak(t!("Messages are delivered when they come online"));
            ui.add_space(4.0);
            ui.add(egui::TextEdit::singleline(&mut picker.search).hint_text(t!("🔍 Search people")).desired_width(f32::INFINITY));
            ui.label(tf!("Pick the people ({} picked, at most {}):", picker.picked.len(), MAX_EVENT_INVITEES));
            let q = picker.search.trim().to_lowercase();
            let rows = online.iter().map(|(u, n, _)| (u, n, true)).chain(offline.iter().map(|(u, n, _)| (u, n, false)));
            egui::ScrollArea::vertical().max_height((ctx.content_rect().height() * 0.4).min(340.0)).auto_shrink([false, true]).show(ui, |ui| {
                let mut any = false;
                for (uid, name, connected) in rows {
                    if !eligible(uid) || !name.to_lowercase().contains(&q) {
                        continue;
                    }
                    any = true;
                    let mut checked = picker.picked.contains(uid);
                    let enabled = checked || picker.picked.len() < MAX_EVENT_INVITEES;
                    let state = if connected { t!("Online") } else { t!("Offline") };
                    ui.push_id(uid, |ui| {
                        let label = format!("{name}  ·  {state}");
                        if ui.add_enabled(enabled, egui::Checkbox::new(&mut checked, label)).changed() {
                            if checked {
                                picker.picked.push(uid.clone());
                            } else {
                                picker.picked.retain(|u| u != uid);
                            }
                        }
                    });
                }
                if !any {
                    ui.weak(t!("No matches"));
                }
            });
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                let draft = picker.existing.is_none();
                let label = if draft { t!("Done") } else { t!("Send") };
                let submit = egui::Button::new(RichText::new(label).color(Color32::WHITE)).fill(accent());
                done = ui.add_enabled(draft || !picker.picked.is_empty(), submit).clicked();
                cancel = ui.button(t!("Cancel")).clicked();
            });
        });
    if done {
        if let Some(id) = picker.existing {
            s.conn.send(C2S::InviteToEvent { channel: ch, id, invitees: picker.picked });
        } else if let Some(form) = &mut cal.form {
            form.invitees = picker.picked;
        }
    } else if open && !cancel {
        cal.picker = Some(picker);
    }
}

/// One message window for all the invitations that arrived while away. A
/// notification never joins a channel or answers an event on the user's behalf.
pub fn invitations_window(app: &mut VoxaApp, ctx: &egui::Context) {
    let Some(s) = &mut app.sess else { return };
    let mut open = true;
    let (mut view, mut join, mut dismiss) = (None, None, None);
    let mut later = false;
    egui::Window::new(format!("📨 {}", t!("Event invitations")))
        .id(egui::Id::unique("event_invitations"))
        .open(&mut open)
        .collapsible(false)
        .default_width(420.0)
        .show_centered(ctx, |ui| {
            egui::ScrollArea::vertical().max_height(ctx.content_rect().height() * 0.6).auto_shrink([false, true]).show(ui, |ui| {
                for i in &s.invitations {
                    let (ch, id) = (i.channel, i.id);
                    let server = ch == SERVER_CALENDAR;
                    let here = server || s.my_channel() == ch;
                    let channel = s.channels.get(&ch);
                    if !server && channel.is_none() {
                        continue;
                    }
                    let event = s.calendars.get(&ch).filter(|_| here).and_then(|cal| cal.events.iter().find(|e| e.id == id));
                    Frame::new().fill(theme().card).corner_radius(8).inner_margin(Margin::same(10)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(tf!("{} invited you to an event", i.from_name));
                        if let Some(e) = event {
                            ui.label(RichText::new(&e.title).strong().size(17.0));
                            ui.label(format!("{} · {}", when(e.start), duration_text(e.duration_min)));
                        }
                        ui.weak(channel.map(|c| c.name.as_str()).unwrap_or_else(|| t!("📆 Server calendar")));
                        if !here {
                            ui.label(t!("Join the channel to see its calendar"));
                        } else if event.is_some_and(|e| e.ends_at() <= now()) {
                            ui.label(t!("This event is over."));
                        }
                        ui.horizontal_wrapped(|ui| {
                            if !here {
                                if ui.button(t!("➡ Join")).clicked() {
                                    join = Some(ch);
                                }
                            } else if let Some(e) = event.filter(|e| e.ends_at() > now()) {
                                if ui.add(egui::Button::new(RichText::new(t!("Open event")).color(Color32::WHITE)).fill(accent())).clicked() {
                                    view = Some((ch, id, e.calendar));
                                    dismiss = Some((ch, id));
                                }
                            } else if event.is_none() {
                                ui.spinner();
                            }
                            if ui.button(t!("Dismiss")).clicked() {
                                dismiss = Some((ch, id));
                            }
                        });
                    });
                    ui.add_space(6.0);
                }
            });
            later = ui.button(t!("Close")).clicked();
        });
    if let Some((ch, id)) = dismiss {
        s.conn.send(C2S::DismissEventInvite { channel: ch, id });
        s.invitations.retain(|i| (i.channel, i.id) != (ch, id));
    }
    if let Some(ch) = join {
        // Same join path as the channel list, including password and permission checks.
        app.actions.push(Action::Join(ch));
    }
    if let Some((ch, id, calendar)) = view {
        let server = ch == SERVER_CALENDAR;
        let cal = if server { &mut s.server_cal_ui } else { &mut s.cal_ui };
        cal.sel = calendar;
        cal.month_view = false;
        cal.open_event = Some(id);
        s.calendar_open = !server;
        s.server_calendar_open = server;
        app.home = false;
        app.mobile_drawer = crate::ui::Drawer::None;
        app.fullscreen_stream = None;
        app.player.full = false;
    }
    app.dlg.invitations = open && !later && view.is_none() && !s.invitations.is_empty();
}
