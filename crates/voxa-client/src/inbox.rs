//! The Inbox: what is waiting for me on this server. Messages I have not read yet (also
//! those sent while I was away), and invitations to events and polls. The button at the
//! bottom left counts them, and something new is announced next to it for a moment,
//! without covering what I am doing.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use egui::{Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, RichText, Sense, Stroke, Ui, UiBuilder, Vec2};
use voxa_proto::*;

use crate::app::{ChatLine, DmId, Session, VoxaApp};
use crate::calendar::Answer;
use crate::i18n::{t, tf};
use crate::polls::Key;
use crate::ui::{accent, chat_font, icon_button, is_mobile, safe_rect, theme, Action, RED};
use crate::updater::ShowFill;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Messages,
    Invites,
}

/// The newest unread messages shown of each conversation, and how long each may be.
const SHOWN: usize = 3;
const ROWS: usize = 3;

impl Session {
    /// Messages I have not read yet, in direct messages and group chats.
    pub fn unread_messages(&self) -> usize {
        self.dms.iter().map(|d| d.log.unread).sum()
    }

    /// Event invitations I can do something about (not in a channel I cannot see).
    fn event_invites(&self) -> impl Iterator<Item = &EventInvitation> {
        self.invitations.iter().filter(|i| i.channel == SERVER_CALENDAR || self.channels.contains_key(&i.channel))
    }

    /// Invitations that wait for my answer.
    pub fn open_invites(&self) -> usize {
        self.event_invites().count() + self.polls.waiting()
    }

    /// The tab worth looking at first.
    pub fn inbox_tab(&self) -> Tab {
        if self.unread_messages() == 0 && self.open_invites() > 0 {
            Tab::Invites
        } else {
            Tab::Messages
        }
    }

    /// Keeps what is unread for the next time Voxa runs.
    pub fn save_unread(&self) {
        let mut unread: BTreeMap<String, usize> = self.unread_before.clone();
        unread.extend(self.dms.iter().filter(|d| d.log.unread > 0).map(|d| (d.uid.clone(), d.log.unread)));
        crate::dm_store::save_unread(&self.server_key, &unread);
    }

    /// The conversations that still had something unread when Voxa was last closed. Group
    /// chats follow when the server names them.
    pub fn restore_unread(&mut self) {
        self.unread_before = crate::dm_store::load_unread(&self.server_key);
        let people: Vec<String> = self.unread_before.keys().filter(|uid| !uid.starts_with("group:")).cloned().collect();
        for uid in people {
            let id = self.dm_open(&uid, "");
            // Its messages are gone from this PC.
            if self.dms[id].log.unread == 0 {
                self.dms.pop();
            }
        }
    }

    fn mark_read(&mut self, which: Option<DmId>) {
        for (_, d) in self.dms.iter_mut().enumerate().filter(|(i, _)| which.is_none_or(|w| w == *i)) {
            d.log.unread = 0;
        }
        self.save_unread();
    }

    /// Announces something next to the Inbox button. `tab`: where a click leads.
    pub fn announce(&mut self, tab: Option<Tab>, line: String) {
        let n = self.note.get_or_insert_with(|| Note { lines: Vec::new(), tab: None, shown: None });
        n.lines.retain(|l| *l != line);
        n.lines.push(line);
        if n.lines.len() > SHOWN {
            n.lines.remove(0);
        }
        n.tab = n.tab.or(tab);
        n.shown = None;
    }
}

/// A few lines about something new, next to the Inbox button for a while.
pub struct Note {
    lines: Vec<String>,
    tab: Option<Tab>,
    /// Since when it is on screen (not while Voxa is hidden or minimized).
    shown: Option<Instant>,
}

const NOTE_TIME: Duration = Duration::from_secs(10);

