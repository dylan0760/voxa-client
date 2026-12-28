//! Polls in a channel's chat (servers 1.33.0+). A poll belongs to the chat message with the
//! same id: the server tells about it right before that message, and it goes when the
//! message goes. People who were invited see and answer it in their Inbox, without joining
//! the channel.

use std::collections::{HashMap, HashSet};

use egui::{Align2, Color32, CornerRadius, FontId, Frame, Margin, RichText, Sense, Stroke, Ui};
use voxa_proto::*;

use crate::app::{Session, VoxaApp};
use crate::calendar::PeoplePicker;
use crate::dialogs::Open;
use crate::i18n::{t, tf};
use crate::ui::{accent, chat_bold_family, chat_font, is_mobile, theme, Action, RED, YELLOW};
use crate::updater::ShowFill;

/// A poll: its channel, and the id of its message.
pub type Key = (ChannelId, MessageId);

#[derive(Default)]
pub struct Polls {
    known: HashMap<Key, PollInfo>,
    pub invitations: Vec<PollInvitation>,
    /// Answers ticked in polls that take several, not sent yet.
    ticked: HashMap<Key, Vec<u8>>,
    /// "End poll" was clicked here: it asks once more.
    ending: Option<Key>,
}

impl Polls {
    pub fn get(&self, key: Key) -> Option<&PollInfo> {
        self.known.get(&key)
    }

    /// The server's word on some polls.
    pub fn update(&mut self, list: Vec<PollInfo>) {
        for p in list.into_iter().filter(|p| p.options.len() <= MAX_POLL_OPTIONS) {
            let key = (p.channel, p.id);
            // Ticks that were not sent stay while others vote, until my own vote changes.
            if self.known.get(&key).is_some_and(|old| old.mine != p.mine) {
                self.ticked.remove(&key);
            }
            self.known.insert(key, p);
        }
    }

    /// Forgets the polls that are gone.
    pub fn retain(&mut self, keep: impl Fn(Key) -> bool) {
        self.known.retain(|k, _| keep(*k));
        self.ticked.retain(|k, _| keep(*k));
    }

    /// The server keeps polls up to date in the channel I am in and where I am invited.
    pub fn moved_to(&mut self, ch: ChannelId) {
        let invited: HashSet<Key> = self.invitations.iter().map(|i| (i.channel, i.id)).collect();
        self.retain(|k| k.0 == ch || invited.contains(&k));
    }

    /// An invitation to a poll that is still open and that I did not answer.
    pub fn awaits_me(&self, i: &PollInvitation) -> bool {
        self.get((i.channel, i.id)).is_some_and(|p| p.open_at(now_unix()) && p.mine.is_empty())
    }

    pub fn waiting(&self) -> usize {
        self.invitations.iter().filter(|i| self.awaits_me(i)).count()
    }
}

/// What I may do with the polls of a channel, worked out before they are drawn.
#[derive(Clone, Copy)]
pub struct Rights {
    vote: bool,
    end: bool,
    invite: bool,
}

impl Session {
    pub fn poll_rights(&self, ch: ChannelId) -> Rights {
        // Elsewhere I only know polls I was invited to, and only those I may answer.
        let here = ch == self.my_channel();
        Rights {
            vote: !here || self.has(perm::POLL_VOTE),
            end: here && self.has(perm::CHAT_DELETE),
            invite: self.can_invite_to_polls(),
        }
    }

    pub fn can_start_poll(&self) -> bool {
        self.supports("1.33.0") && self.my_channel() != NO_CHANNEL && self.has(perm::CHANNEL_CHAT | perm::POLL_CREATE)
    }

    fn can_invite_to_polls(&self) -> bool {
        self.supports("1.33.0") && !self.account_limited() && self.my_server_perms() & perm::PRIVATE_MESSAGE != 0
    }
}

