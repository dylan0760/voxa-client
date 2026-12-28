use super::*;
use crate::{app::VoxaApp, updater::ShowFill};

/// Picking people to invite, to an event or a poll. Edits a copy so Cancel and Android's
/// Back button leave the draft intact.
#[derive(Default)]
pub struct PeoplePicker {
    pub picked: Vec<String>,
    search: String,
    requested: bool,
}

impl PeoplePicker {
    pub fn new(picked: &[String]) -> Self {
        Self { picked: picked.to_vec(), ..Default::default() }
    }

    /// Shows it as a window of its own until someone is done with it: then whether to use
    /// what was picked. `draft`: nothing is sent yet, so picking nobody is fine too.
    pub fn show(&mut self, s: &Session, ctx: &egui::Context, salt: &str, about: Option<&str>, draft: bool, eligible: impl Fn(&str) -> bool) -> Option<bool> {
        let (online, offline) = crate::ui::messages_people(s);
        if !self.requested {
            s.conn.send(C2S::GetPeople);
            self.requested = true;
        }
        let eligible = |uid: &String| !s.blocks.contains(uid) && eligible(uid);
        self.picked.retain(eligible);
        let mut open = true;
        let (mut done, mut cancel) = (false, false);
        egui::Window::new(t!("Invite people"))
            .id(egui::Id::unique(("invite_people", salt)))
            .open(&mut open)
            .collapsible(false)
            .default_width(410.0)
            .show_centered(ctx, |ui| {
                if let Some(title) = about.filter(|t| !t.trim().is_empty()) {
                    ui.label(RichText::new(title).strong());
                }
                ui.weak(t!("Messages are delivered when they come online"));
                ui.add_space(4.0);
                ui.add(egui::TextEdit::singleline(&mut self.search).hint_text(t!("🔍 Search people")).desired_width(f32::INFINITY));
                ui.label(tf!("Pick the people ({} picked, at most {}):", self.picked.len(), MAX_EVENT_INVITEES));
                let q = self.search.trim().to_lowercase();
                let rows = online.iter().map(|(u, n, _)| (u, n, true)).chain(offline.iter().map(|(u, n, _)| (u, n, false)));
                egui::ScrollArea::vertical().max_height((ctx.content_rect().height() * 0.4).min(340.0)).auto_shrink([false, true]).show(ui, |ui| {
                    let mut any = false;
                    for (uid, name, connected) in rows {
                        if !eligible(uid) || !name.to_lowercase().contains(&q) {
                            continue;
                        }
                        any = true;
                        let mut checked = self.picked.contains(uid);
                        let enabled = checked || self.picked.len() < MAX_EVENT_INVITEES;
                        let state = if connected { t!("Online") } else { t!("Offline") };
                        ui.push_id(uid, |ui| {
                            let label = format!("{name}  ·  {state}");
                            if ui.add_enabled(enabled, egui::Checkbox::new(&mut checked, label)).changed() {
                                if checked {
                                    self.picked.push(uid.clone());
                                } else {
                                    self.picked.retain(|u| u != uid);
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
                    let label = if draft { t!("Done") } else { t!("Send") };
                    let submit = egui::Button::new(RichText::new(label).color(Color32::WHITE)).fill(accent());
                    done = ui.add_enabled(draft || !self.picked.is_empty(), submit).clicked();
                    cancel = ui.button(t!("Cancel")).clicked();
                });
            });
        if done {
            Some(true)
        } else {
            (!open || cancel).then_some(false)
        }
    }
}

/// The people picker of a calendar: for an event that exists, or the one being written.
#[derive(Default)]
pub struct InvitePicker {
    existing: Option<EventId>,
    people: PeoplePicker,
}

impl InvitePicker {
    pub(super) fn existing(id: EventId) -> Self {
        Self { existing: Some(id), ..Default::default() }
    }

    pub(super) fn draft(invitees: &[String]) -> Self {
        Self { existing: None, people: PeoplePicker::new(invitees) }
    }
}

pub(super) fn pick(s: &mut Session, ctx: &egui::Context, ch: ChannelId) {
    let server = ch == SERVER_CALENDAR;
    let Some(mut picker) = (if server { &mut s.server_cal_ui } else { &mut s.cal_ui }).picker.take() else { return };
    let form = (if server { &s.server_cal_ui } else { &s.cal_ui }).form.as_ref();
    let id = picker.existing.or(form.map(|f| f.id)).unwrap_or_default();
    let event = s.calendars.get(&ch).and_then(|data| data.events.iter().find(|e| e.id == id));
    if id != 0 && event.is_none_or(|e| e.ends_at() <= now()) {
        return;
    }
    let title = form.map(|f| f.title.as_str()).or(event.map(|e| e.title.as_str()));
    let done = picker.people.show(s, ctx, "event", title, picker.existing.is_none(), |uid| !event.is_some_and(|e| my_answer(e, uid).is_some()));
    let cal = if server { &mut s.server_cal_ui } else { &mut s.cal_ui };
    match done {
        None => cal.picker = Some(picker),
        Some(false) => {}
        Some(true) => {
            if let Some(id) = picker.existing {
                s.conn.send(C2S::InviteToEvent { channel: ch, id, invitees: picker.people.picked });
            } else if let Some(form) = &mut cal.form {
                form.invitees = picker.people.picked;
            }
        }
    }
}

/// What someone wants to do with an event invitation.
pub enum Answer {
    Open,
    Join,
    Dismiss,
}

/// An event invitation in the Inbox. Looking at it never joins a channel or answers an
/// event on the user's behalf.
pub fn invitation_card(s: &Session, ui: &mut Ui, i: &EventInvitation) -> Option<Answer> {
    let server = i.channel == SERVER_CALENDAR;
    let here = server || s.my_channel() == i.channel;
    let event = s.calendars.get(&i.channel).filter(|_| here).and_then(|cal| cal.events.iter().find(|e| e.id == i.id));
    let mut answer = None;
    ui.label(tf!("{} invited you to an event", i.from_name));
    if let Some(e) = event {
        ui.label(RichText::new(&e.title).strong().size(17.0));
        ui.label(format!("{} · {}", when(e.start), duration_text(e.duration_min)));
    }
    ui.weak(s.channels.get(&i.channel).map(|c| c.name.as_str()).unwrap_or_else(|| t!("📆 Server calendar")));
    if !here {
        ui.label(t!("Join the channel to see its calendar"));
    } else if event.is_some_and(|e| e.ends_at() <= now()) {
        ui.label(t!("This event is over."));
    }
    ui.horizontal_wrapped(|ui| {
        if !here {
            if ui.button(t!("➡ Join")).clicked() {
                answer = Some(Answer::Join);
            }
        } else if event.is_some_and(|e| e.ends_at() > now()) {
            if ui.add(egui::Button::new(RichText::new(t!("Open event")).color(Color32::WHITE)).fill(accent())).clicked() {
                answer = Some(Answer::Open);
            }
        } else if event.is_none() {
            ui.spinner();
        }
        if ui.button(t!("Dismiss")).clicked() {
            answer = Some(Answer::Dismiss);
        }
    });
    answer
}

/// Shows an event in its calendar (the server's, or the one of the channel I am in).
pub fn open_event(app: &mut VoxaApp, ch: ChannelId, id: EventId) {
    let Some(s) = &mut app.sess else { return };
    let Some(calendar) = s.calendars.get(&ch).and_then(|cal| cal.events.iter().find(|e| e.id == id)).map(|e| e.calendar) else { return };
    let server = ch == SERVER_CALENDAR;
    let cal = if server { &mut s.server_cal_ui } else { &mut s.cal_ui };
    cal.sel = calendar;
    cal.month_view = false;
    cal.open_event = Some(id);
    s.calendar_open = !server;
    s.server_calendar_open = server;
    app.show_main_view();
}