/// An inbox tray. (The emoji for it looks like a download.)
pub fn icon(ui: &Ui, center: egui::Pos2, size: f32, color: Color32) {
    let r = egui::Rect::from_center_size(center, Vec2::splat(size));
    let line = Stroke::new(size / 9.0, color);
    ui.painter().rect_stroke(r, CornerRadius::same((size / 6.0) as u8), line, egui::StrokeKind::Inside);
    // The front edge, with a dip in the middle.
    let (y, dip) = (r.top() + size * 0.58, size * 0.17);
    let mut edge = vec![egui::pos2(r.left() + line.width, y)];
    edge.extend((0..=12).map(|i| std::f32::consts::PI * i as f32 / 12.0).map(|a| egui::pos2(center.x - dip * a.cos(), y + dip * a.sin())));
    edge.push(egui::pos2(r.right() - line.width, y));
    ui.painter().line(edge, line);
}

/// The number on the Inbox button.
pub fn badge(ui: &Ui, button: egui::Rect, n: usize) {
    if n > 0 {
        count(ui, button.center() + egui::vec2(14.0, 14.0), n, 2.0);
    }
}

/// How many are unread, on a red pill (set off from what is behind it by `rim`).
fn count(ui: &Ui, center: egui::Pos2, n: usize, rim: f32) {
    let text = if n > 99 { "99+".to_string() } else { n.to_string() };
    let label = ui.painter().layout_no_wrap(text, FontId::proportional(11.5), Color32::WHITE);
    let rect = egui::Rect::from_center_size(center, egui::vec2((label.size().x + 9.0).max(18.0), 18.0));
    ui.painter().rect_filled(rect.expand(rim), CornerRadius::same(11), theme().window);
    ui.painter().rect_filled(rect, CornerRadius::same(9), RED);
    ui.painter().galley(rect.center() - label.size() / 2.0, label, Color32::WHITE);
}

/// What was clicked in the Inbox.
enum Ask {
    Chat(DmId),
    /// Mark one conversation, or all of them, as read.
    Read(Option<DmId>),
    Event(ChannelId, EventId, Answer),
    DismissPoll(Key),
}

/// Draws the Inbox if it is open, and what is new next to its button.
pub fn show(app: &mut VoxaApp, ctx: &egui::Context) {
    let Some(mut tab) = app.dlg.inbox else {
        note(app, ctx);
        return;
    };
    let button = app.inbox_button;
    // Something opened from the Inbox lies above it: that closes first.
    let covered = app.dlg.poll_people.is_some() || app.dlg.poll_voters.is_some();
    let VoxaApp { sess, actions, .. } = app;
    let Some(s) = sess.as_mut().filter(|s| s.welcomed) else {
        app.dlg.inbox = None;
        return;
    };
    s.note = None;
    let mut open = true;
    let mut ask = None;
    let id = egui::Id::unique("voxa_inbox");
    if is_mobile(ctx) {
        egui::Window::new(t!("Inbox")).id(id).open(&mut open).collapsible(false).show_centered(ctx, |ui| {
            tabs(s, ui, &mut tab, &mut ask);
            content(s, ui, tab, &mut ask, actions);
        });
    } else {
        let t = theme();
        let screen = ctx.content_rect();
        let size = egui::vec2(440.0_f32.min(screen.width() - 90.0), (screen.height() * 0.75).min(600.0));
        let bottom = (button.bottom() + 8.0).clamp(screen.top() + size.y + 8.0, screen.bottom() - 8.0);
        let area = egui::Area::new(id).order(egui::Order::Middle).fixed_pos(egui::pos2(76.0, bottom - size.y)).show(ctx, |ui| {
            Frame::new().fill(t.window).corner_radius(10).stroke(Stroke::new(1.0, t.hover)).shadow(ui.visuals().window_shadow).inner_margin(Margin::same(14)).show(ui, |ui| {
                ui.set_min_size(size - Vec2::splat(28.0));
                ui.set_max_size(size - Vec2::splat(28.0));
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                    icon(ui, r.center(), 18.0, ui.visuals().strong_text_color());
                    ui.label(RichText::new(t!("Inbox")).strong().size(19.0));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        open = !icon_button(ui, "✖", t!("Close"), None).clicked();
                    });
                });
                tabs(s, ui, &mut tab, &mut ask);
                egui::ScrollArea::vertical().id_salt(tab as u8).auto_shrink([false, false]).show(ui, |ui| content(s, ui, tab, &mut ask, actions));
            });
        });
        // A click next to it closes it, but not one in a dialog or menu above it.
        let pressed = ctx.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten());
        let outside = |p: egui::Pos2| !area.response.rect.contains(p) && !button.contains(p) && ctx.layer_id_at(p).is_none_or(|l| l.order == egui::Order::Background);
        if pressed.is_some_and(outside) || (!covered && !egui::Popup::is_any_open(ctx) && ctx.input(|i| i.key_pressed(egui::Key::Escape))) {
            open = false;
        }
    }
    match ask {
        None => {}
        Some(Ask::Read(which)) => s.mark_read(which),
        Some(Ask::Chat(id)) => {
            open = false;
            actions.push(Action::OpenChat(id));
        }
        Some(Ask::DismissPoll(key)) => {
            s.conn.send(C2S::DismissPollInvite { channel: key.0, id: key.1 });
            s.polls.invitations.retain(|i| (i.channel, i.id) != key);
        }
        // Same join path as the channel list, including password and permission checks.
        Some(Ask::Event(ch, _, Answer::Join)) => actions.push(Action::Join(ch)),
        Some(Ask::Event(ch, id, answer)) => {
            s.conn.send(C2S::DismissEventInvite { channel: ch, id });
            s.invitations.retain(|i| (i.channel, i.id) != (ch, id));
            if matches!(answer, Answer::Open) {
                open = false;
                crate::calendar::open_event(app, ch, id);
            }
        }
    }
    app.dlg.inbox = open.then_some(tab);
}