/// "2d 3h", "3h 12m" or "12m" (at least a minute).
fn time_left(secs: u64) -> String {
    let m = secs.div_ceil(60).max(1);
    let (d, h, m) = (m / 1440, m % 1440 / 60, m % 60);
    if d > 0 {
        format!("{d}d {h}h")
    } else if h > 0 {
        format!("{h}h {m}m")
    } else {
        format!("{m}m")
    }
}

fn percent(votes: u32, voters: u32) -> u32 {
    if voters == 0 {
        0
    } else {
        ((u64::from(votes) * 200 + u64::from(voters)) / (u64::from(voters) * 2)).min(100) as u32
    }
}

/// How an answer is drawn: chosen, one of the leading ones, can be clicked.
struct Look {
    chosen: bool,
    leading: bool,
    multiple: bool,
    enabled: bool,
}

/// One answer: its text over a bar as long as its share of the votes.
fn answer_row(ui: &mut Ui, text: &str, votes: u32, voters: u32, look: Look) -> egui::Response {
    let t = theme();
    let size = ui.style().text_styles.get(&egui::TextStyle::Body).map(|f| f.size).unwrap_or(13.0);
    let share = percent(votes, voters);
    let color = ui.visuals().text_color();
    let right = ui.painter().layout_no_wrap(format!("{votes} · {share}%"), FontId::proportional(size - 1.0), if look.chosen { color } else { t.dim });
    let mark = if look.enabled || look.chosen { 28.0 } else { 10.0 };
    let width = ui.available_width();
    let font = if look.leading { FontId::new(size, chat_bold_family()) } else { chat_font(size) };
    let label = ui.painter().layout(text.to_string(), font, color, (width - mark - right.size().x - 24.0).max(60.0));
    let height = (label.size().y + 14.0).max(ui.spacing().interact_size.y).max(32.0);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, height), if look.enabled { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| egui::WidgetInfo::selected(if look.multiple { egui::accesskit::Role::CheckBox } else { egui::accesskit::Role::RadioButton }, look.enabled, look.chosen, format!("{text}, {votes} · {share}%")));
    let shown = ui.ctx().animate_value_with_time(resp.id.with("share"), share as f32 / 100.0, 0.25);
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let round = CornerRadius::same(6);
        p.rect_filled(rect, round, t.field);
        if shown > 0.0 {
            // The whole rounded bar, cut off at the share: its corners stay inside the row's.
            let cut = egui::Rect::from_min_size(rect.min, egui::vec2(rect.width() * shown, rect.height()));
            p.with_clip_rect(cut.intersect(ui.clip_rect())).rect_filled(rect, round, accent().linear_multiply(if look.chosen { 0.5 } else { 0.25 }));
        }
        let hot = look.enabled && (resp.hovered() || resp.has_focus());
        let line = if look.chosen { Stroke::new(1.5, accent()) } else { Stroke::new(1.0, if hot { t.dim } else { t.hover }) };
        p.rect_stroke(rect, round, line, egui::StrokeKind::Inside);
        let center = egui::pos2(rect.left() + 16.0, rect.center().y);
        if look.chosen {
            if look.multiple {
                p.rect_filled(egui::Rect::from_center_size(center, egui::Vec2::splat(14.0)), CornerRadius::same(3), accent());
            } else {
                p.circle_filled(center, 7.5, accent());
            }
            p.text(center, Align2::CENTER_CENTER, "✔", FontId::proportional(10.0), Color32::WHITE);
        } else if look.enabled {
            let line = Stroke::new(1.5, t.dim);
            if look.multiple {
                p.rect_stroke(egui::Rect::from_center_size(center, egui::Vec2::splat(14.0)), CornerRadius::same(3), line, egui::StrokeKind::Inside);
            } else {
                p.circle_stroke(center, 6.75, line);
            }
        }
        p.galley(egui::pos2(rect.left() + mark, rect.center().y - label.size().y / 2.0), label, color);
        p.galley(egui::pos2(rect.right() - 10.0 - right.size().x, rect.center().y - right.size().y / 2.0), right, t.dim);
    }
    if look.enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// A poll on a card of its own, as in the chat. Draws nothing if the poll is not known.