/// The tabs, the chosen one underlined, and what can be done with all of it.
fn tabs(s: &Session, ui: &mut Ui, tab: &mut Tab, ask: &mut Option<Ask>) {
    let t = theme();
    let unread = s.unread_messages();
    let mut mark_all = |ui: &mut Ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let b = egui::Button::new(t!("✔ Mark all as read"));
            if ui.add(if is_mobile(ui.ctx()) { b } else { b.small() }).clicked() {
                *ask = Some(Ask::Read(None));
            }
        });
    };
    ui.add_space(4.0);
    let fits = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 18.0;
        for (key, label, n) in [(Tab::Messages, t!("Messages"), unread), (Tab::Invites, t!("Invites"), s.open_invites())] {
            let on = *tab == key;
            let text = if n > 0 { format!("{label}  {n}") } else { label.to_string() };
            let color = if on { ui.visuals().strong_text_color() } else { t.dim };
            let r = ui.add(egui::Label::new(RichText::new(text).strong().size(15.0).color(color)).selectable(false).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand);
            if on {
                ui.painter().hline(r.rect.x_range(), r.rect.bottom() + 5.0, Stroke::new(2.5, accent()));
            }
            if r.clicked() {
                *tab = key;
            }
        }
        // In some languages it is too long for the rest of this row.
        let label = egui::WidgetText::from(t!("✔ Mark all as read")).into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Button);
        let fits = label.size().x + 2.0 * ui.spacing().button_padding.x <= ui.available_width();
        if fits && *tab == Tab::Messages && unread > 0 {
            mark_all(ui);
        }
        fits
    });
    ui.add_space(3.0);
    ui.separator();
    if !fits.inner && *tab == Tab::Messages && unread > 0 {
        ui.horizontal(mark_all);
    }
}

fn content(s: &mut Session, ui: &mut Ui, tab: Tab, ask: &mut Option<Ask>, a: &mut Vec<Action>) {
    match tab {
        Tab::Messages => messages(s, ui, ask),
        Tab::Invites => invites(s, ui, ask, a),
    }
}

fn empty(ui: &mut Ui, icon: &str, title: &str, text: &str) {
    let t = theme();
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.25).clamp(20.0, 120.0));
        let (r, _) = ui.allocate_exact_size(Vec2::splat(76.0), Sense::hover());
        ui.painter().circle_filled(r.center(), 38.0, t.field);
        ui.painter().text(r.center(), Align2::CENTER_CENTER, icon, FontId::proportional(34.0), t.dim);
        ui.add_space(10.0);
        ui.label(RichText::new(title).strong().size(18.0));
        ui.label(RichText::new(text).color(t.dim));
    });
}

/// The card of a conversation or an invitation. Its outline shows where it ends in themes
/// whose windows have the same colour as cards.
fn card(fill: Color32) -> Frame {
    Frame::new().fill(fill).stroke(Stroke::new(1.0, theme().hover)).corner_radius(8).inner_margin(Margin::same(10))
}

/// A message in at most `ROWS` rows.
fn message_line(ui: &mut Ui, text: &str) {
    let mut job = egui::text::LayoutJob::simple(text.to_string(), chat_font(14.0), ui.visuals().text_color(), ui.available_width());
    job.wrap.max_rows = ROWS;
    ui.add(egui::Label::new(job).wrap());
}

/// Conversations with something unread, the newest first. A click opens one.
fn messages(s: &Session, ui: &mut Ui, ask: &mut Option<Ask>) {
    let t = theme();
    let mut waiting: Vec<(u64, DmId, Vec<&ChatMessage>)> = Vec::new();
    for (id, d) in s.dms.iter().enumerate().filter(|(_, d)| d.log.unread > 0) {
        let theirs = d.log.lines.iter().rev().filter_map(|l| if let ChatLine::Msg(m) = l { Some(m) } else { None }).filter(|m| m.from_uid != s.my_uid);
        let new: Vec<&ChatMessage> = theirs.take(d.log.unread.min(SHOWN)).collect();
        waiting.push((new.first().map(|m| m.ts).unwrap_or(0), id, new));
    }
    if waiting.is_empty() {
        empty(ui, "💬", t!("You're all caught up"), t!("Messages you have not read yet wait here, also those sent while you are away."));
        return;
    }
    waiting.sort_by_key(|(ts, id, _)| std::cmp::Reverse((*ts, *id)));
    for (ts, id, new) in waiting {
        let d = &s.dms[id];
        let name = s.dm_name(id);
        let r = ui.scope_builder(UiBuilder::new().id_salt(&d.uid).sense(Sense::click()), |ui| {
            let fill = if ui.response().hovered() { t.hover } else { t.card };
            card(fill).show(ui, |ui| {
                ui.set_width(ui.available_width());
                // Clicks go to the whole card.
                ui.style_mut().interaction.selectable_labels = false;
                ui.horizontal(|ui| {
                    crate::ui::avatar_small(ui, 32.0, &name, &d.uid);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(ui, "✔", t!("Mark as read"), None).clicked() {
                            *ask = Some(Ask::Read(Some(id)));
                        }
                        let (r, _) = ui.allocate_exact_size(egui::vec2(28.0, 18.0), Sense::hover());
                        count(ui, r.center(), d.log.unread, 0.0);
                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            ui.add(egui::Label::new(RichText::new(if d.group.is_some() { format!("👥 {name}") } else { name.clone() }).strong()).truncate());
                            ui.label(RichText::new(crate::ui::fmt_day_time(ts)).small().color(t.dim));
                        });
                    });
                });
                for m in new.iter().rev() {
                    let text = crate::ui::one_line(&m.text);
                    message_line(ui, &if d.group.is_some() { format!("{}: {text}", m.from_name) } else { text });
                }
                if d.log.unread > new.len() {
                    ui.label(RichText::new(tf!("and {} more", d.log.unread - new.len())).small().color(t.dim));
                }
            });
        });
        if r.response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && ask.is_none() {
            *ask = Some(Ask::Chat(id));
        }
        ui.add_space(6.0);
    }
}