pub fn card(ui: &mut Ui, polls: &mut Polls, key: Key, rights: Rights, my_uid: &str, a: &mut Vec<Action>) {
    if polls.get(key).is_some() {
        // Follow-up messages are in a wrapped row: only what is left of it.
        let width = ui.available_size_before_wrap().x.min(460.0) - 24.0;
        Frame::new().fill(theme().card).corner_radius(8).inner_margin(Margin::same(12)).show(ui, |ui| {
            ui.set_width(width);
            poll(ui, polls, key, rights, my_uid, a);
        });
    }
}

/// A poll with its results so far, to vote in.
pub fn poll(ui: &mut Ui, polls: &mut Polls, key: Key, rights: Rights, my_uid: &str, a: &mut Vec<Action>) {
    let Polls { known, ticked, ending, .. } = polls;
    let Some(p) = known.get(&key) else { return };
    let t = theme();
    let (channel, id) = key;
    let now = now_unix();
    let open = p.open_at(now);
    let can_vote = open && rights.vote;
    let choice: Vec<u8> = ticked.get(&key).filter(|_| can_vote).unwrap_or(&p.mine).clone();
    let vote = |a: &mut Vec<Action>, options: Vec<u8>| a.push(Action::Send(C2S::VotePoll { channel, id, options }));
    let drawn = ui.push_id(("poll", key), |ui| {
        ui.vertical(|ui| {
            let (kind, tip) = if p.anonymous {
                (t!("📊 Poll · anonymous"), t!("Anonymous: nobody can see who voted for what"))
            } else {
                (t!("📊 Poll · votes are public"), t!("Everyone who can see this poll can see who voted for what"))
            };
            ui.label(RichText::new(kind).small().color(t.dim)).on_hover_text(tip);
            ui.add(egui::Label::new(RichText::new(&p.question).font(FontId::new(17.0, chat_bold_family()))).wrap());
            if can_vote {
                ui.label(RichText::new(if p.multiple { t!("Choose one or more answers") } else { t!("Choose one answer") }).small().color(t.dim));
            }
            ui.add_space(4.0);
            let best = if open { 0 } else { p.options.iter().map(|o| o.1).max().unwrap_or(0) };
            for (i, (text, votes)) in p.options.iter().enumerate() {
                let i = i as u8;
                let chosen = choice.contains(&i);
                let look = Look { chosen, leading: best > 0 && *votes == best, multiple: p.multiple, enabled: can_vote };
                if answer_row(ui, text, *votes, p.voters, look).clicked() {
                    if p.multiple {
                        let mut new = choice.clone();
                        if chosen {
                            new.retain(|o| *o != i);
                        } else {
                            new.push(i);
                            new.sort_unstable();
                        }
                        ticked.insert(key, new);
                    } else if !chosen {
                        vote(a, vec![i]);
                    }
                }
            }
            ui.add_space(4.0);
            let voters = tf!("Voters: {}", p.voters);
            let state = match p.ends.filter(|_| open) {
                _ if !open => format!("{} · {voters}", t!("Final results")),
                Some(ends) => format!("{voters} · {}", tf!("ends in {}", time_left(ends - now))),
                None => voters,
            };
            ui.label(RichText::new(state).small().color(t.dim));
            if open && !rights.vote {
                ui.label(RichText::new(t!("You can see this poll, but not vote in it.")).small().color(t.dim));
            }
            if *ending == Some(key) && open {
                ui.label(RichText::new(t!("End this poll? Nobody can vote in it afterwards.")).color(YELLOW));
                ui.horizontal_wrapped(|ui| {
                    if ui.add(egui::Button::new(RichText::new(t!("End poll")).color(Color32::WHITE)).fill(RED)).clicked() {
                        a.push(Action::Send(C2S::ClosePoll { channel, id }));
                        *ending = None;
                    }
                    if ui.button(t!("Cancel")).clicked() {
                        *ending = None;
                    }
                });
                return;
            }
            let creator = p.created_uid == my_uid;
            let (see, invite, end) = (!p.anonymous && p.voters > 0, creator && open && rights.invite, open && (creator || rights.end));
            if !(can_vote && (p.multiple || !p.mine.is_empty()) || see || invite || end) {
                return;
            }
            ui.horizontal_wrapped(|ui| {
                if can_vote && p.multiple {
                    let ready = !choice.is_empty() && choice != p.mine;
                    if ui.add_enabled(ready, egui::Button::new(RichText::new(t!("Vote")).color(Color32::WHITE)).fill(accent())).clicked() {
                        vote(a, choice.clone());
                    }
                }
                if can_vote && !p.mine.is_empty() && ui.button(t!("Remove my vote")).clicked() {
                    ticked.remove(&key);
                    vote(a, Vec::new());
                }
                if see && ui.button(t!("👥 Who voted")).clicked() {
                    a.push(Action::Dialog(Open::PollVoters(key)));
                }
                if invite && ui.button(format!("👤 {}", t!("Invite people"))).on_hover_text(t!("They can vote from their Inbox, even if they are not in this channel")).clicked() {
                    a.push(Action::Dialog(Open::PollPeople(key)));
                }
                if end && ui.button(format!("⏹ {}", t!("End poll"))).clicked() {
                    *ending = Some(key);
                }
            });
        });
    });
    // The time left, and the end of the voting, without anything else happening.
    if let Some(ends) = p.ends.filter(|_| open && ui.is_rect_visible(drawn.response.rect)) {
        ui.ctx().request_repaint_after(std::time::Duration::from_secs((ends - now).clamp(1, 30)));
    }
}

// ---------------------------------------------------------------- starting a poll

/// A poll being written.
pub struct PollForm {
    pub channel: ChannelId,
    draft: PollDraft,
    invitees: Vec<String>,
    /// Choosing whom to invite, on top of the form.
    pub picker: Option<PeoplePicker>,
    /// Put the cursor into this answer next (a new line was added).
    focus: Option<usize>,
}

/// How long a poll can run.
const RUNS: [Option<u64>; 8] = [Some(3600), Some(4 * 3600), Some(8 * 3600), Some(86_400), Some(3 * 86_400), Some(7 * 86_400), Some(14 * 86_400), None];

fn run_label(secs: Option<u64>) -> &'static str {
    match secs {
        Some(3600) => t!("1 hour"),
        Some(14_400) => t!("4 hours"),
        Some(28_800) => t!("8 hours"),
        Some(86_400) => t!("1 day"),
        Some(259_200) => t!("3 days"),
        Some(604_800) => t!("1 week"),
        Some(_) => t!("2 weeks"),
        None => t!("Until someone ends it"),
    }
}

impl PollForm {
    pub fn new(channel: ChannelId) -> Self {
        let draft = PollDraft { options: vec![String::new(); 2], secs: Some(86_400), ..Default::default() };
        Self { channel, draft, invitees: Vec::new(), picker: None, focus: None }
    }

    /// What is sent: empty answers are left out.
    fn finished(&self) -> PollDraft {
        let options = self.draft.options.iter().map(|o| o.trim().to_string()).filter(|o| !o.is_empty()).collect();
        PollDraft { question: self.draft.question.trim().to_string(), options, ..self.draft.clone() }
    }

    /// Why it cannot be started yet (the server checks the same).
    fn missing(&self) -> Option<String> {
        let d = self.finished();
        let different: HashSet<String> = d.options.iter().map(|o| o.to_lowercase()).collect();
        if d.question.is_empty() {
            Some(t!("A poll needs a question").into())
        } else if !(2..=MAX_POLL_OPTIONS).contains(&d.options.len()) {
            Some(crate::i18n::server_text(&format!("A poll needs 2 to {MAX_POLL_OPTIONS} answers")))
        } else if different.len() != d.options.len() {
            Some(t!("Two answers of the poll are the same").into())
        } else {
            None
        }
    }
}