/// Invitations to events and polls, the newest first. Polls can be answered right here.
fn invites(s: &mut Session, ui: &mut Ui, ask: &mut Option<Ask>, a: &mut Vec<Action>) {
    enum Invite {
        Event(EventInvitation),
        Poll(PollInvitation),
    }
    let t = theme();
    let events = s.event_invites().map(|i| (i.sent_at, Invite::Event(i.clone())));
    let mut list: Vec<(u64, Invite)> = events.chain(s.polls.invitations.iter().map(|i| (i.sent_at, Invite::Poll(i.clone())))).collect();
    if list.is_empty() {
        empty(ui, "📨", t!("No invitations"), t!("Invitations to events and polls wait here."));
        return;
    }
    list.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    for (_, i) in list {
        card(t.card).show(ui, |ui| {
            ui.set_width(ui.available_width());
            match i {
                Invite::Event(i) => {
                    if let Some(answer) = ui.push_id(("event", i.channel, i.id), |ui| crate::calendar::invitation_card(s, ui, &i)).inner {
                        *ask = Some(Ask::Event(i.channel, i.id, answer));
                    }
                }
                Invite::Poll(i) => {
                    let key = (i.channel, i.id);
                    ui.label(tf!("{} invited you to a poll", i.from_name));
                    if let Some(c) = s.channels.get(&i.channel) {
                        ui.weak(format!("# {}", c.name));
                    }
                    let rights = s.poll_rights(i.channel);
                    ui.add_space(6.0);
                    crate::polls::poll(ui, &mut s.polls, key, rights, &s.my_uid, a);
                    ui.add_space(4.0);
                    if ui.button(t!("Dismiss")).clicked() {
                        *ask = Some(Ask::DismissPoll(key));
                    }
                }
            }
        });
        ui.add_space(6.0);
    }
}

/// What is new, next to the Inbox button (phones: at the top). A click opens the Inbox.
fn note(app: &mut VoxaApp, ctx: &egui::Context) {
    let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
    let Some(s) = app.sess.as_mut().filter(|_| !app.hidden && !minimized) else { return };
    let Some(n) = &mut s.note else { return };
    let left = NOTE_TIME.saturating_sub(n.shown.get_or_insert_with(Instant::now).elapsed());
    ctx.request_repaint_after(left);
    let t = theme();
    let area = egui::Area::new(egui::Id::unique("voxa_inbox_note")).order(egui::Order::Foreground);
    let (area, width) = if is_mobile(ctx) {
        let safe = safe_rect(ctx);
        (area.fixed_pos(safe.min + egui::vec2(12.0, 56.0)), safe.width() - 24.0)
    } else {
        (area.pivot(Align2::LEFT_BOTTOM).fixed_pos(egui::pos2(76.0, app.inbox_button.bottom())), 320.0)
    };
    let mut close = left.is_zero();
    let r = area.sense(Sense::click()).show(ctx, |ui| {
        Frame::new().fill(t.window).corner_radius(10).stroke(Stroke::new(1.5, accent())).shadow(ui.visuals().popup_shadow).inner_margin(Margin::same(10)).show(ui, |ui| {
            ui.set_max_width(width - 20.0);
            ui.style_mut().interaction.selectable_labels = false;
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
                icon(ui, r.center(), 19.0, ui.visuals().strong_text_color());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close |= icon_button(ui, "✖", t!("Close"), None).clicked();
                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        for line in &n.lines {
                            ui.add(egui::Label::new(RichText::new(line).strong()).wrap());
                        }
                    });
                });
            });
        });
    });
    let tab = n.tab.filter(|_| !close && r.response.clicked());
    if close || tab.is_some() {
        s.note = None;
    }
    if tab.is_some() {
        app.dlg.inbox = tab;
    }
}