fn form_window(app: &mut VoxaApp, ctx: &egui::Context) {
    let Some(mut f) = app.dlg.poll.take() else { return };
    let Some(s) = &app.sess else { return };
    if let Some(mut picker) = f.picker.take() {
        match picker.show(s, ctx, "new_poll", Some(&f.draft.question), true, |_| true) {
            None => f.picker = Some(picker),
            Some(true) => f.invitees = picker.picked,
            Some(false) => {}
        }
        app.dlg.poll = Some(f);
        return;
    }
    let t = theme();
    let Some(channel) = s.channels.get(&f.channel) else { return };
    let can_invite = s.can_invite_to_polls();
    if !can_invite {
        f.invitees.clear();
    }
    let here = s.my_channel() == f.channel && s.can_start_poll();
    let (mut open, mut start, mut cancel) = (true, false, false);
    // The buttons stay in reach however many answers there are. (On phones the page scrolls.)
    let room = if is_mobile(ctx) { f32::INFINITY } else { ctx.content_rect().height() - 150.0 };
    egui::Window::new(format!("📊 {}", t!("Start a poll"))).id(egui::Id::unique("new_poll")).open(&mut open).collapsible(false).resizable(false).default_width(420.0).show_centered(ctx, |ui| {
        egui::ScrollArea::vertical().max_height(room).auto_shrink([false, true]).show(ui, |ui| {
            ui.label(RichText::new(format!("# {}", channel.name)).color(t.dim));
            ui.add_space(4.0);
            ui.label(RichText::new(t!("Question")).strong());
            let question = ui.add(egui::TextEdit::multiline(&mut f.draft.question).font(chat_font(14.0)).hint_text(t!("What do you want to ask?")).desired_rows(2).desired_width(f32::INFINITY).char_limit(MAX_POLL_QUESTION));
            f.draft.question.retain(|c| c != '\n');
            if f.draft == PollForm::new(f.channel).draft && ui.memory(|m| m.focused().is_none()) {
                question.request_focus();
            }
            ui.add_space(6.0);
            ui.label(RichText::new(t!("Answers")).strong());
            let (mut remove, mut add) = (None, false);
            let count = f.draft.options.len();
            for (i, o) in f.draft.options.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    let removable = count > 2;
                    let width = ui.available_width() - if removable { 44.0 } else { 0.0 };
                    let r = ui.add(egui::TextEdit::singleline(o).id(egui::Id::unique(("poll_answer", i))).font(chat_font(14.0)).hint_text(tf!("Answer {}", i + 1)).desired_width(width).char_limit(MAX_POLL_OPTION));
                    if f.focus == Some(i) {
                        r.request_focus();
                        r.scroll_to_me(None);
                        f.focus = None;
                    }
                    // Enter goes to the next answer, adding one after the last.
                    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        f.focus = Some(i + 1).filter(|n| *n < MAX_POLL_OPTIONS);
                        add |= i + 1 == count && !o.trim().is_empty();
                    }
                    if removable && ui.small_button("✖").on_hover_text(t!("Remove this answer")).clicked() {
                        remove = Some(i);
                    }
                });
            }
            if count < MAX_POLL_OPTIONS && ui.button(t!("➕ Add an answer")).clicked() {
                add = true;
                f.focus = Some(count);
            }
            if let Some(i) = remove {
                f.draft.options.remove(i);
            } else if add && count < MAX_POLL_OPTIONS {
                f.draft.options.push(String::new());
            }
            ui.add_space(6.0);
            ui.checkbox(&mut f.draft.multiple, t!("Several answers can be chosen"));
            ui.checkbox(&mut f.draft.anonymous, t!("Anonymous: nobody can see who voted for what"));
            ui.horizontal(|ui| {
                ui.label(t!("Runs for:"));
                egui::ComboBox::from_id_salt("poll_runs").selected_text(run_label(f.draft.secs)).show_ui(ui, |ui| {
                    for secs in RUNS {
                        ui.selectable_value(&mut f.draft.secs, secs, run_label(secs));
                    }
                });
            });
            if can_invite {
                ui.add_space(6.0);
                if ui.button(format!("👤 {} ({})", t!("Invite people"), f.invitees.len())).clicked() {
                    f.picker = Some(PeoplePicker::new(&f.invitees));
                }
                ui.label(RichText::new(t!("They can vote from their Inbox, even if they are not in this channel")).small().color(t.dim));
            }
        });
        ui.separator();
        let missing = if here { f.missing() } else { Some(t!("You can only start a poll in the channel you are in").into()) };
        ui.horizontal(|ui| {
            let b = egui::Button::new(RichText::new(t!("Start a poll")).color(Color32::WHITE)).fill(accent());
            start = ui.add_enabled(missing.is_none(), b).clicked();
            cancel = ui.button(t!("Cancel")).clicked();
        });
        if let Some(why) = missing {
            ui.label(RichText::new(why).small().color(t.dim));
        }
    });
    if start {
        s.conn.send(C2S::CreatePoll { channel: f.channel, poll: f.finished(), invitees: f.invitees });
    } else if open && !cancel {
        app.dlg.poll = Some(f);
    }
}

// ---------------------------------------------------------------- inviting, and who voted

/// Inviting people to a poll that is running.
pub struct PollPeople {
    pub key: Key,
    picker: PeoplePicker,
}

impl PollPeople {
    pub fn new(key: Key) -> Self {
        Self { key, picker: Default::default() }
    }
}

fn people_window(app: &mut VoxaApp, ctx: &egui::Context) {
    let Some(mut d) = app.dlg.poll_people.take() else { return };
    let Some(s) = &app.sess else { return };
    let Some(p) = s.polls.get(d.key).filter(|p| p.open_at(now_unix())) else { return };
    match d.picker.show(s, ctx, "poll", Some(&p.question), false, |_| true) {
        None => app.dlg.poll_people = Some(d),
        Some(true) => s.conn.send(C2S::InviteToPoll { channel: d.key.0, id: d.key.1, invitees: d.picker.picked }),
        Some(false) => {}
    }
}

/// A line of the "Who voted" list.
enum Row {
    Answer(String, usize),
    Person(PollVoter),
}

/// Who voted for what in a poll that is not anonymous.
pub struct PollVoters {
    pub key: Key,
    /// None until the server sent it.
    rows: Option<Vec<Row>>,
}

impl PollVoters {
    pub fn new(key: Key) -> Self {
        Self { key, rows: None }
    }

    /// The people under each answer they chose.
    pub fn fill(&mut self, p: &PollInfo, mut voters: Vec<PollVoter>) {
        voters.sort_by_cached_key(|v| v.name.to_lowercase());
        let mut rows = Vec::new();
        for (i, (text, _)) in p.options.iter().enumerate() {
            let chose: Vec<&PollVoter> = voters.iter().filter(|v| v.options.contains(&(i as u8))).collect();
            rows.push(Row::Answer(text.clone(), chose.len()));
            rows.extend(chose.into_iter().cloned().map(Row::Person));
        }
        self.rows = Some(rows);
    }
}

fn voters_window(app: &mut VoxaApp, ctx: &egui::Context) {
    let Some(d) = app.dlg.poll_voters.take() else { return };
    let Some(s) = &app.sess else { return };
    let Some(p) = s.polls.get(d.key) else { return };
    let (mut open, mut close, mut refresh) = (true, false, false);
    egui::Window::new(t!("👥 Who voted")).id(egui::Id::unique("poll_voters")).open(&mut open).collapsible(false).resizable(false).default_width(360.0).show_centered(ctx, |ui| {
        ui.label(RichText::new(&p.question).strong());
        ui.add_space(4.0);
        let height = 28.0;
        let max = (ctx.content_rect().height() * 0.6).min(460.0);
        match &d.rows {
            None => {
                ui.spinner();
            }
            Some(rows) => {
                egui::ScrollArea::vertical().max_height(max).auto_shrink([false, true]).show_rows(ui, height, rows.len(), |ui, range| {
                    for row in &rows[range] {
                        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), height), egui::Layout::left_to_right(egui::Align::Center), |ui| match row {
                            Row::Answer(text, n) => {
                                ui.add(egui::Label::new(RichText::new(format!("{n} · {text}")).font(FontId::new(14.0, chat_bold_family()))).truncate());
                            }
                            Row::Person(v) => {
                                ui.add_space(8.0);
                                crate::ui::avatar_small(ui, 20.0, &v.name, &v.uid);
                                ui.add(egui::Label::new(&v.name).truncate());
                            }
                        });
                    }
                });
            }
        }
        ui.separator();
        ui.horizontal(|ui| {
            refresh = ui.add_enabled(d.rows.is_some(), egui::Button::new(t!("⟲ Refresh"))).clicked();
            close = ui.button(t!("Close")).clicked();
        });
    });
    if refresh {
        s.conn.send(C2S::GetPollVoters { channel: d.key.0, id: d.key.1 });
    }
    if open && !close {
        app.dlg.poll_voters = Some(d);
    }
}

/// The windows of polls: starting one, inviting people, who voted.
pub fn windows(app: &mut VoxaApp, ctx: &egui::Context) {
    form_window(app, ctx);
    people_window(app, ctx);
    voters_window(app, ctx);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn poll(id: MessageId, options: &[u32], mine: &[u8]) -> PollInfo {
        PollInfo {
            channel: 1,
            id,
            question: "Dinner?".into(),
            options: options.iter().enumerate().map(|(i, n)| (format!("Answer {i}"), *n)).collect(),
            multiple: true,
            anonymous: false,
            created_uid: "Host".into(),
            created_by: "Host".into(),
            created: 0,
            ends: None,
            closed: false,
            voters: options.iter().sum(),
            mine: mine.to_vec(),
        }
    }

    fn invite(channel: ChannelId, id: MessageId) -> PollInvitation {
        PollInvitation { channel, id, from_uid: "Host".into(), from_name: "Host".into(), sent_at: 0 }
    }

    #[test]
    fn unsent_ticks_stay_until_my_vote_changes() {
        let mut p = Polls::default();
        p.update(vec![poll(5, &[0, 0], &[])]);
        p.ticked.insert((1, 5), vec![0, 1]);
        p.update(vec![poll(5, &[1, 0], &[])]);
        assert_eq!(p.ticked[&(1, 5)], [0, 1], "someone else voted");
        p.update(vec![poll(5, &[2, 1], &[0, 1])]);
        assert!(p.ticked.is_empty());
        // More answers than any Voxa server sends.
        p.update(vec![poll(6, &[0; MAX_POLL_OPTIONS + 1], &[])]);
        assert!(p.get((1, 6)).is_none());
    }

    #[test]
    fn polls_go_with_their_channel_unless_i_am_invited() {
        let mut p = Polls::default();
        p.update(vec![poll(5, &[0, 0], &[]), poll(6, &[0, 0], &[]), poll(7, &[1, 0], &[0]), poll(8, &[0, 0], &[])]);
        p.known.get_mut(&(1, 8)).unwrap().closed = true;
        p.invitations = vec![invite(1, 6), invite(1, 7), invite(1, 8), invite(2, 9)];
        assert_eq!(p.waiting(), 1, "answered, ended and unknown ones do not count");
        assert!(p.awaits_me(&invite(1, 6)));
        p.moved_to(2);
        assert!(p.get((1, 5)).is_none() && p.get((1, 6)).is_some());
        p.retain(|k| k != (1, 6));
        assert!(p.get((1, 6)).is_none());
    }

    #[test]
    fn shares_and_times() {
        assert_eq!([percent(0, 0), percent(1, 3), percent(2, 3), percent(5, 5), percent(9, 5)], [0, 33, 67, 100, 100]);
        assert_eq!([time_left(0), time_left(61), time_left(3600), time_left(90_000)], ["1m", "2m", "1h 0m", "1d 1h"]);
    }

    #[test]
    fn a_form_says_what_is_missing() {
        let mut f = PollForm::new(1);
        assert!(f.missing().unwrap().contains("question"));
        f.draft.question = " Dinner? ".into();
        assert!(f.missing().unwrap().contains("answers"));
        f.draft.options = vec!["Pizza".into(), " pizza ".into(), String::new()];
        assert!(f.missing().unwrap().contains("same"));
        f.draft.options[1] = "Sushi".into();
        assert!(f.missing().is_none());
        assert_eq!(f.finished(), PollDraft { question: "Dinner?".into(), options: vec!["Pizza".into(), "Sushi".into()], secs: Some(86_400), ..Default::default() });
        assert!(RUNS.iter().flatten().all(|s| (MIN_POLL_SECS..=MAX_POLL_SECS).contains(s)));
        let labels: HashSet<&str> = RUNS.iter().map(|s| run_label(*s)).collect();
        assert_eq!(labels.len(), RUNS.len());
    }

    /// Draws the poll `p` (id 5) with a click at `at`; returns what was asked for and where
    /// it was drawn.
    fn draw(ctx: &egui::Context, polls: &mut Polls, rights: Rights, at: Option<egui::Pos2>) -> (Vec<Action>, egui::Rect) {
        let mut out = (Vec::new(), egui::Rect::NOTHING);
        let press = |pressed| egui::Event::PointerButton { pos: at.unwrap_or_default(), button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        let events: Vec<Vec<egui::Event>> = match at {
            Some(pos) => vec![vec![egui::Event::PointerMoved(pos)], vec![press(true)], vec![press(false)]],
            None => vec![vec![]],
        };
        for events in events {
            let input = egui::RawInput { events, screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 500.0))), ..Default::default() };
            let drawn = ctx.run_ui(input, |ui| {
                card(ui, polls, (1, 5), rights, "Me", &mut out.0);
                out.1 = ui.min_rect();
            });
            drawn.drop_without_applying_deltas();
        }
        out
    }

    #[test]
    fn clicking_answers() {
        let ctx = egui::Context::default();
        crate::ui::install_fonts(&ctx);
        let all = Rights { vote: true, end: false, invite: true };
        let mut p = Polls::default();
        let mut one = poll(5, &[1, 0], &[0]);
        one.multiple = false;
        one.ends = Some(now_unix() + 600);
        p.update(vec![one.clone()]);
        let (none, rect) = draw(&ctx, &mut p, all, None);
        assert!(none.is_empty() && rect.width() <= 400.0);
        // Sweep down the card: with one choice, only the other answer sends a vote.
        let sweep = |p: &mut Polls, rights: Rights| -> Vec<Action> {
            let mut asked = Vec::new();
            let mut y = rect.top() + 4.0;
            // Not the buttons at the bottom.
            while y < rect.bottom() - 60.0 {
                asked.extend(draw(&ctx, p, rights, Some(egui::pos2(200.0, y))).0);
                y += 34.0;
            }
            asked
        };
        let asked = sweep(&mut p, all);
        assert!(!asked.is_empty());
        assert!(asked.iter().all(|a| matches!(a, Action::Send(C2S::VotePoll { channel: 1, id: 5, options }) if *options == [1])));
        // Not allowed to vote, or over: nothing to click.
        assert!(sweep(&mut p, Rights { vote: false, ..all }).is_empty());
        one.ends = Some(now_unix() - 1);
        p.update(vec![one.clone()]);
        assert!(sweep(&mut p, all).is_empty());
        // Several answers: they are ticked first and sent together.
        one.ends = None;
        one.multiple = true;
        p.update(vec![one]);
        assert!(sweep(&mut p, all).is_empty());
        assert!(p.ticked.contains_key(&(1, 5)));
    }
}
