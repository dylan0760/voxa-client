use std::collections::{BTreeMap, HashMap, HashSet};
use crate::i18n::{t, tf};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::Instant;

use voxa_proto::*;

use crate::audio::{Playback, Voice, VoiceShared};
use crate::config::{normalize_address, Bookmark, Settings};
use crate::dialogs::Dialogs;
use crate::net::{self, Connection, NetEvent};
use crate::stream::{Streamer, Viewer};
use crate::tray::{RawTray, Tray, TrayCmd};

#[derive(Clone, Debug, PartialEq)]
pub struct ConnectRequest {
    pub address: String,
    pub label: String,
    pub nickname: String,
    pub server_password: String,
    pub default_channel: String,
    pub channel_password: String,
    pub identity: usize,
}

impl ConnectRequest {
    pub fn from_bookmark(b: &Bookmark, default_nick: &str) -> ConnectRequest {
        ConnectRequest {
            address: normalize_address(&b.address),
            label: if b.name.is_empty() { b.address.clone() } else { b.name.clone() },
            nickname: if b.nickname.is_empty() { default_nick.to_string() } else { b.nickname.clone() },
            server_password: b.server_password.clone(),
            default_channel: b.default_channel.clone(),
            channel_password: b.channel_password.clone(),
            identity: b.identity,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChatKey {
    Server,
    Channel,
    /// A direct message conversation (index into `Session::dms`).
    Dm(DmId),
}

pub type DmId = usize;

/// The startup connection to a bookmark and its retries.
pub struct StartupConnect {
    pub bookmark: usize,
    pub attempts: u32,
    pub retry_at: Option<std::time::Instant>,
}

/// The sound of a direct or group message.
const MESSAGE_TONES: &[(f32, u32)] = &[(880.0, 60), (1175.0, 80)];

/// Tries of the startup connection (one every 10 seconds).
const STARTUP_TRIES: u32 = 6;

/// The "Messages" window (like Steam's chat window): direct messages in a window of their
/// own, with the open conversations listed on the left.
#[derive(Default)]
pub struct DmWindow {
    pub open: bool,
    /// The conversation shown.
    pub sel: Option<DmId>,
    /// Its own message box and emoji picker (the main window keeps its own).
    pub input: String,
    pub picker: crate::ui::EmojiPicker,
    /// The window has the keyboard focus (then new messages there are read at once).
    pub focused: bool,
    /// Bring it to the front next frame (you opened a conversation).
    pub focus_now: bool,
    /// Flash its taskbar button next frame (a message arrived).
    pub attention: bool,
    /// The window is minimized (then a new message plays a sound and flashes it).
    pub minimized: bool,
    /// Show it minimized (a message arrived while it was closed: it waits in the taskbar).
    pub show_minimized: bool,
    /// eframe was last told to show it (not while it waits quietly in the taskbar).
    pub egui_shown: bool,
    /// Filter of the people list.
    pub search: String,
    /// Starting a group chat, or adding people to one.
    pub compose: Option<GroupCompose>,
    /// A group chat you just started: shown as soon as the server confirms it.
    pub pending_group: bool,
    /// Renaming the selected group chat (the new name being typed).
    pub rename: Option<String>,
    /// 📞 was picked on someone in the people list: call them (their conversation).
    pub call: Option<DmId>,
    /// Remove from server was picked on someone (uid, nickname).
    pub forget: Option<(String, String)>,
}

/// The "New group chat" / "Add people" form in the Messages window.
#[derive(Default)]
pub struct GroupCompose {
    /// Adding people to this group chat (None: a new one).
    pub invite_to: Option<GroupChatId>,
    pub name: String,
    /// The people ticked (uid, nickname).
    pub picked: Vec<(String, String)>,
}

/// A direct message conversation, kept per person (identity), stored only on this PC.
/// Group chats (servers 1.19.0+) are conversations too: `uid` is `group:<id>`.
pub struct Dm {
    pub uid: String,
    pub name: String,
    pub log: ChatLog,
    /// Shown as a tab.
    pub open: bool,
    /// A group chat: who is in it (None for a direct message).
    pub group: Option<GroupChatInfo>,
    /// A group chat you left (its history stays on this PC).
    pub left: bool,
}

/// The conversation key of a group chat.
pub fn group_uid(id: GroupChatId) -> String {
    format!("group:{id}")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selection {
    Server,
    Channel(ChannelId),
    Client(ClientId),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EventKind {
    Info,
    Good,
    Warn,
    Error,
}

pub enum ChatLine {
    Msg(ChatMessage),
    Event { ts: u64, text: String, kind: EventKind },
}

#[derive(Default)]
pub struct ChatLog {
    pub lines: Vec<ChatLine>,
    pub complete: bool,
    pub unread: usize,
    pub loading: bool,
    /// Messages edited by their author: id -> when (servers 1.15.0+).
    pub edited: HashMap<MessageId, u64>,
}

impl ChatLog {
    pub fn oldest_id(&self) -> Option<MessageId> {
        self.lines.iter().find_map(|l| match l {
            ChatLine::Msg(m) if m.id != 0 => Some(m.id),
            _ => None,
        })
    }

    pub fn merge(&mut self, msgs: Vec<ChatMessage>) {
        let mut have: HashSet<MessageId> = HashSet::new();
        for l in &self.lines {
            if let ChatLine::Msg(m) = l {
                have.insert(m.id);
            }
        }
        for m in msgs {
            if !have.contains(&m.id) {
                self.lines.push(ChatLine::Msg(m));
            }
        }
        // Stored messages are ordered by id; events stay where they are relative to time.
        self.lines.sort_by_key(|l| match l {
            ChatLine::Msg(m) => (m.ts, m.id),
            ChatLine::Event { ts, .. } => (*ts, u64::MAX),
        });
    }
}

pub enum TransferState {
    /// Waiting for a free slot in this transfer direction.
    Queued,
    Waiting,
    Active,
    Done,
    Failed(String),
}

pub struct Transfer {
    pub name: String,
    pub upload: bool,
    pub size: u64,
    pub done: Arc<AtomicU64>,
    pub local: std::path::PathBuf,
    file: Option<PartialDownload>,
    pub state: TransferState,
    pub channel: ChannelId,
    /// Full path on the server (for retries).
    pub remote: String,
    /// Stops the upload pump when the transfer fails or is cancelled.
    pub cancel: Arc<std::sync::atomic::AtomicBool>,
    /// Watchdog: bytes seen at the last progress check and when they changed.
    pub last_done: u64,
    pub last_change: Instant,
    retry_after: Option<Instant>,
}

/// A cancelled or failed transfer never truncates an existing destination.
struct PartialDownload {
    path: std::path::PathBuf,
    file: Option<std::fs::File>,
}
impl PartialDownload {
    fn create(dest: &std::path::Path) -> std::io::Result<Self> {
        let path = dest.with_file_name(format!(".voxa-{:016x}.part", rand::random::<u64>()));
        let file = std::fs::File::create_new(&path)?;
        Ok(Self { path, file: Some(file) })
    }
    fn finish(mut self, dest: &std::path::Path) -> std::io::Result<()> {
        if let Some(file) = self.file.take() {
            file.sync_all()?;
        }
        std::fs::rename(&self.path, dest)
    }
}
impl Drop for PartialDownload {
    fn drop(&mut self) {
        drop(self.file.take());
        let _ = std::fs::remove_file(&self.path);
    }
}

impl Transfer {
    fn new(name: String, upload: bool, size: u64, local: std::path::PathBuf, channel: ChannelId, remote: String) -> Transfer {
        Transfer {
            name,
            upload,
            size,
            done: Arc::new(AtomicU64::new(0)),
            local,
            file: None,
            state: TransferState::Waiting,
            channel,
            remote,
            cancel: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            last_done: 0,
            last_change: Instant::now(),
            retry_after: None,
        }
    }

    pub fn is_running(&self) -> bool {
        matches!(self.state, TransferState::Waiting | TransferState::Active)
    }

    fn fail(&mut self, why: impl Into<String>) {
        self.cancel.store(true, Ordering::Relaxed);
        self.file = None;
        self.state = TransferState::Failed(why.into());
    }
}

/// True if the server version is `min` or newer (feature detection for optional messages).
/// The platform this client reports to servers (shown in the user list and client info).
pub fn client_platform() -> &'static str {
    if cfg!(target_os = "android") {
        "Android"
    } else if cfg!(windows) {
        "Windows"
    } else if cfg!(target_os = "macos") {
        "macOS"
    } else {
        "Linux"
    }
}

pub fn server_at_least(server_version: &str, min: &str) -> bool {
    !voxa_proto::update::is_newer(min, server_version)
}

/// A file or folder name from the server that is safe to create inside a local folder:
/// one plain name, nothing that climbs out (`..`, `\`, `/`, drive letters, streams) and
/// no Windows device names. None if the name must not be used.
pub fn safe_local_name(name: &str) -> Option<&str> {
    let bad_char = |c: char| c.is_control() || "<>:\"/\\|?*".contains(c);
    if name.is_empty() || name == "." || name == ".." || name.chars().any(bad_char) || name.ends_with(['.', ' ']) {
        return None;
    }
    let stem = name.split('.').next().unwrap_or(name).trim_end().to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem[3..].chars().all(|c| c.is_ascii_digit() || "¹²³".contains(c)));
    let mut parts = std::path::Path::new(name).components();
    let single = matches!((parts.next(), parts.next()), (Some(std::path::Component::Normal(_)), None));
    (!device && single).then_some(name)
}

/// Deepest folder level a folder download descends into (a server could otherwise
/// answer with endless sub-folders).
const MAX_DOWNLOAD_DEPTH: usize = 32;

/// No progress for this long marks a transfer as stalled.
const TRANSFER_STALL: std::time::Duration = std::time::Duration::from_secs(60);

pub struct Session {
    pub transfer_limits: Option<voxa_proto::transfers::TransferLimits>,
    pub upload_rate: Arc<voxa_proto::transfers::Rate>,
    upload_server_rate: Arc<voxa_proto::transfers::Rate>,
    pub games: HashMap<ClientId, String>,
    pub blocks: Vec<String>,
    pub server_icon: Option<egui::TextureHandle>,
    pub activity: crate::activity::Detection,
    pub direct: crate::private_media::Media,
    pub conn: Connection,
    pub req: ConnectRequest,
    pub server_addr: Option<SocketAddr>,
    pub voice: Option<Voice>,
    pub streamer: Option<Streamer>,
    pub viewer: Viewer,
    /// Your camera while it is on (video in your channel, servers 1.21.0+).
    pub camera: Option<Streamer>,
    /// Cameras that are on (anyone's; shown for your channel), and their pictures.
    pub cameras: HashMap<ClientId, CameraInfo>,
    pub camera_viewer: Viewer,
    /// When a full picture was last asked of a camera that shows nothing yet.
    pub camera_asked: HashMap<ClientId, Instant>,
    /// The video tile shown large (None: all tiles in a grid).
    pub camera_focus: Option<ClientId>,
    /// A call being started: (conversation, channel name, password); the invite is sent
    /// once the server has put me in the new channel.
    pub pending_call: Option<(DmId, String, String)>,
    /// The channel calendar is shown instead of the chat (servers 1.21.0+).
    pub calendar_open: bool,
    /// Calendars of channels (the one I am in), as the server last sent them.
    pub calendars: HashMap<ChannelId, crate::calendar::CalendarData>,
    pub calendar_asked: Option<ChannelId>,
    pub cal_ui: crate::calendar::CalendarUi,
    /// The server calendar is shown (servers 1.23.0+): a tab seen from any channel.
    pub server_calendar_open: bool,
    pub server_calendar_asked: bool,
    pub server_cal_ui: crate::calendar::CalendarUi,
    pub invitations: Vec<EventInvitation>,
    pub invitation_status: Option<(String, Instant)>,
    /// Events I was already reminded of (calendar, event: each calendar counts its own).
    pub reminded: HashSet<(ChannelId, EventId)>,
    /// Polls (servers 1.33.0+), and invitations to them.
    pub polls: crate::polls::Polls,
    /// Something new for the Inbox, announced next to its button for a moment.
    pub note: Option<crate::inbox::Note>,
    /// Unread messages from last time in conversations that were not opened since.
    pub unread_before: BTreeMap<String, usize>,
    /// The chat of the main window can be seen: not hidden in the tray, minimized, or
    /// behind Home, a calendar or a video.
    pub chat_seen: bool,
    pub welcomed: bool,
    pub me: ClientId,
    pub my_uid: String,
    pub server: Option<ServerInfo>,
    pub channels: BTreeMap<ChannelId, ChannelInfo>,
    pub clients: BTreeMap<ClientId, ClientInfo>,
    pub groups: BTreeMap<GroupId, GroupInfo>,
    pub server_log: ChatLog,
    pub channel_logs: HashMap<ChannelId, ChatLog>,
    /// Direct message conversations of this session (see `Dm`).
    pub dms: Vec<Dm>,
    /// The verified fingerprint of this server: direct messages are stored per server.
    pub server_key: String,
    /// Everyone who has been on the server (servers 1.13.0+), and when it was asked.
    pub people: Vec<Person>,
    pub people_asked: Option<Instant>,
    /// Conversations stored on this PC for this server: (uid, name, last message time).
    pub stored_dms: Vec<(String, String, u64)>,
    /// Your message being edited: (chat, message, new text).
    pub editing: Option<(TextTarget, MessageId, String)>,
    /// Your avatar was compared with the server's after connecting.
    pub avatars_synced: bool,
    /// Waiting for your own picture from the server, to keep it with your identity.
    pub adopt_avatar: bool,
    /// Server-wide options (servers 1.16.0+).
    pub server_options: Option<ServerOptions>,
    /// Accounts (servers 1.25.0+): the rules, my account here, and whether this device's
    /// remembered sign-in was tried / the account page was shown by itself.
    pub account_policy: Option<AccountPolicy>,
    pub account: Option<AccountState>,
    /// Server name while the connection is waiting for account verification, before Welcome.
    pub signing_in: Option<String>,
    pub account_resumed: bool,
    pub account_prompted: bool,
    /// Adding an authenticator app: (secret, otpauth link); recovery codes to show once.
    pub mfa_setup: Option<(String, String)>,
    pub recovery_codes: Option<Vec<String>>,
    /// Which server groups do not see which channels (for people who edit channels).
    pub hidden_channels: HashMap<ChannelId, Vec<GroupId>>,
    /// "View as" (servers 1.30.0+): the server groups I preview the server as.
    pub view_as: Option<Vec<GroupId>>,
    /// Bans of the ban list that include hardware.
    pub hw_bans: HashSet<u64>,
    /// You were set away by Voxa (idle), so coming back clears it.
    pub auto_away: bool,
    /// Presences of others that are not plain online (servers 1.17.0+).
    pub presences: HashMap<ClientId, Presence>,
    /// Direct messages in their own window (Options ▸ Application).
    pub dm_win: DmWindow,
    /// The Server tab's history was asked for.
    pub server_history_asked: bool,
    pub tab: ChatKey,
    pub selected: Selection,
    pub watching: HashSet<ClientId>,
    pub bulk_ready: bool,
    pub transfers: BTreeMap<u32, Transfer>,
    pub next_transfer: u32,
    pub collapsed: HashSet<ChannelId>,
    pub tcp_ping: u32,
    pub connected_at: Instant,
    /// File browser limits from the server (1.3.0+); None if unknown.
    pub file_limits: Option<FileLimits>,
    /// My personal permissions on top of my groups (servers 1.4.0+).
    pub extra_perms: u64,
    /// Folder downloads waiting for their server listing: (channel, remote dir) -> local dir.
    pub pending_downloads: HashMap<(ChannelId, String), std::path::PathBuf>,
    /// Images posted in this server's chats (servers 1.5.0+).
    pub images: crate::chat_images::ChatImages,
    /// GIF search on this server and the GIF picker (1.35.0+).
    pub gif: crate::gifs::GifState,
    /// Pinned messages per chat (servers 1.8.0+), most recently pinned first.
    pub pins: HashMap<TextTarget, Vec<PinnedMessage>>,
    /// The pinned messages list above the chat is expanded.
    pub pins_open: bool,
    /// Screen shares (and the video player) shown above the chat.
    pub stage: Stage,
}

/// Something shown on the stage above the chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageItem {
    Stream(ClientId),
    Player,
}

/// Which screen shares are open. Streams in my channel open by themselves (unless that
/// is turned off); one is shown at a time with tabs to switch, or all side by side.
#[derive(Default)]
pub struct Stage {
    pub selected: Option<StageItem>,
    pub side_by_side: bool,
    /// Streams I closed (they stay closed until they end or I open them again).
    pub dismissed: HashSet<ClientId>,
    /// Streams I opened myself (needed when automatic opening is off).
    pub opened: HashSet<ClientId>,
    /// Streams seen last frame (a new one is brought to the front).
    known: HashSet<ClientId>,
}

impl Session {
    pub fn block_button(&self, ui: &mut egui::Ui, uid: &str) -> bool {
        let blocked = self.blocks.iter().any(|u| u == uid);
        if ui.button(if blocked { t!("Unblock DMs") } else { t!("Block DMs") }).clicked() {
            self.conn.send(C2S::BlockDm { uid: uid.to_owned(), block: !blocked });
            true
        } else {
            false
        }
    }
    /// Numeric IDs belong to one connection; restore local controls from the person's identity.
    fn bind_playback(&self, playback: &mut Playback, settings: &Settings, c: &ClientInfo) {
        playback.forget(c.id);
        if let Some(&vol) = settings.client_volumes.get(&c.uid) {
            playback.volumes.insert(c.id, vol);
        }
        playback.set_ducked(c.id, c.id != self.me && settings.ducks_user(&self.server_key, &c.uid));
    }

    pub fn me(&self) -> Option<&ClientInfo> {
        self.clients.get(&self.me)
    }

    pub fn my_channel(&self) -> ChannelId {
        self.me().map(|c| c.channel).unwrap_or(0)
    }

    pub fn group_name(&self, g: GroupId) -> String {
        self.groups.get(&g).map(|g| g.name.clone()).unwrap_or_else(|| format!("#{g}"))
    }

    pub fn server_perms_of(&self, c: &ClientInfo) -> u64 {
        // Previewing the server as some groups: exactly what they give.
        if let (true, Some(v)) = (c.id == self.me, &self.view_as) {
            return v.iter().filter_map(|g| self.groups.get(g)).fold(0, |a, g| a | g.perms);
        }
        self.real_server_perms_of(c)
    }

    /// My server permissions without "View as" (what I may preview).
    pub fn real_server_perms_of(&self, c: &ClientInfo) -> u64 {
        // Until I sign in to my account (when the server wants it): only Guest's.
        if c.id == self.me && self.account_limited() {
            return self.groups.get(&GUEST_GROUP).map(|g| g.perms).unwrap_or(0);
        }
        let own = if c.id == self.me { self.extra_perms } else { 0 };
        c.server_groups.iter().filter_map(|g| self.groups.get(g)).fold(own, |a, g| a | g.perms)
    }

    /// Permission check for a chat: server chat uses server-wide permissions only,
    /// channel chat also the channel group (same rules as the server).
    pub fn chat_perm(&self, target: TextTarget, bit: u64) -> bool {
        let Some(me) = self.me() else { return false };
        match target {
            TextTarget::Server => self.server_perms_of(me) & bit == bit,
            TextTarget::Channel(_) => self.perms() & bit == bit,
            TextTarget::Private(_) | TextTarget::Group(_) => false,
        }
    }

    pub fn queue_upload(&mut self, channel: ChannelId, dir: &str, local: std::path::PathBuf) {
        let name = local.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let path = if dir.is_empty() { name.clone() } else { format!("{dir}/{name}") };
        let size = std::fs::metadata(&local).map(|m| m.len()).unwrap_or(0);
        let mut t = Transfer::new(name, true, size, local, channel, path);
        t.state = TransferState::Queued;
        let id = self.next_transfer;
        self.next_transfer += 1;
        self.transfers.insert(id, t);
    }

    pub fn queue_download(&mut self, channel: ChannelId, remote: String, local: std::path::PathBuf) {
        let name = remote.rsplit('/').next().unwrap_or(&remote).to_string();
        let mut t = Transfer::new(name, false, 0, local, channel, remote);
        t.state = TransferState::Queued;
        let id = self.next_transfer;
        self.next_transfer += 1;
        self.transfers.insert(id, t);
    }

    /// Screen shares on the stage: my own preview first, then the streams of my channel
    /// that are open (automatically, or because I opened them).
    pub fn stage_streams(&self, auto: bool) -> Vec<ClientId> {
        let mut v = Vec::new();
        if self.streamer.is_some() {
            v.push(self.me);
        }
        let ch = self.my_channel();
        let mut others: Vec<ClientId> = self
            .clients
            .values()
            .filter(|c| c.id != self.me && c.channel == ch && c.streaming.is_some())
            .filter(|c| if auto { !self.stage.dismissed.contains(&c.id) } else { self.stage.opened.contains(&c.id) })
            .map(|c| c.id)
            .collect();
        others.sort();
        v.extend(others);
        v
    }

    /// The conversation with `uid` (loading its stored history), opened as a tab.
    pub fn dm_open(&mut self, uid: &str, name: &str) -> DmId {
        if let Some(i) = self.dms.iter().position(|d| d.uid == uid) {
            let d = &mut self.dms[i];
            if !name.is_empty() {
                d.name = name.to_string();
            }
            d.open = true;
            return i;
        }
        let stored = crate::dm_store::load(&self.server_key, uid);
        let mut log = ChatLog { complete: true, ..Default::default() };
        let mut known = String::new();
        if let Some(st) = stored {
            known = st.name;
            log.lines = st.messages.into_iter().map(ChatLine::Msg).collect();
        }
        log.unread = self.unread_before.remove(uid).unwrap_or(0).min(log.lines.len());
        let name = if name.is_empty() { known } else { name.to_string() };
        self.dms.push(Dm { uid: uid.to_string(), name, log, open: true, group: None, left: false });
        self.dms.len() - 1
    }

    /// The conversation of a group chat (made, with its stored history, if new). `open`
    /// also shows it in the list.
    pub fn group_conv(&mut self, info: GroupChatInfo, open: bool) -> DmId {
        let uid = group_uid(info.id);
        let i = match self.dms.iter().position(|d| d.uid == uid) {
            Some(i) => i,
            None => {
                let i = self.dm_open(&uid, &info.name);
                self.dms[i].open = false;
                i
            }
        };
        let d = &mut self.dms[i];
        d.name = info.name.clone();
        d.group = Some(info);
        d.left = false;
        d.open |= open;
        i
    }

    /// A direct or group message arrived in conversation `id`: counts it as unread unless
    /// you are looking at it, and with the Messages window (`popped`) brings that up like
    /// Windows does: minimized and flashing in the taskbar, never in front of your game.
    /// Returns whether to play the message sound: only when the window is minimized or
    /// not open (with chat tabs: unless the conversation is the open tab).
    pub fn dm_arrived(&mut self, id: DmId, from_me: bool, popped: bool, busy: bool) -> bool {
        let w = &self.dm_win;
        let visible = w.open && !w.minimized;
        // With chat tabs, the open tab only counts as read while it can be seen.
        let viewing = if popped { visible && w.sel == Some(id) } else { self.chat_seen && self.tab == ChatKey::Dm(id) };
        if !viewing {
            if let Some(d) = self.dms.get_mut(id) {
                d.log.unread += 1;
                self.save_unread();
            }
        }
        let w = &mut self.dm_win;
        if from_me {
            return false;
        }
        if !popped {
            return !viewing;
        }
        if busy || visible {
            return false;
        }
        if !w.open {
            w.open = true;
            w.show_minimized = true;
            w.sel = Some(id);
        } else if w.sel.is_none() {
            w.sel = Some(id);
        }
        w.attention = true;
        true
    }

    /// The group chat with this id, if you know it.
    pub fn group_index(&self, id: GroupChatId) -> Option<DmId> {
        let uid = group_uid(id);
        self.dms.iter().position(|d| d.uid == uid)
    }

    /// Pictures and GIFs can be sent in this conversation. For someone who is offline they
    /// wait on the server, like messages (servers 1.33.0+).
    pub fn dm_takes_images(&self, id: DmId) -> bool {
        match self.dms.get(id) {
            Some(d) if d.group.is_some() => self.supports("1.19.0") && !d.left,
            Some(_) => self.dm_online(id).is_some() || self.supports("1.33.0"),
            None => false,
        }
    }

    /// What an identity is playing, from whichever of its sessions reports it.
    pub fn game_of(&self, uid: &str) -> Option<&String> {
        self.clients.values().filter(|c| c.uid == uid).find_map(|c| self.games.get(&c.id))
    }

    /// The session id of the person in a conversation, if they are online.
    pub fn dm_online(&self, id: DmId) -> Option<ClientId> {
        let uid = &self.dms.get(id)?.uid;
        // Someone on both the desktop and the web page: the desktop client gets the message
        // (map order is random, so without this it could go either way).
        let mut on: Vec<&ClientInfo> = self.clients.values().filter(|c| &c.uid == uid && c.id != self.me).collect();
        on.sort_by_key(|c| (c.platform == "Web", c.id));
        on.first().map(|c| c.id)
    }

    pub fn dm_name(&self, id: DmId) -> String {
        if self.dms.get(id).is_some_and(|d| d.group.is_some()) {
            return self.dms[id].name.clone();
        }
        match self.dm_online(id) {
            Some(c) => self.client_name(c),
            None => self.dms.get(id).map(|d| d.name.clone()).unwrap_or_default(),
        }
    }

    /// The chat target of a conversation: the group chat, or the person when online.
    pub fn dm_target(&self, id: DmId) -> TextTarget {
        match self.dms.get(id).and_then(|d| d.group.as_ref()) {
            Some(g) => TextTarget::Group(g.id),
            None => TextTarget::Private(self.dm_online(id).unwrap_or(0)),
        }
    }

    /// Adds a message to a conversation (with a local id, for deleting) and saves it.
    pub fn dm_push(&mut self, id: DmId, mut m: ChatMessage) {
        let Some(d) = self.dms.get_mut(id) else { return };
        m.id = d.log.lines.iter().filter_map(|l| if let ChatLine::Msg(x) = l { Some(x.id) } else { None }).max().unwrap_or(0) + 1;
        d.log.lines.push(ChatLine::Msg(m));
        self.dm_save(id);
    }

    /// Writes a conversation to this PC (encrypted).
    /// The stored chat log of a channel or the server chat.
    pub fn log_for(&mut self, target: TextTarget) -> Option<&mut ChatLog> {
        match target {
            TextTarget::Server => Some(&mut self.server_log),
            TextTarget::Channel(ch) => self.channel_logs.get_mut(&ch),
            TextTarget::Private(_) | TextTarget::Group(_) => None,
        }
    }

    pub fn dm_save(&self, id: DmId) {
        let Some(d) = self.dms.get(id) else { return };
        let messages = d.log.lines.iter().filter_map(|l| if let ChatLine::Msg(m) = l { Some(m.clone()) } else { None }).collect();
        crate::dm_store::save(&self.server_key, &crate::dm_store::StoredDm { uid: d.uid.clone(), name: d.name.clone(), messages });
    }

    /// Asks for the pinned messages of a chat (servers 1.8.0+).
    pub fn fetch_pins(&self, target: TextTarget) {
        if self.supports("1.8.0") && !matches!(target, TextTarget::Private(_)) {
            self.conn.send(C2S::GetPins(target));
        }
    }

    /// True if the connected server is at least min (for optional newer messages).
    pub fn supports(&self, min: &str) -> bool {
        self.server.as_ref().map(|i| server_at_least(&i.version, min)).unwrap_or(false)
    }

    /// Best-effort client side view of my permissions (the server enforces).
    /// The server limits me to Guest permissions until I sign in (accounts, 1.25.0+).
    pub fn account_limited(&self) -> bool {
        match &self.account {
            Some(a) => a.limited,
            // Servers with accounts send them right after Welcome. Until then assume Guest
            // rights, so nothing is asked for that the server would refuse ("Insufficient
            // permissions" while a remembered device is still signing in).
            None => self.welcomed && self.server.as_ref().is_some_and(|i| server_at_least(&i.version, ACCOUNTS_SERVER)),
        }
    }

    pub fn perms(&self) -> u64 {
        let Some(me) = self.me() else { return 0 };
        if self.account_limited() && self.view_as.is_none() {
            return self.server_perms_of(me);
        }
        // Viewing as groups: the server's default channel group, like the server does.
        let cg = match (&self.view_as, &self.server) {
            (Some(_), Some(i)) => i.default_channel_group,
            _ => me.channel_group,
        };
        self.server_perms_of(me) | self.groups.get(&cg).map(|g| g.perms).unwrap_or(0)
    }

    pub fn has(&self, bit: u64) -> bool {
        self.perms() & bit == bit
    }

    pub fn real_talk_power(&self, c: &ClientInfo) -> i32 {
        if c.id == self.me && self.account_limited() {
            return self.groups.get(&GUEST_GROUP).map(|g| g.talk_power).unwrap_or(0);
        }
        c.server_groups
            .iter()
            .chain(std::iter::once(&c.channel_group))
            .filter_map(|g| self.groups.get(g))
            .map(|g| g.talk_power)
            .max()
            .unwrap_or(0)
    }

    pub fn talk_power(&self, c: &ClientInfo) -> i32 {
        let real = self.real_talk_power(c);
        if let (true, Some(v)) = (c.id == self.me, &self.view_as) {
            let def_cg = self.server.as_ref().map(|i| i.default_channel_group).unwrap_or(c.channel_group);
            let p = v.iter().chain(std::iter::once(&def_cg)).filter_map(|g| self.groups.get(g)).map(|g| g.talk_power).max().unwrap_or(0);
            return p.min(real);
        }
        real
    }

    pub fn can_talk(&self, c: &ClientInfo) -> bool {
        let needed = self.channels.get(&c.channel).map(|ch| ch.needed_talk_power).unwrap_or(0);
        c.is_talker || self.talk_power(c) >= needed
    }

    pub fn real_join_power(&self, c: &ClientInfo) -> i32 {
        if c.id == self.me && self.account_limited() {
            return self.groups.get(&GUEST_GROUP).map(|g| g.join_power).unwrap_or(0);
        }
        c.server_groups
            .iter()
            .chain(std::iter::once(&c.channel_group))
            .filter_map(|g| self.groups.get(g))
            .map(|g| g.join_power)
            .max()
            .unwrap_or(0)
    }

    pub fn join_power(&self, c: &ClientInfo) -> i32 {
        let real = self.real_join_power(c);
        if let (true, Some(v)) = (c.id == self.me, &self.view_as) {
            let def_cg = self.server.as_ref().map(|i| i.default_channel_group).unwrap_or(c.channel_group);
            let p = v.iter().chain(std::iter::once(&def_cg)).filter_map(|g| self.groups.get(g)).map(|g| g.join_power).max().unwrap_or(0);
            return p.min(real);
        }
        real
    }

    /// Client-side estimate of whether I may enter a channel (the server decides).
    pub fn can_join(&self, ch: &ChannelInfo) -> bool {
        let Some(me) = self.me() else { return false };
        if me.channel == ch.id {
            return true;
        }
        let perms = self.perms();
        perms & perm::CHANNEL_JOIN != 0
            && (ch.needed_join_power <= 0 || perms & perm::CHANNEL_JOIN_IGNORE_POWER != 0 || self.join_power(me) >= ch.needed_join_power)
    }

    pub fn clients_in(&self, ch: ChannelId) -> Vec<&ClientInfo> {
        let mut v: Vec<&ClientInfo> = self.clients.values().filter(|c| c.channel == ch).collect();
        v.sort_by(|a, b| {
            self.talk_power(b).cmp(&self.talk_power(a)).then(a.nickname.to_lowercase().cmp(&b.nickname.to_lowercase()))
        });
        v
    }

    pub fn children(&self, parent: Option<ChannelId>) -> Vec<&ChannelInfo> {
        let mut v: Vec<&ChannelInfo> = self.channels.values().filter(|c| c.parent == parent).collect();
        v.sort_by_key(|c| (c.sort, c.id));
        v
    }

    pub fn channel_path(&self, id: ChannelId) -> String {
        let mut parts = Vec::new();
        let mut cur = self.channels.get(&id);
        while let Some(c) = cur {
            // A server could send channels that are each other's parent.
            if parts.len() >= 64 {
                break;
            }
            parts.push(c.name.clone());
            cur = c.parent.and_then(|p| self.channels.get(&p));
        }
        parts.reverse();
        parts.join("/")
    }

    pub fn client_name(&self, id: ClientId) -> String {
        self.clients
            .get(&id)
            .map(|c| c.nickname.clone())
            .unwrap_or_else(|| tf!("Client {id}"; id = id))
    }

    pub fn log(&mut self, kind: EventKind, text: impl Into<String>) {
        self.server_log.lines.push(ChatLine::Event { ts: now_unix(), text: text.into(), kind });
    }

    /// May you see the Server tab's events (servers 1.20.0+: "See server events")? Without
    /// it the tab shows the welcome message. Older servers show them to everyone.
    pub fn sees_server_events(&self) -> bool {
        if !self.supports("1.20.0") {
            return true;
        }
        self.me().map(|m| self.server_perms_of(m) & perm::SERVER_EVENTS != 0).unwrap_or(false)
    }

    /// The channel I am in has a calendar I may see (servers 1.21.0+).
    pub fn sees_calendar(&self) -> bool {
        self.supports("1.21.0") && self.my_channel() != NO_CHANNEL && self.perms() & perm::CALENDAR_VIEW != 0
    }

    /// My server-wide permissions: those of my server groups and my own (e.g. for the
    /// server calendar).
    pub fn my_server_perms(&self) -> u64 {
        self.me().map(|m| self.server_perms_of(m)).unwrap_or(0)
    }

    /// The server calendar is there and I may see it (servers 1.23.0+).
    pub fn sees_server_calendar(&self) -> bool {
        self.supports("1.23.0") && self.my_server_perms() & perm::CALENDAR_VIEW != 0
    }

    /// Channels one can meet in (not separators), in the order of the channel list, with
    /// their names.
    pub fn channel_choices(&self) -> Vec<(ChannelId, String)> {
        let mut out = Vec::new();
        fn walk(s: &Session, parent: Option<ChannelId>, depth: usize, out: &mut Vec<(ChannelId, String)>) {
            let mut kids: Vec<&ChannelInfo> = s.channels.values().filter(|c| c.parent == parent).collect();
            kids.sort_by_key(|c| (c.sort, c.id));
            for c in kids {
                if voxa_proto::spacer(&c.name).is_none() {
                    out.push((c.id, format!("{}{}", "   ".repeat(depth), c.name)));
                }
                if depth < 16 {
                    walk(s, Some(c.id), depth + 1, out);
                }
            }
        }
        walk(self, None, 0, &mut out);
        out
    }

    /// Asks for my channel's calendar (once per channel) and the server calendar, and
    /// reminds me of events I go to that start in the next 10 minutes. Returns the reminders.
    pub fn calendar_tick(&mut self) -> Vec<String> {
        if !self.welcomed {
            return Vec::new();
        }
        let ch = self.my_channel();
        let mut watched = Vec::new();
        if self.sees_calendar() {
            if self.calendar_asked != Some(ch) {
                self.calendar_asked = Some(ch);
                self.conn.send(C2S::GetCalendar(ch));
            }
            watched.push(ch);
        } else {
            self.calendar_open = false;
            self.calendar_asked = None;
            if ch != NO_CHANNEL {
                self.calendars.remove(&ch);
            }
        }
        if self.sees_server_calendar() {
            if !self.server_calendar_asked {
                self.server_calendar_asked = true;
                self.conn.send(C2S::GetCalendar(SERVER_CALENDAR));
            }
            watched.push(SERVER_CALENDAR);
        } else {
            self.server_calendar_open = false;
            self.server_calendar_asked = false;
            self.calendars.remove(&SERVER_CALENDAR);
        }
        let now = now_unix();
        let mut out = Vec::new();
        for c in watched {
            let Some(cal) = self.calendars.get(&c) else { continue };
            for e in &cal.events {
                let mine = e.rsvps.iter().any(|r| r.uid == self.my_uid && r.answer == RsvpAnswer::Going);
                if mine && e.start > now && e.start - now <= 600 && !self.reminded.contains(&(c, e.id)) {
                    self.reminded.insert((c, e.id));
                    out.push(tf!("Starting soon ({}): {}", crate::calendar::when(e.start), e.title));
                }
            }
        }
        out
    }

    /// Fetches the Server tab's history once you may see it (also when an admin gives you
    /// the permission later; personal permissions arrive after Welcome).
    pub fn server_events(&mut self) {
        if self.welcomed && !self.server_history_asked && self.sees_server_events() {
            self.server_history_asked = true;
            self.conn.send(C2S::FetchHistory { target: TextTarget::Server, before: None, limit: 50 });
            self.fetch_pins(TextTarget::Server);
        }
    }
}

/// Someone joins / leaves your channel: a rising and a falling pair of notes.
const JOIN_TONES: &[(f32, u32)] = &[(523.0, 70), (784.0, 90)];
const LEAVE_TONES: &[(f32, u32)] = &[(784.0, 70), (523.0, 90)];
/// The away message Voxa sets when you are idle (cleared when you come back).
pub const AUTO_AWAY: &str = "Away (idle)";

pub struct VoxaApp {
    pub rt: tokio::runtime::Runtime,
    pub settings: Settings,
    pub events_rx: Receiver<NetEvent>,
    pub sess: Option<Session>,
    pub dlg: Dialogs,
    pub voice_shared: Arc<VoiceShared>,
    pub last_request: Option<ConnectRequest>,
    pub textures: HashMap<ClientId, (egui::TextureHandle, u64)>,
    pub rail_icons: HashMap<String, Option<egui::TextureHandle>>,
    /// Pictures of the cameras shown (video calls).
    pub camera_textures: HashMap<ClientId, (egui::TextureHandle, u64)>,
    pub chat_input: String,
    pub offline_log: ChatLog,
    pub ctx: egui::Context,
    pub actions: Vec<crate::ui::Action>,
    pub fullscreen_stream: Option<ClientId>,
    /// The stream in ullscreen_stream covers the whole monitor (window full screen).
    pub screen_fullscreen: bool,
    /// Debug builds: the VOXA_DEBUG_OPEN hook already ran.
    #[allow(dead_code)]
    debug_done: bool,
    pub home: bool,
    pub show_members: bool,
    /// Phones (Android): the side panel slid over the chat, like Discord (channels on the
    /// left, info / people on the right).
    pub mobile_drawer: crate::ui::Drawer,
    /// Where the Inbox button was drawn: the Inbox opens next to it.
    pub inbox_button: egui::Rect,
    /// Phones: what the last frame had, to follow along (joining a channel or opening a
    /// conversation shows its chat; picking someone shows their info).
    pub mobile_seen: Option<(ChannelId, ChatKey, Selection)>,
    /// Phones: the swipe in progress already opened / closed a panel.
    pub mobile_swiped: bool,
    /// Android: long press as right-click, the clipboard and the text editing bar.
    #[cfg(target_os = "android")]
    pub touch: crate::mobile::Touch,
    /// Android: Voxa is not on screen (another app is, or the screen is off). Nobody sees
    /// video then, so none is received or sent.
    pub background: bool,
    /// The right panel shows the People list instead of the info.
    pub people_view: bool,
    pub people_search: String,
    pub tray: Option<Tray>,
    pub tray_rx: Receiver<RawTray>,
    /// Set by "Quit" so the close request is not turned into hide-to-tray.
    pub quitting: bool,
    pub hidden: bool,
    pub want_show: bool,
    /// Started in the tray: frames left in which the window is hidden again (eframe shows
    /// the window after its first frame no matter what).
    pub hide_frames: u8,
    /// Creating the Messages window failed (eframe cannot create windows in the frames it
    /// runs while the main window is hidden): try again once the main window is visible.
    pub dm_create_blocked: bool,
    /// Connecting to the "connect when Voxa starts" bookmark (retried while the network or
    /// the server is not up yet, e.g. right after signing in to Windows).
    pub startup_connect: Option<StartupConnect>,
    pub updater: crate::updater::Updater,
    update_notified: bool,
    pub emoji: crate::ui::EmojiPicker,
    /// YouTube link previews (shared by all servers).
    pub previews: crate::links::Previews,
    /// In-client video player.
    pub player: crate::player::Player,
    pub hotkeys: crate::hotkeys::Hotkeys,
    /// "What's new" window (shown once after an update, or from About).
    pub whats_new: Option<crate::updater::WhatsNew>,
    hotkey_rx: Receiver<crate::hotkeys::HotkeyAction>,
    /// Title last sent to the window. Viewport commands request a repaint, so sending
    /// it every frame would redraw the window nonstop.
    pub window_title: String,
    /// Start of the previous frame (frame rate limit).
    last_frame: Option<std::time::Instant>,
    /// Debug builds with VOXA_FPS_LOG: frames counted in the current second.
    fps_count: (std::time::Instant, u32),
}

/// Started with Windows (`--tray`): begin hidden in the system tray.
pub fn started_in_tray() -> bool {
    std::env::args().any(|a| a == crate::autostart::TRAY_ARG)
}

/// GitHub repository the client updates from. Forks can override it at build time
/// with the `VOXA_UPDATE_REPO` environment variable.
pub const UPDATE_REPO: &str = match option_env!("VOXA_UPDATE_REPO") {
    Some(r) => r,
    None => "dylan0760/voxa-client",
};

/// The installer of this Voxa in a release: the MSI on Windows, the APK on Android.
fn is_client_msi(name: &str) -> bool {
    let kind = if cfg!(target_os = "android") { name.ends_with(".apk") } else { name.ends_with("-x64.msi") };
    name.starts_with("Voxa-") && !name.starts_with("Voxa-Server") && kind
}

impl VoxaApp {
    pub fn new(cc: &eframe::CreationContext<'_>, inst: Option<crate::instance::Instance>) -> VoxaApp {
        let settings = Settings::load();
        #[cfg(windows)]
        crate::msgwin::remember_main(cc);
        // The language first: the fonts follow it.
        crate::i18n::apply(&crate::i18n::chosen(settings.language.as_deref()), &cc.egui_ctx);
        crate::ui::apply_style(&cc.egui_ctx, &settings);
        voxa_proto::motion::install(&cc.egui_ctx);
        let (tray_tx, tray_rx) = std::sync::mpsc::channel();
        crate::tray::install_handlers(tray_tx.clone(), cc.egui_ctx.clone());
        if let Some(inst) = inst {
            let ctx = cc.egui_ctx.clone();
            let tx = std::sync::Mutex::new(tray_tx);
            crate::instance::listen(inst, move || {
                let _ = tx.lock().unwrap().send(RawTray::Activate);
                ctx.request_repaint();
            });
        }
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().expect("runtime");
        let voice_shared = VoiceShared::new(settings.audio.clone());
        *voice_shared.ctx.lock() = Some(cc.egui_ctx.clone());
        let (hk_tx, hotkey_rx) = std::sync::mpsc::channel();
        let hotkeys = crate::hotkeys::Hotkeys::start(settings.hotkeys.clone(), hk_tx, cc.egui_ctx.clone(), voice_shared.clone());
        let mut app = VoxaApp {
            rt,
            settings,
            events_rx: std::sync::mpsc::channel().1,
            sess: None,
            dlg: Dialogs::default(),
            voice_shared,
            last_request: None,
            textures: HashMap::new(),
            rail_icons: HashMap::new(),
            camera_textures: HashMap::new(),
            chat_input: String::new(),
            offline_log: ChatLog::default(),
            ctx: cc.egui_ctx.clone(),
            actions: Vec::new(),
            fullscreen_stream: None,
            screen_fullscreen: false,
            debug_done: false,
            home: false,
            show_members: true,
            mobile_drawer: Default::default(),
            inbox_button: egui::Rect::ZERO,
            mobile_seen: None,
            mobile_swiped: false,
            #[cfg(target_os = "android")]
            touch: Default::default(),
            background: false,
            people_view: false,
            people_search: String::new(),
            tray: None,
            tray_rx,
            quitting: false,
            hidden: false,
            want_show: false,
            hide_frames: if started_in_tray() { 3 } else { 0 },
            dm_create_blocked: false,
            startup_connect: None,
            updater: crate::updater::Updater::new(UPDATE_REPO, is_client_msi, cc.egui_ctx.clone()).with_notes_dir(crate::config::config_dir()),
            update_notified: false,
            emoji: Default::default(),
            previews: Default::default(),
            player: Default::default(),
            hotkeys,
            hotkey_rx,
            whats_new: None,
            window_title: "Voxa".to_string(),
            last_frame: None,
            fps_count: (std::time::Instant::now(), 0),
        };
        // First start of a new version: show its change log (not on a fresh install).
        if app.settings.last_seen_version != APP_VERSION {
            // Not after going back to an older version.
            let seen = &app.settings.last_seen_version;
            if !app.settings.fresh && (seen.is_empty() || voxa_proto::update::is_newer(APP_VERSION, seen)) {
                app.show_whats_new();
            }
            app.settings.last_seen_version = APP_VERSION.to_string();
            app.settings.save();
        }
        app.offline_log.lines.push(ChatLine::Event {
            ts: now_unix(),
            text: "Select a bookmark or click Connect to join a server.".into(),
            kind: EventKind::Info,
        });
        // Started with Windows: the window stays hidden (ensure_tray shows it if there is
        // no tray icon to open it from).
        app.hidden = started_in_tray();
        app.ensure_tray();
        // The bookmark marked "Connect when Voxa starts" (a link on the command line wins).
        if crate::link_arg().is_none() {
            if let Some(i) = app.settings.bookmarks.iter().position(|b| b.connect_on_startup) {
                app.startup_connect = Some(StartupConnect { bookmark: i, attempts: 1, retry_at: None });
                app.connect_bookmark(i);
            }
        }
        if let Some(link) = crate::link_arg() {
            app.open_link_request(link);
        }
        app
    }

    /// Debug builds only, for automated UI checks once connected:
    /// VOXA_DEBUG_OPEN=share opens the share picker, =share-start shares the first screen,
    /// =play:<youtube id> starts the video player.
    #[cfg(debug_assertions)]
    fn debug_hooks(&mut self) {
        let Ok(what) = std::env::var("VOXA_DEBUG_OPEN") else { return };
        let ready = self.sess.as_ref().map(|s| s.welcomed && s.bulk_ready).unwrap_or(false);
        if self.debug_done || !ready {
            return;
        }
        self.debug_done = true;
        match what.as_str() {
            "share" => crate::ui::apply(self, crate::ui::Action::ShareScreen),
            "people" => crate::ui::apply(self, crate::ui::Action::People),
            // Answers in the Messages window once a conversation is shown there (the same
            // action its Send button makes).
            "reply-dm" => {
                let sel = self.sess.as_ref().and_then(|s| s.dm_win.sel.filter(|_| s.dm_win.open).map(|id| (id, s.dm_online(id))));
                match sel {
                    Some((id, Some(client))) => {
                        let send = crate::ui::Action::Send(C2S::SendText { target: TextTarget::Private(client), text: "Sure, see you at 8!".into() });
                        crate::ui::apply(self, crate::ui::Action::InDm(id, Box::new(send)));
                    }
                    _ => self.debug_done = false,
                }
            }
            // The Messages window with the people list (as from the tray menu).
            "people-window" => self.show_people(),
            // Turns the camera on (waits until connected and the video connection is ready).
            "camera-on" => match &self.sess {
                Some(s) if s.welcomed && s.bulk_ready => self.actions.push(crate::ui::Action::ToggleCamera),
                _ => self.debug_done = false,
            },
            // Server Groups with a permission search typed in (VOXA_PERM_SEARCH).
            // Options ▸ Application ▸ Themes (for screenshots).
            "themes" => {
                crate::ui::apply(self, crate::ui::Action::Dialog(crate::dialogs::Open::Options));
                if let Some(d) = &mut self.dlg.options {
                    d.tab = 4;
                    d.app_tab = 1;
                }
            }
            // Options ▸ Application (the language list; for screenshots).
            "options-app" => {
                crate::ui::apply(self, crate::ui::Action::Dialog(crate::dialogs::Open::Options));
                if let Some(d) = &mut self.dlg.options {
                    d.tab = 4;
                    d.app_tab = 0;
                }
            }
            // Channel chat with the emoji picker open (for screenshots).
            "emoji" => match &mut self.sess {
                Some(s) if s.welcomed => {
                    s.tab = crate::app::ChatKey::Channel;
                    self.emoji.open = true;
                    self.emoji.category = 0;
                }
                _ => self.debug_done = false,
            },
            // "View as" Guest with its bar, and the View As window (VOXA_PRIVKEY makes me an
            // admin first; for screenshots).
            "view-as" => {
                static STEP: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
                use std::sync::atomic::Ordering::Relaxed;
                self.debug_done = false;
                let Some(s) = &mut self.sess else { return };
                if !s.welcomed || s.groups.is_empty() {
                    return;
                }
                match STEP.load(Relaxed) {
                    0 => {
                        if let Ok(k) = std::env::var("VOXA_PRIVKEY") {
                            s.conn.send(C2S::UsePrivilegeKey(k));
                        }
                        STEP.store(1, Relaxed);
                    }
                    1 if s.my_server_perms() & perm::GROUP_MANAGE != 0 => {
                        s.conn.send(C2S::ViewAs(Some(vec![GUEST_GROUP])));
                        STEP.store(2, Relaxed);
                    }
                    2 if s.view_as.is_some() => {
                        crate::ui::apply(self, crate::ui::Action::Dialog(crate::dialogs::Open::ViewAs));
                        self.debug_done = true;
                    }
                    _ => {}
                }
            }
            "groups" => match &self.sess {
                Some(s) if s.welcomed && !s.groups.is_empty() => {
                    let q = std::env::var("VOXA_PERM_SEARCH").unwrap_or_default();
                    self.ctx.data_mut(|d| d.insert_temp(egui::Id::unique("perm_search_groups"), q));
                    crate::ui::apply(self, crate::ui::Action::Dialog(crate::dialogs::Open::Groups(GroupKind::Server)));
                    if let Some(g) = &mut self.dlg.groups {
                        g.selected = Some(2);
                    }
                }
                _ => self.debug_done = false,
            },
            // The server calendar with a few game nights, one meeting in a channel (for
            // screenshots; VOXA_PRIVKEY makes me an admin first).
            // GIFs: an animated GIF posted and kept as a favourite, TikTok and X links, and
            // the GIF picker open on Favourites (for screenshots).
            "gifs" => {
                static STEP: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
                use std::sync::atomic::Ordering::Relaxed;
                self.debug_done = false;
                let Some(s) = &mut self.sess else { return };
                if !s.welcomed || !s.bulk_ready {
                    return;
                }
                match STEP.load(Relaxed) {
                    0 => {
                        let mut buf = Vec::new();
                        {
                            let mut enc = image::codecs::gif::GifEncoder::new(&mut buf);
                            enc.set_repeat(image::codecs::gif::Repeat::Infinite).ok();
                            for i in 0..12u32 {
                                let img = image::RgbaImage::from_fn(160, 90, |x, y| {
                                    let on = (x / 20 + y / 20 + i) % 2 == 0;
                                    if on { image::Rgba([0xFE, 0x2C, 0x55, 255]) } else { image::Rgba([0x1D, 0x9B, 0xF0, 255]) }
                                });
                                let _ = enc.encode_frame(image::Frame::from_parts(img, 0, 0, image::Delay::from_numer_denom_ms(120, 1)));
                            }
                        }
                        crate::gifs::add_favourite(&buf);
                        if let Ok(k) = std::env::var("VOXA_PRIVKEY") {
                            s.conn.send(C2S::UsePrivilegeKey(k));
                        }
                        let p = crate::config::config_dir().join("demo.gif");
                        let _ = std::fs::write(&p, &buf);
                        let target = TextTarget::Channel(s.my_channel());
                        s.conn.send(C2S::SendText { target, text: "https://www.tiktok.com/@scout2015/video/6718335390845095173".into() });
                        s.conn.send(C2S::SendText { target, text: "https://x.com/jack/status/20".into() });
                        s.images.send(s.conn.bulk_tx.clone(), crate::chat_images::SendTo::Chat(target), crate::chat_images::ImageSource::File(p));
                        STEP.store(1, Relaxed);
                    }
                    // An admin adds the GIF to the server's library (the bulk upload).
                    1 if s.my_server_perms() & perm::GIF_MANAGE != 0 => {
                        if let Ok(d) = std::fs::read(crate::config::config_dir().join("demo.gif")) {
                            s.gif.upload_category = "Demo".into();
                            s.gif.upload(&s.conn, vec![("checker dance.gif".into(), d.clone(), vec!["checkers".into(), "demo".into()]), ("checker dance.gif".into(), d, Vec::new())]);
                        }
                        STEP.store(2, Relaxed);
                    }
                    2 => {
                        s.gif.open = true;
                        s.gif.tab = crate::gifs::Tab::Server;
                        s.gif.link_input = "https://media.giphy.com/media/v1.Y2lkPTc5MGI3NjExdXdoN29wM2Y0eGZ1ejR0aHE2b294NjN2aGNkaDMxZHZ3YXRsdndmYiZlcD12MV9naWZzX3RyZW5kaW5nJmN0PWc/R7m04yMaGWVeE/giphy.gif".into();
                        STEP.store(3, Relaxed);
                    }
                    3 => self.debug_done = true,
                    _ => {}
                }
            }
            // The account page with accounts optional (VOXA_PRIVKEY makes me an admin first).
            "account" => {
                static STEP: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
                use std::sync::atomic::Ordering::Relaxed;
                self.debug_done = false;
                let Some(s) = &mut self.sess else { return };
                if !s.welcomed || s.account.is_none() {
                    return;
                }
                match STEP.load(Relaxed) {
                    0 => {
                        if let Ok(k) = std::env::var("VOXA_PRIVKEY") {
                            s.conn.send(C2S::UsePrivilegeKey(k));
                        }
                        STEP.store(1, Relaxed);
                    }
                    1 if s.my_server_perms() & perm::SERVER_EDIT != 0 => {
                        s.conn.send(C2S::SetAccountPolicy(AccountPolicy { mode: AccountMode::Optional, ..Default::default() }));
                        STEP.store(2, Relaxed);
                    }
                    2 if s.account_policy.is_some_and(|p| p.mode == AccountMode::Optional) => {
                        self.dlg.account = Some(Default::default());
                        // `VOXA_ACCOUNT_MFA`: also make an account and start adding an app.
                        if std::env::var("VOXA_ACCOUNT_MFA").is_ok() {
                            s.conn.send(C2S::CreateAccount { username: "dylan".into(), password: "correct horse 1".into() });
                            STEP.store(3, Relaxed);
                        } else {
                            self.debug_done = true;
                        }
                    }
                    3 if s.account.as_ref().is_some_and(|a| a.signed_in) => {
                        s.conn.send(C2S::StartMfa);
                        self.debug_done = true;
                    }
                    _ => {}
                }
            }
            "server-calendar" => {
                static STEP: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
                use std::sync::atomic::Ordering::Relaxed;
                self.debug_done = false;
                let Some(s) = &mut self.sess else { return };
                if !s.welcomed {
                    return;
                }
                let game = s.channels.values().find(|c| c.name == "Game nights").map(|c| c.id);
                match STEP.load(Relaxed) {
                    0 => {
                        if let Ok(k) = std::env::var("VOXA_PRIVKEY") {
                            s.conn.send(C2S::UsePrivilegeKey(k));
                        }
                        let mut e = ChannelEdit::new_default(None);
                        e.name = "Game nights".into();
                        s.conn.send(C2S::CreateChannel(e));
                        STEP.store(1, Relaxed);
                    }
                    1 if game.is_some() && s.my_server_perms() & perm::CALENDAR_EVENTS != 0 && s.calendars.contains_key(&SERVER_CALENDAR) => {
                        let day = 86_400;
                        let base = (now_unix() / day + 1) * day + 20 * 3600;
                        for (i, (title, meet)) in [("Game night: racing", game), ("Raid with the guild", game), ("Movie night", None)].iter().enumerate() {
                            let event = CalendarEvent {
                                id: 0,
                                calendar: 0,
                                title: title.to_string(),
                                description: "Everyone welcome.".into(),
                                start: base + i as u64 * 3 * day,
                                duration_min: 180,
                                max_people: if i == 1 { Some(10) } else { None },
                                created_by: String::new(),
                                created_uid: String::new(),
                                rsvps: Vec::new(),
                            };
                            s.conn.send(C2S::SaveServerEvent { event, meet: *meet });
                        }
                        STEP.store(2, Relaxed);
                    }
                    2 if s.calendars.get(&SERVER_CALENDAR).is_some_and(|c| c.events.len() == 3) => {
                        let first = s.calendars[&SERVER_CALENDAR].events[0].id;
                        s.conn.send(C2S::AnswerEvent { channel: SERVER_CALENDAR, id: first, answer: Some(RsvpAnswer::Going) });
                        s.server_calendar_open = true;
                        if std::env::var("VOXA_CAL_EVENT").is_ok() {
                            s.server_cal_ui.open_event = Some(first);
                        }
                        STEP.store(3, Relaxed);
                        self.debug_done = true;
                    }
                    _ => {}
                }
            }
            // A channel of my own with a few events in its calendar, shown (for screenshots).
            "calendar-demo" => {
                static STEP: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
                use std::sync::atomic::Ordering::Relaxed;
                self.debug_done = false;
                let Some(s) = &mut self.sess else { return };
                if !s.welcomed {
                    return;
                }
                let ch = s.my_channel();
                let mine = s.channels.get(&ch).is_some_and(|c| c.name == "Game nights");
                match STEP.load(Relaxed) {
                    0 => {
                        s.conn.send(C2S::CreateChannel(ChannelEdit {
                            parent: None,
                            sort: 0,
                            name: "Game nights".into(),
                            topic: String::new(),
                            description: String::new(),
                            max_clients: None,
                            kind: ChannelKind::Temporary,
                            is_default: false,
                            codec_quality: 6,
                            needed_talk_power: 0,
                            needed_join_power: 0,
                            voice_encrypted: true,
                            password: PasswordChange::Keep,
                        }));
                        STEP.store(1, Relaxed);
                    }
                    1 if mine && s.calendars.contains_key(&ch) => {
                        s.conn.send(C2S::CreateCalendar { channel: ch, name: "Raids".into() });
                        s.conn.send(C2S::CreateCalendar { channel: ch, name: "Tournaments".into() });
                        STEP.store(2, Relaxed);
                    }
                    2 if s.calendars.get(&ch).is_some_and(|c| c.calendars.len() == 2) => {
                        let raids = s.calendars[&ch].calendars[0].id;
                        let day = 86_400;
                        let base = (now_unix() / day + 1) * day + 19 * 3600;
                        for (i, (title, max)) in [("Raid night", Some(8)), ("Dungeon run", Some(5)), ("Chill games", None)].iter().enumerate() {
                            let e = CalendarEvent {
                                id: 0,
                                calendar: raids,
                                title: title.to_string(),
                                description: "Voice in this channel. Bring snacks!".into(),
                                start: base + i as u64 * 2 * day,
                                duration_min: 120,
                                max_people: *max,
                                created_by: String::new(),
                                created_uid: String::new(),
                                rsvps: Vec::new(),
                            };
                            s.conn.send(C2S::SaveEvent { channel: ch, event: e });
                        }
                        STEP.store(3, Relaxed);
                    }
                    3 if s.calendars.get(&ch).is_some_and(|c| c.events.len() == 3) => {
                        let first = s.calendars[&ch].events[0].id;
                        s.conn.send(C2S::AnswerEvent { channel: ch, id: first, answer: Some(RsvpAnswer::Going) });
                        s.calendar_open = true;
                        s.cal_ui.month_view = std::env::var("VOXA_CAL_MONTH").is_ok();
                        if std::env::var("VOXA_CAL_EVENT").is_ok() {
                            s.cal_ui.open_event = Some(first);
                        }
                        self.debug_done = true;
                    }
                    _ => {}
                }
            }
            // Starts a call with the first group chat (waits until there is one), and shows it.
            "start-call" => {
                let found = self.sess.as_ref().and_then(|s| s.dms.iter().position(|d| d.group.is_some()));
                match found {
                    Some(i) => {
                        if let Some(s) = &mut self.sess {
                            s.tab = ChatKey::Dm(i);
                        }
                        self.actions.push(crate::ui::Action::StartCall(i));
                    }
                    None => self.debug_done = false,
                }
            }
            // Joins the first call someone invited me to (waits for the invite).
            "join-call" => {
                let call = self.sess.as_ref().and_then(|s| {
                    s.dms.iter().flat_map(|d| d.log.lines.iter()).find_map(|l| match l {
                        ChatLine::Msg(m) => crate::ui::parse_call(&m.text),
                        _ => None,
                    })
                });
                match call {
                    Some((ch, pw)) => self.actions.push(crate::ui::Action::JoinCall(ch, pw)),
                    None => self.debug_done = false,
                }
            }
            // The main window on the Server tab (waits until connected).
            "server-tab" => match &mut self.sess {
                Some(s) if s.welcomed => s.tab = ChatKey::Server,
                _ => self.debug_done = false,
            },
            // The Messages window on the first group chat (waits until there is one).
            "open-group" => {
                let found = self.sess.as_ref().and_then(|s| s.dms.iter().position(|d| d.group.is_some() && !d.log.lines.iter().all(|l| !matches!(l, ChatLine::Msg(_)))));
                match found {
                    Some(i) => {
                        self.show_people();
                        if let Some(s) = &mut self.sess {
                            s.dm_win.sel = Some(i);
                        }
                    }
                    None => self.debug_done = false,
                }
            }
            // The Messages window on the "New group chat" form.
            "group-form" => {
                self.show_people();
                if let Some(s) = &mut self.sess {
                    s.dm_win.compose = Some(GroupCompose::default());
                }
            }
            // Starts a group chat with everyone else online, then writes in it.
            "make-group" => {
                static ASKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
                let Some(s) = &mut self.sess else { return };
                let others: Vec<String> = s.clients.values().filter(|c| c.uid != s.my_uid).map(|c| c.uid.clone()).collect();
                if let Some(g) = s.dms.iter().find_map(|d| d.group.as_ref().map(|g| g.id)) {
                    s.conn.send(C2S::SendText { target: TextTarget::Group(g), text: "Welcome to the group! Raid at 8 🎮".into() });
                } else {
                    if others.len() >= 2 && !ASKED.swap(true, std::sync::atomic::Ordering::Relaxed) {
                        s.conn.send(C2S::CreateGroupChat { name: "Raid night".into(), members: others });
                    }
                    self.debug_done = false;
                }
            }
            // Sends a direct message to the first other person (waits until someone is on).
            "send-dm" => {
                let Some(s) = &mut self.sess else { return };
                let Some(other) = s.clients.values().find(|c| c.id != s.me).cloned() else {
                    self.debug_done = false;
                    return;
                };
                s.conn.send(C2S::SendText { target: TextTarget::Private(other.id), text: "Hey! Want to play later? 🎮".into() });
            }
            "share-start" => {
                if let Some(src) = crate::capture::sources().into_iter().find(|s| matches!(s, crate::capture::Source::Monitor { .. })) {
                    let (ctx, settings) = (self.ctx.clone(), self.settings.stream.clone());
                    crate::dialogs::start_share(self, &ctx, src, settings);
                }
            }
            // The Create Channel dialog (codec choice), with Lossless selected.
            "channel" => {
                crate::ui::apply(self, crate::ui::Action::Dialog(crate::dialogs::Open::CreateChannel(None)));
                if let Some(d) = &mut self.dlg.channel {
                    d.edit.name = "Music".into();
                    d.edit.codec_quality = voxa_proto::pack_codec(voxa_proto::VoiceCodec::Lossless, 6);
                }
            }
            // Edits your latest message in the channel chat (waits until there is one).
            "edit-last" => {
                let Some(s) = &mut self.sess else { return };
                let ch = s.my_channel();
                let last = s.channel_logs.get(&ch).and_then(|l| {
                    l.lines.iter().rev().find_map(|x| match x {
                        ChatLine::Msg(m) if m.from_uid == s.my_uid && m.id != 0 => Some((m.id, m.text.clone())),
                        _ => None,
                    })
                });
                match last {
                    Some((id, text)) => s.editing = Some((TextTarget::Channel(ch), id, text)),
                    None => self.debug_done = false,
                }
            }
            // The avatar editor, with VOXA_DEBUG_PICTURE loaded into it.
            "avatar" => {
                let identity = self.sess.as_ref().map(|s| s.req.identity).unwrap_or(0);
                let mut d = crate::avatar_editor::AvatarDlg::new(&self.settings, identity);
                if let Ok(p) = std::env::var("VOXA_DEBUG_PICTURE") {
                    d.load(&self.ctx, std::path::Path::new(&p));
                }
                if let Ok(i) = std::env::var("VOXA_DEBUG_ICON") {
                    if let Some((icon, _)) = crate::avatars::ICONS.iter().find(|(x, _)| *x == i) {
                        d.color = Some(0x5E60CE);
                        let uid = self.settings.identity(identity).uid();
                        d.pick_icon(&self.ctx, icon, &uid);
                    }
                }
                if std::env::var("VOXA_DEBUG_AVATAR_SAVE").is_ok() {
                    let _ = crate::avatar_editor::apply(self, &d);
                }
                self.dlg.avatar = Some(d);
            }
            // The People panel and the first direct message conversation.
            "people-dm" => {
                self.show_members = true;
                self.people_view = true;
                if let Some(s) = &mut self.sess {
                    if !s.dms.is_empty() {
                        s.tab = ChatKey::Dm(0);
                    }
                }
            }
            // The Create Channel dialog as a separator.
            "separator" => {
                crate::ui::apply(self, crate::ui::Action::Dialog(crate::dialogs::Open::CreateChannel(None)));
                if let Some(d) = &mut self.dlg.channel {
                    d.edit.name = "[*spacer]─".into();
                }
            }
            // Options, on the Application tab, `options:<tab>`, or `themes` (the theme picker).
            w if w.starts_with("options") || w == "themes" => {
                let tab = w.strip_prefix("options:").and_then(|t| t.parse().ok()).unwrap_or(4);
                crate::ui::apply(self, crate::ui::Action::Dialog(crate::dialogs::Open::Options));
                if let Some(d) = &mut self.dlg.options {
                    d.tab = tab;
                    d.app_tab = u8::from(w == "themes");
                }
            }
            "pins" => {
                if let Some(s) = &mut self.sess {
                    s.pins_open = true;
                }
            }
            w if w.starts_with("play:") => {
                if let Some(v) = crate::links::youtube(&format!("https://youtu.be/{}", &w[5..])) {
                    self.player.play(v, "Debug video".into());
                }
            }
            _ => {}
        }
    }

    /// egui redraws the whole window on every mouse movement, so a fast mouse on a 240 Hz
    /// monitor would redraw it 240 times a second and cause visible GPU spikes. Waiting out
    /// the rest of the frame time caps redraws (input that arrives meanwhile is handled
    /// together in the next frame).
    fn limit_frame_rate(&mut self) {
        let now = std::time::Instant::now();
        if self.settings.max_fps > 0 {
            let min = std::time::Duration::from_secs_f64(1.0 / self.settings.max_fps as f64);
            if let Some(prev) = self.last_frame {
                let spent = now - prev;
                if spent < min {
                    std::thread::sleep(min - spent);
                }
            }
        }
        self.last_frame = Some(std::time::Instant::now());
        if cfg!(debug_assertions) && std::env::var_os("VOXA_FPS_LOG").is_some() {
            self.fps_count.1 += 1;
            if self.fps_count.0.elapsed() >= std::time::Duration::from_secs(1) {
                eprintln!("fps {}", self.fps_count.1);
                self.fps_count = (std::time::Instant::now(), 0);
            }
        }
    }

    pub fn show_whats_new(&mut self) {
        self.whats_new = Some(crate::updater::WhatsNew::fetch(UPDATE_REPO, APP_VERSION, Some(crate::config::config_dir()), self.ctx.clone()));
    }

    /// A link from the command line: `--connect` connects at once, a voxa:// link (which
    /// any web page can open) asks first.
    fn open_link_request(&mut self, link: crate::Link) {
        // A web admin page asking to be signed in: always confirmed by the user.
        if link.target.starts_with("web-login") {
            if let Some(w) = crate::weblogin::WebLogin::parse(&link.target) {
                let identity = self.identity_for_fingerprint(&w.fingerprint);
                self.dlg.web_login = Some((w, identity));
                self.show_window();
            }
            return;
        }
        if link.ask {
            self.dlg.link_prompt = Some(link.target);
            self.show_window();
        } else {
            self.connect_link(&link.target);
        }
    }

    /// Sets you away after the server's idle time without keyboard / mouse input (anywhere
    /// in Windows) or talking, and back when you return - only if Voxa set it.
    fn auto_away(&mut self) {
        let enabled = self.settings.auto_away;
        let presence = self.settings.presence;
        let talking = self.voice_shared.self_talking.load(Ordering::Relaxed);
        let Some(s) = &mut self.sess else { return };
        let minutes = s.server_options.map(|o| o.auto_away_minutes).unwrap_or(0);
        let Some(me) = s.me().cloned() else { return };
        let idle = if talking { 0 } else { crate::audio::idle_secs() };
        if s.auto_away {
            if idle < 3 {
                if me.away.as_deref() == Some(AUTO_AWAY) {
                    s.conn.send(C2S::UpdateSelf(SelfUpdate { away: Some(None), ..Default::default() }));
                }
                s.auto_away = false;
            } else if me.away.as_deref() != Some(AUTO_AWAY) {
                s.auto_away = false; // changed by hand meanwhile
            }
        } else if enabled && minutes > 0 && me.away.is_none() && presence == Presence::Online && idle >= minutes as u64 * 60 {
            s.auto_away = true;
            s.conn.send(C2S::UpdateSelf(SelfUpdate { away: Some(Some(AUTO_AWAY.into())), ..Default::default() }));
        }
    }

    /// The identity used with the server that has this fingerprint (else the default).
    pub fn identity_for_fingerprint(&self, fingerprint: &str) -> usize {
        if !fingerprint.is_empty() {
            for (address, fp) in &self.settings.known_servers {
                if fp.eq_ignore_ascii_case(fingerprint) {
                    if let Some(b) = self.settings.bookmarks.iter().find(|b| crate::config::normalize_address(&b.address) == *address) {
                        return b.identity.min(self.settings.identities.len().saturating_sub(1));
                    }
                }
            }
        }
        self.settings.default_identity
    }

    /// Your status (kept for the next connection).
    pub fn set_presence(&mut self, p: Presence) {
        self.settings.presence = p;
        self.settings.save();
        let Some(s) = &mut self.sess else { return };
        s.auto_away = false;
        if s.supports("1.17.0") {
            s.conn.send(C2S::SetPresence(p));
        } else {
            let away = if p == Presence::Away { Some(Some(String::new())) } else { Some(None) };
            s.conn.send(C2S::UpdateSelf(SelfUpdate { away, ..Default::default() }));
        }
    }

    /// Your avatar changed: show it and give it to the server.
    pub fn avatar_changed(&mut self) {
        let Some(s) = &self.sess else { return };
        let ident = self.settings.identity(s.req.identity);
        crate::avatars::set_local(&s.my_uid, ident.avatar_color, ident.avatar_bytes());
        if s.supports("1.15.0") {
            s.conn.send(C2S::SetAvatar { color: ident.avatar_color, image: ident.avatar_bytes() });
        }
    }

    pub fn connect_link(&mut self, t: &str) {
        let req = ConnectRequest {
            address: normalize_address(t),
            label: t.to_string(),
            nickname: self.settings.nickname.clone(),
            server_password: String::new(),
            default_channel: String::new(),
            channel_password: String::new(),
            identity: self.settings.default_identity,
        };
        self.home = false;
        self.connect(req);
    }

    /// Creates or removes the tray icon according to the "minimize to tray" setting.
    pub fn ensure_tray(&mut self) {
        if self.settings.minimize_to_tray {
            if self.tray.is_none() {
                self.tray = Tray::new("Voxa", crate::icon::icon_rgba(32, false), 32, "Voxa");
            }
            // No tray icon (e.g. the taskbar was not ready yet at sign-in): a hidden window
            // could never be opened again, so show it.
            if self.tray.is_none() && self.hidden {
                self.show_window();
            }
        } else {
            self.tray = None;
            if self.hidden {
                self.show_window();
            }
        }
    }

    pub fn show_window(&mut self) {
        self.ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        self.ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        self.ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        self.hidden = false;
        // A second launch may have handed over a voxa:// link.
        let pending = crate::pending_link_file();
        if let Ok(text) = std::fs::read_to_string(&pending) {
            let _ = std::fs::remove_file(&pending);
            if let Some(link) = crate::Link::from_file(&text) {
                self.open_link_request(link);
            }
        }
    }

    /// Connects to a saved server.
    pub fn connect_bookmark(&mut self, i: usize) {
        if let Some(b) = self.settings.bookmarks.get(i).cloned() {
            let req = ConnectRequest::from_bookmark(&b, &self.settings.nickname);
            self.home = false;
            self.connect(req);
        }
    }

    /// Retries the startup connection when it is due; ends once connected.
    fn startup_retry(&mut self, ctx: &egui::Context) {
        let Some(sc) = &mut self.startup_connect else { return };
        if self.sess.as_ref().is_some_and(|s| s.welcomed) {
            self.startup_connect = None;
            return;
        }
        let Some(at) = sc.retry_at else { return };
        if self.sess.is_some() {
            return;
        }
        if std::time::Instant::now() < at {
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
            return;
        }
        sc.attempts += 1;
        sc.retry_at = None;
        let i = sc.bookmark;
        self.connect_bookmark(i);
    }

    /// The people on the current server (tray menu): in the Messages window like Steam's
    /// friends list, or (with chat tabs) the main window's People list.
    pub fn show_people(&mut self) {
        if self.settings.dm_window {
            if let Some(s) = &mut self.sess {
                s.dm_win.open = true;
                s.dm_win.focus_now = true;
                s.dm_win.compose = None;
                s.people_asked = None;
            }
            return;
        }
        self.show_window();
        if let Some(s) = &mut self.sess {
            self.home = false;
            self.show_members = true;
            self.people_view = true;
            // A fresh list right away.
            s.people_asked = None;
        }
    }

    fn hide_window(&mut self) {
        self.ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        self.hidden = true;
    }

    fn handle_hotkeys(&mut self) {
        use crate::hotkeys::HotkeyAction as H;
        use crate::ui::Action;
        while let Ok(h) = self.hotkey_rx.try_recv() {
            match h {
                H::ToggleMic => crate::ui::apply(self, Action::ToggleMic),
                H::ToggleSpeakers => crate::ui::apply(self, Action::ToggleSpeakers),
                H::ToggleCommander => crate::ui::apply(self, Action::ToggleCommander),
                H::ToggleAway => {
                    // No prompt for a message when toggled by hotkey (may be in a game).
                    if let Some(me) = self.sess.as_ref().and_then(|s| s.me()) {
                        let away = if me.away.is_some() { None } else { Some(String::new()) };
                        self.send(C2S::UpdateSelf(SelfUpdate { away: Some(away), ..Default::default() }));
                    }
                }
                H::ToggleScreenShare => {
                    let sharing = self.sess.as_ref().map(|s| s.streamer.is_some()).unwrap_or(false);
                    if !sharing && self.sess.is_some() {
                        self.show_window();
                    }
                    crate::ui::apply(self, Action::ShareScreen);
                }
                H::ShowWindow => self.show_window(),
                H::PushToMute | H::PushToTalk => {}
            }
        }
    }

    fn handle_tray(&mut self, ctx: &egui::Context) {
        while let Ok(raw) = self.tray_rx.try_recv() {
            let cmd = match &self.tray {
                Some(t) => t.map(raw),
                None => matches!(raw, RawTray::Activate).then_some(TrayCmd::Show),
            };
            match cmd {
                Some(TrayCmd::Show) => self.show_window(),
                Some(TrayCmd::People) => self.show_people(),
                Some(TrayCmd::Messages) => {
                    let any = self.sess.as_ref().is_some_and(|s| s.dms.iter().any(|d| d.open || d.log.unread > 0));
                    if !any {
                        // No conversations yet: pick someone from the People list.
                        self.show_people();
                    } else {
                        if !self.settings.dm_window {
                            self.show_window();
                        }
                        crate::ui::apply(self, crate::ui::Action::ShowMessages);
                    }
                }
                Some(TrayCmd::ToggleMic) => crate::ui::apply(self, crate::ui::Action::ToggleMic),
                Some(TrayCmd::ToggleSpeakers) => crate::ui::apply(self, crate::ui::Action::ToggleSpeakers),
                Some(TrayCmd::Disconnect) => self.disconnect("Leaving"),
                Some(TrayCmd::Quit) => {
                    self.quitting = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                None => {}
            }
        }
        if std::mem::take(&mut self.want_show) && self.hidden {
            self.show_window();
        }
        // The window's close button hides to the tray when enabled.
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting && self.settings.minimize_to_tray && self.tray.is_some() {
            if let Some(s) = &mut self.sess {
                if s.streamer.take().is_some() {
                    s.conn.send(C2S::StopStream);
                    s.viewer.clear(s.me);
                }
                if s.camera.take().is_some() {
                    s.conn.send(C2S::StopCamera);
                    s.camera_viewer.clear(s.me);
                }
                if !self.settings.dm_window {
                    s.direct.close(&s.conn, None);
                }
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.hide_window();
        }
        if let Some(t) = &mut self.tray {
            let me = self.sess.as_ref().and_then(|s| s.me());
            let connected = me.is_some();
            let tip = match &self.sess {
                Some(s) => match &s.server {
                    Some(i) => tf!("Voxa - {}", i.name),
                    None => t!("Voxa - connecting...").into(),
                },
                None => t!("Voxa - not connected").into(),
            };
            t.sync(connected, me.map(|m| m.input_muted).unwrap_or(false), me.map(|m| m.output_muted).unwrap_or(false), &tip);
        }
    }

    pub fn send(&self, m: C2S) {
        if let Some(s) = &self.sess {
            s.conn.send(m);
        }
    }

    /// `send_mut` for a given conversation rather than the selected tab: the Messages
    /// window, and confirmations that were opened for a chat that is no longer selected.
    pub fn send_mut_as(&mut self, key: ChatKey, m: C2S) {
        let Some(s) = &mut self.sess else { return };
        let saved = std::mem::replace(&mut s.tab, key);
        self.send_mut(m);
        if let Some(s) = &mut self.sess {
            if s.tab == key {
                s.tab = saved;
            }
        }
    }

    /// Like `send`, but direct messages are handled here: they are stored only on this
    /// PC, so deleting and clearing them is local, and a message to someone offline is
    /// left on the server for later delivery (servers 1.13.0+).
    pub fn send_mut(&mut self, m: C2S) {
        let Some(s) = &mut self.sess else { return };
        let ChatKey::Dm(id) = s.tab else {
            s.conn.send(m);
            return;
        };
        // A conversation from before a reconnect (e.g. a confirmation left open) is gone.
        if id >= s.dms.len() {
            return;
        }
        match m {
            C2S::SendText { target: TextTarget::Private(_), text } => match s.dm_online(id) {
                Some(client) => s.conn.send(C2S::SendText { target: TextTarget::Private(client), text }),
                None if s.supports("1.13.0") => {
                    let uid = s.dms[id].uid.clone();
                    let me = s.me().cloned();
                    let msg = ChatMessage {
                        id: 0,
                        target: TextTarget::Private(0),
                        from: Some(s.me),
                        from_uid: s.my_uid.clone(),
                        from_name: me.map(|c| c.nickname).unwrap_or_default(),
                        ts: now_unix(),
                        text: text.clone(),
                    };
                    s.dm_push(id, msg);
                    s.conn.send(C2S::SendOffline { to_uid: uid, text });
                }
                None => {
                    let name = s.dm_name(id);
                    s.dms[id].log.lines.push(ChatLine::Event {
                        ts: now_unix(),
                        text: tf!("{name} is offline. This server cannot keep messages for later (it needs Voxa Server 1.13.0)."; name = name),
                        kind: EventKind::Warn,
                    });
                }
            },
            // The person may have come online or gone since the picker opened.
            C2S::SendGif { target: TextTarget::Private(_), id: gif } => match s.dm_online(id) {
                Some(client) => s.conn.send(C2S::SendGif { target: TextTarget::Private(client), id: gif }),
                None => s.conn.send(C2S::SendGifTo { uid: s.dms[id].uid.clone(), id: gif }),
            },
            C2S::DeleteMessage { target: TextTarget::Private(_) | TextTarget::Group(_), id: msg } => {
                s.dms[id].log.lines.retain(|l| !matches!(l, ChatLine::Msg(x) if x.id == msg));
                s.dm_save(id);
            }
            C2S::ClearChat(TextTarget::Private(_) | TextTarget::Group(_)) => {
                let name = s.dm_name(id);
                s.dms[id].log.lines.clear();
                s.dms[id].log.unread = 0;
                crate::dm_store::delete(&s.server_key, &s.dms[id].uid);
                s.save_unread();
                s.dms[id].log.lines.push(ChatLine::Event { ts: now_unix(), text: tf!("Your conversation with {name} was deleted from this PC"; name = name), kind: EventKind::Info });
            }
            other => s.conn.send(other),
        }
    }

    pub fn connect(&mut self, req: ConnectRequest) {
        self.disconnect("Connecting elsewhere");
        let identity = self.settings.identity(req.identity).keypair().unwrap_or_else(voxa_proto::identity::KeyPair::generate);
        let hello = C2S::Hello {
            protocol: PROTOCOL_VERSION,
            version: APP_VERSION.into(),
            platform: client_platform().into(),
            nickname: req.nickname.clone(),
            server_password: Some(req.server_password.clone()).filter(|s| !s.is_empty()),
            // Join options: stay out of channels and / or invisible (servers 1.17.0+;
            // older ones see an unknown path and use the default channel).
            default_channel: Some(voxa_proto::join::build(
                !self.settings.join_channel && req.default_channel.trim().is_empty(),
                self.settings.presence == Presence::Invisible,
                &req.default_channel,
            ))
            .filter(|s| !s.is_empty()),
            default_channel_password: Some(req.channel_password.clone()).filter(|s| !s.is_empty()),
        };
        let pinned = self.settings.known_servers.get(&req.address).cloned();
        // A late disconnect, account reply or invitation belongs to that connection
        // only, even if the next connection is to the same server.
        let (events, rx) = std::sync::mpsc::channel();
        self.events_rx = rx;
        let conn = net::connect(
            self.rt.handle(),
            net::ConnectParams { address: req.address.clone(), identity, pinned, hello },
            events,
            self.ctx.clone(),
        );
        self.settings.add_recent(&req.address);
        conn.download_rate.set(self.settings.transfers.download_kib);
        self.settings.save();
        let mut sess = Session {
            transfer_limits: None,
            upload_rate: Arc::new(voxa_proto::transfers::Rate::new(self.settings.transfers.upload_kib)),
            upload_server_rate: Arc::new(voxa_proto::transfers::Rate::new(0)),
            games: Default::default(),
            blocks: Vec::new(),
            server_icon: None,
            activity: Default::default(),
            direct: crate::private_media::Media::new(self.voice_shared.private_recording.clone()),
            conn,
            req: req.clone(),
            server_addr: None,
            voice: None,
            streamer: None,
            viewer: Viewer::new(self.ctx.clone()),
            camera: None,
            cameras: HashMap::new(),
            camera_viewer: Viewer::new(self.ctx.clone()),
            camera_asked: HashMap::new(),
            camera_focus: None,
            pending_call: None,
            calendar_open: false,
            server_calendar_open: false,
            server_calendar_asked: false,
            server_cal_ui: Default::default(),
            invitations: Vec::new(),
            invitation_status: None,
            calendars: HashMap::new(),
            calendar_asked: None,
            cal_ui: Default::default(),
            reminded: HashSet::new(),
            polls: Default::default(),
            note: None,
            unread_before: BTreeMap::new(),
            chat_seen: false,
            welcomed: false,
            me: 0,
            my_uid: String::new(),
            server: None,
            channels: BTreeMap::new(),
            clients: BTreeMap::new(),
            groups: BTreeMap::new(),
            server_log: ChatLog::default(),
            channel_logs: HashMap::new(),
            dms: Vec::new(),
            server_key: String::new(),
            people: Vec::new(),
            people_asked: None,
            stored_dms: Vec::new(),
            editing: None,
            avatars_synced: false,
            adopt_avatar: false,
            server_options: None,
            account_policy: None,
            account: None,
            signing_in: None,
            account_resumed: false,
            account_prompted: false,
            mfa_setup: None,
            recovery_codes: None,
            hidden_channels: HashMap::new(),
            view_as: None,
            hw_bans: HashSet::new(),
            auto_away: false,
            presences: HashMap::new(),
            dm_win: DmWindow::default(),
            server_history_asked: false,
            tab: ChatKey::Channel,
            selected: Selection::Server,
            watching: HashSet::new(),
            bulk_ready: false,
            transfers: BTreeMap::new(),
            next_transfer: 1,
            collapsed: HashSet::new(),
            tcp_ping: 0,
            connected_at: Instant::now(),
            file_limits: None,
            extra_perms: 0,
            pending_downloads: HashMap::new(),
            images: Default::default(),
            gif: Default::default(),
            pins: HashMap::new(),
            pins_open: false,
            stage: Stage::default(),
        };
        sess.log(EventKind::Info, tf!("Trying to connect to {} ({})...", req.label, req.address));
        self.sess = Some(sess);
        self.last_request = Some(req);
    }

    pub fn disconnect(&mut self, msg: &str) {
        self.events_rx = std::sync::mpsc::channel().1;
        self.player.close();
        self.voice_shared.streams.lock().clear();
        if let Some(s) = self.sess.take() {
            s.conn.close(msg);
            self.offline_log = ChatLog::default();
            self.offline_log.lines.push(ChatLine::Event { ts: now_unix(), text: "Disconnected from server".into(), kind: EventKind::Info });
        }
        self.textures.clear();
        self.fullscreen_stream = None;
        self.dlg.close_session_dialogs();
    }

    /// Opens / closes screen shares to match the stage: the stream shown (or all of
    /// them side by side) is watched, the others are not (no data, no sound). Runs every
    /// frame; a stream that just started in my channel is brought to the front.
    pub fn sync_stage(&mut self) {
        let auto = self.settings.auto_watch_streams;
        let player_on = self.player.video.is_some() && !self.player.full;
        let background = self.background;
        let Some(s) = &mut self.sess else { return };
        if !s.welcomed {
            return;
        }
        // Forget closed / opened streams that ended or left my channel.
        let ch = s.my_channel();
        let live: HashSet<ClientId> = s.clients.values().filter(|c| c.channel == ch && c.streaming.is_some() && c.id != s.me).map(|c| c.id).collect();
        s.stage.dismissed.retain(|id| live.contains(id));
        s.stage.opened.retain(|id| live.contains(id));
        let streams = s.stage_streams(auto);
        let mut items: Vec<StageItem> = streams.iter().map(|id| StageItem::Stream(*id)).collect();
        if player_on {
            items.push(StageItem::Player);
        }
        let me = s.me;
        let new: Vec<ClientId> = streams.iter().copied().filter(|id| *id != me && !s.stage.known.contains(id)).collect();
        s.stage.known = streams.iter().copied().collect();
        let showing_other = matches!(s.stage.selected, Some(StageItem::Stream(id)) if id != me && items.contains(&StageItem::Stream(id)));
        if let Some(id) = new.first().filter(|_| !showing_other) {
            s.stage.selected = Some(StageItem::Stream(*id));
        }
        if !s.stage.selected.map(|i| items.contains(&i)).unwrap_or(false) {
            s.stage.selected = items.iter().copied().find(|i| matches!(i, StageItem::Stream(id) if *id != me)).or(items.first().copied());
        }
        if items.len() < 2 {
            s.stage.side_by_side = false;
        }
        // Not on screen (Android): nobody is looking, so no screen share is received.
        let want: HashSet<ClientId> = if background {
            HashSet::new()
        } else if s.stage.side_by_side {
            streams.iter().copied().filter(|id| *id != me).collect()
        } else {
            match s.stage.selected {
                Some(StageItem::Stream(id)) if id != me => HashSet::from([id]),
                _ => HashSet::new(),
            }
        };
        if !s.bulk_ready {
            return;
        }
        let start: Vec<ClientId> = want.difference(&s.watching).copied().collect();
        let stop: Vec<ClientId> = s.watching.difference(&want).copied().collect();
        for id in stop {
            self.set_watching(id, false);
        }
        for id in start {
            self.set_watching(id, true);
        }
    }

    /// Starts / stops receiving a screen share (frames and sound).
    pub fn set_watching(&mut self, id: ClientId, watch: bool) {
        let Some(s) = &mut self.sess else { return };
        if watch {
            s.watching.insert(id);
        } else {
            s.watching.remove(&id);
            s.viewer.clear(id);
            self.voice_shared.stop_stream_audio(id);
            self.textures.remove(&id);
            if self.fullscreen_stream == Some(id) {
                self.fullscreen_stream = None;
            }
        }
        s.conn.send(C2S::WatchStream { streamer: id, watch });
    }

    pub fn update_voice_flags(&mut self) {
        let Some(s) = &self.sess else { return };
        let Some(me) = s.me() else { return };
        let allowed = !me.input_muted && s.can_talk(me);
        self.voice_shared.transmit_allowed.store(allowed, Ordering::Relaxed);
        self.voice_shared.input_muted.store(me.input_muted, Ordering::Relaxed);
        self.voice_shared.output_muted.store(me.output_muted, Ordering::Relaxed);
        let q = s.channels.get(&me.channel).map(|c| c.codec_quality).unwrap_or(6);
        self.voice_shared.bitrate.store(voxa_proto::channel_bitrate(q), Ordering::Relaxed);
        let codec = voxa_proto::codec_of(q);
        self.voice_shared.music.store(codec == voxa_proto::VoiceCodec::OpusMusic, Ordering::Relaxed);
        self.voice_shared.lossless.store(codec == voxa_proto::VoiceCodec::Lossless, Ordering::Relaxed);
    }

    pub fn restart_voice(&mut self) {
        *self.voice_shared.settings.lock() = self.settings.audio.clone();
        let Some(s) = &mut self.sess else { return };
        if let Some(v) = s.voice.take() {
            drop(v);
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        if let (Some(addr), Some(key)) = (s.server_addr, self.dlg.voice_key) {
            let udp = SocketAddr::new(addr.ip(), self.dlg.voice_port);
            match Voice::start(udp, key, s.me, self.voice_shared.clone()) {
                Ok(v) => {
                    for w in v.warnings.clone() {
                        s.log(EventKind::Warn, w);
                    }
                    s.voice = Some(v);
                }
                Err(e) => s.log(EventKind::Error, tf!("Voice could not be started: {e}"; e = e)),
            }
        }
    }

    pub fn process_events(&mut self) {
        while let Ok(ev) = self.events_rx.try_recv() {
            self.handle_event(ev);
        }
        #[cfg(debug_assertions)]
        self.debug_hooks();
        self.sync_stage();
        // Streamer errors.
        if let Some(s) = &mut self.sess {
            let err = s.streamer.as_ref().and_then(|st| st.error.lock().take());
            if let Some(e) = err {
                s.streamer = None;
                s.conn.send(C2S::StopStream);
                s.log(EventKind::Warn, tf!("Screen sharing stopped: {e}"; e = e));
            }
        }
    }

    fn handle_event(&mut self, ev: NetEvent) {
        match ev {
            NetEvent::FingerprintMismatch { address, expected, got } => {
                if let Some(req) = self.last_request.clone() {
                    self.dlg.fingerprint = Some((req, expected, got));
                }
                let _ = address;
            }
            NetEvent::NewFingerprint { address, fingerprint } => {
                self.settings.known_servers.insert(address, fingerprint);
                self.settings.save();
            }
            NetEvent::Connected { server_addr } => {
                if let Some(s) = &mut self.sess {
                    s.server_addr = Some(server_addr);
                }
            }
            NetEvent::BulkReady => {
                if let Some(s) = &mut self.sess {
                    s.bulk_ready = true;
                    s.images.retry_failed();
                    // After a reconnect: resend the full screen and re-subscribe to streams.
                    if let Some(st) = &s.streamer {
                        st.keyframe.store(true, Ordering::Relaxed);
                    }
                    let watching: Vec<ClientId> = s.watching.iter().copied().collect();
                    for w in watching {
                        s.conn.send(C2S::WatchStream { streamer: w, watch: true });
                    }
                }
            }
            NetEvent::BulkLost(why) => {
                if let Some(s) = &mut self.sess {
                    s.direct.close(&s.conn, None);
                    s.bulk_ready = false;
                    let mut failed = 0;
                    for t in s.transfers.values_mut().filter(|t| t.is_running()) {
                        t.fail("Connection lost - click Retry");
                        failed += 1;
                    }
                    let msg = if failed > 0 {
                        format!("File connection lost ({why}); {failed} transfer(s) stopped. Reconnecting...")
                    } else {
                        format!("File connection lost ({why}). Reconnecting...")
                    };
                    s.log(EventKind::Warn, msg);
                }
            }
            NetEvent::Disconnected(reason) => {
                if self.sess.is_some() {
                    let was_welcomed = self.sess.as_ref().map(|s| s.welcomed).unwrap_or(false);
                    self.sess = None;
                    self.voice_shared.streams.lock().clear();
                    self.textures.clear();
                    self.dlg.close_session_dialogs();
                    self.offline_log = ChatLog::default();
                    let detail = crate::i18n::server_text(&reason);
                    let text = if was_welcomed { tf!("Disconnected: {reason}"; reason = detail) } else { tf!("Failed to connect: {reason}"; reason = detail) };
                    // The startup connection: the network or the server may not be up yet
                    // (right after signing in to Windows). Retried quietly, unless the server
                    // turned us away for a reason that waiting won't fix.
                    let lower = reason.to_lowercase();
                    let lasting = reason.starts_with(voxa_proto::UPDATE_REQUIRED) || ["banned", "password", "identity", "fingerprint", "sign-in"].iter().any(|w| lower.contains(w));
                    if let Some(sc) = self.startup_connect.as_mut().filter(|sc| !was_welcomed && !lasting && sc.attempts < STARTUP_TRIES) {
                        sc.retry_at = Some(std::time::Instant::now() + std::time::Duration::from_secs(10));
                        let msg = tf!("Could not reach the server ({reason}). Trying again in 10 seconds ({}/{STARTUP_TRIES})...", sc.attempts; reason = reason, STARTUP_TRIES = STARTUP_TRIES);
                        self.offline_log.lines.push(ChatLine::Event { ts: now_unix(), text: msg, kind: EventKind::Warn });
                        self.ctx.request_repaint_after(std::time::Duration::from_secs(1));
                        return;
                    }
                    self.startup_connect = None;
                    self.offline_log.lines.push(ChatLine::Event { ts: now_unix(), text: text.clone(), kind: EventKind::Error });
                    if reason.starts_with(voxa_proto::UPDATE_REQUIRED) {
                        // The server needs a newer Voxa: offer the update right away.
                        self.dlg.update = true;
                        self.updater.check();
                        self.dlg.error = Some(tf!("{}\n\nThe update window is open: install the update, then connect again.", reason.trim_start_matches(voxa_proto::UPDATE_REQUIRED)));
                    } else if !reason.starts_with("Disconnected") && reason != "Server identity changed" {
                        self.dlg.error = Some(text);
                    }
                    self.voice_shared.play_tones(&[(440.0, 90), (330.0, 120)]);
                }
            }
            NetEvent::Bulk(b) => self.handle_bulk(b),
            NetEvent::Msg(m) => self.handle_msg(m),
        }
    }

    fn handle_bulk(&mut self, b: BulkS2C) {
        let Some(s) = &mut self.sess else { return };
        match b {
            BulkS2C::DirectFrame { from, stream, jpeg } => s.direct.frame(from, stream, jpeg),
            BulkS2C::Attached => {}
            BulkS2C::StreamAudio { from, data } => {
                if s.watching.contains(&from) {
                    self.voice_shared.stream_audio(from, &data);
                }
            }
            BulkS2C::Frame { from, frame } => {
                if s.watching.contains(&from) {
                    s.viewer.push(from, frame);
                }
            }
            BulkS2C::KeyframeRequested => {
                if let Some(st) = &s.streamer {
                    st.keyframe.store(true, Ordering::Relaxed);
                }
            }
            BulkS2C::CameraFrame { from, frame } => {
                // Not put together while nobody sees them (Android, not on screen).
                if !self.background && s.cameras.contains_key(&from) && s.clients.get(&from).is_some_and(|c| c.channel == s.my_channel()) {
                    s.camera_viewer.push(from, frame);
                }
            }
            BulkS2C::CameraKeyframeRequested => {
                if let Some(c) = &s.camera {
                    c.keyframe.store(true, Ordering::Relaxed);
                }
            }
            BulkS2C::UploadReady { id } => {
                // Only for an upload that is waiting for the server (never twice).
                if let Some(t) = s.transfers.get_mut(&id).filter(|t| t.upload && matches!(t.state, TransferState::Waiting)) {
                    t.state = TransferState::Active;
                    t.last_change = Instant::now();
                    let path = t.local.clone();
                    let done = t.done.clone();
                    let cancel = t.cancel.clone();
                    let tx = s.conn.bulk_tx.clone();
                    let ctl = s.conn.bulk_ctl.clone();
                    let rate = s.upload_rate.clone();
                    let server_rate = s.upload_server_rate.clone();
                    self.rt.spawn(async move {
                        use tokio::io::AsyncReadExt;
                        let Ok(mut f) = tokio::fs::File::open(&path).await else {
                            let _ = ctl.send(BulkC2S::Cancel { id });
                            return;
                        };
                        let mut buf = vec![0u8; FILE_CHUNK];
                        loop {
                            if cancel.load(Ordering::Relaxed) {
                                return;
                            }
                            let chunk = rate.chunk().min(server_rate.chunk());
                            match f.read(&mut buf[..chunk]).await {
                                Ok(0) => break,
                                Ok(n) => {
                                    let active = || !cancel.load(Ordering::Relaxed) && !tx.is_closed();
                                    tokio::join!(rate.pace_while(n, active), server_rate.pace_while(n, active));
                                    if cancel.load(Ordering::Relaxed) {
                                        return;
                                    }
                                    if tx.send(BulkC2S::UploadChunk { id, data: buf[..n].to_vec() }).await.is_err() {
                                        return;
                                    }
                                    done.fetch_add(n as u64, Ordering::Relaxed);
                                }
                                Err(_) => {
                                    let _ = ctl.send(BulkC2S::Cancel { id });
                                    return;
                                }
                            }
                        }
                        // Sent on the data queue so it is ordered after the last chunk.
                        let _ = tx.send(BulkC2S::UploadEnd { id }).await;
                    });
                }
            }
            BulkS2C::UploadDone { id } => {
                let mut refresh = None;
                if let Some(t) = s.transfers.get_mut(&id) {
                    t.state = TransferState::Done;
                    refresh = Some(t.channel);
                    let name = t.name.clone();
                    s.log(EventKind::Good, tf!("Upload of \"{name}\" finished"; name = name));
                }
                if let (Some(ch), Some(fb)) = (refresh, &self.dlg.files) {
                    if fb.channel == ch {
                        s.conn.send(C2S::FileList { channel: ch, path: fb.path.clone() });
                    }
                }
            }
            BulkS2C::DownloadBegin { id, size } => {
                let mut cancel = false;
                // Only for a download that has not started yet: a server must never be
                // able to write into a file that is being uploaded.
                if let Some(t) = s.transfers.get_mut(&id).filter(|t| !t.upload && matches!(t.state, TransferState::Waiting)) {
                    t.size = size;
                    t.last_change = Instant::now();
                    match PartialDownload::create(&t.local) {
                        Ok(f) => {
                            t.file = Some(f);
                            t.state = TransferState::Active;
                        }
                        Err(e) => {
                            t.fail(tf!("Cannot save file: {e}"; e = e));
                            cancel = true;
                        }
                    }
                }
                if cancel {
                    s.conn.bulk_control(BulkC2S::Cancel { id });
                }
            }
            BulkS2C::DownloadChunk { id, data } => {
                let mut cancel = false;
                if let Some(t) = s.transfers.get_mut(&id).filter(|t| !t.upload) {
                    use std::io::Write;
                    if let Some(f) = t.file.as_mut().and_then(|p| p.file.as_mut()) {
                        if data.len() as u64 > t.size.saturating_sub(t.done.load(Ordering::Relaxed)) {
                            t.fail("Download exceeds the announced file size");
                            cancel = true;
                        } else if let Err(e) = f.write_all(&data) {
                            t.fail(tf!("Write failed: {e}"; e = e));
                            cancel = true;
                        } else {
                            t.done.fetch_add(data.len() as u64, Ordering::Relaxed);
                        }
                    }
                }
                if cancel {
                    s.conn.bulk_control(BulkC2S::Cancel { id });
                }
            }
            BulkS2C::DownloadEnd { id } => {
                if let Some(t) = s.transfers.get_mut(&id).filter(|t| !t.upload && matches!(t.state, TransferState::Active)) {
                    let got = t.done.load(Ordering::Relaxed);
                    if got != t.size {
                        t.fail(tf!("Incomplete download ({} of {})", crate::ui::fmt_size(got), crate::ui::fmt_size(t.size)));
                    } else if let Err(e) =
                        t.file.take().ok_or_else(|| std::io::Error::other("Missing partial file")).and_then(|part| part.finish(&t.local))
                    {
                        t.fail(format!("Could not finish download: {e}"));
                    } else {
                        t.state = TransferState::Done;
                        let msg = tf!("Downloaded \"{}\" to {}", t.name, t.local.display());
                        s.log(EventKind::Good, msg);
                    }
                }
            }
            BulkS2C::ChatImageSent { id } => s.images.send_done(id),
            BulkS2C::Image { image, data } => {
                if !s.direct.receive_clip(image, &data, &self.settings) {
                    s.images.received(&self.ctx, image, data);
                }
            }
            BulkS2C::GifPreview { id, data } => s.gif.preview_received(&self.ctx, id, data),
            BulkS2C::ServerGifAdded { id, error } => s.gif.upload_done(id, error),
            BulkS2C::ImageError { image, message } => {
                if !s.direct.clip_error(image, &message) {
                    s.images.failed(image, message);
                }
            }
            BulkS2C::TransferError { id, message } if s.images.owns_send(id) => s.images.send_failed(id, message),
            BulkS2C::TransferError { id, message } => {
                if id == u32::MAX - 1 {
                    self.dlg.error = Some(message);
                    return;
                }
                if let Some(t) = s.transfers.get_mut(&id).filter(|t| t.is_running()) {
                    if matches!(t.state, TransferState::Waiting) && message == "All transfer slots in this direction are busy. Retry shortly." {
                        t.state = TransferState::Queued;
                        t.retry_after = Some(Instant::now() + std::time::Duration::from_secs(2));
                        return;
                    }
                    t.fail(message.clone());
                    let msg = tf!("Transfer of \"{}\" failed: {message}", t.name; message = message);
                    s.log(EventKind::Error, msg);
                }
            }
        }
    }

    fn handle_msg(&mut self, m: S2C) {
        let shared = self.voice_shared.clone();
        let Some(s) = &mut self.sess else { return };
        match m {
            S2C::SignInRequired { uid, server } => {
                if s.signing_in.is_some() || s.welcomed {
                    return;
                }
                self.startup_connect = None;
                s.my_uid = uid;
                s.signing_in = Some(server);
                s.account = Some(AccountState::default());
                s.account_resumed = true;
                let key = account_key(&s.req.address, &s.my_uid);
                if let Some(token) = self.settings.account_tokens.get(&key).map(|t| crate::protect::open(t)).filter(|t| !t.is_empty()) {
                    s.conn.send(C2S::ResumeAccount(token));
                } else {
                    self.dlg.account = Some(Default::default());
                    self.want_show = true;
                }
            }
            S2C::Welcome { your_id, your_uid, server, channels, clients, groups, voice, bulk_token: _ } => {
                if s.signing_in.take().is_some() {
                    self.dlg.account = None;
                    s.account = None;
                }
                s.welcomed = true;
                s.me = your_id;
                s.my_uid = your_uid;
                // Your own avatar shows at once; others arrive with AvatarInfo (servers 1.15.0+).
                crate::avatars::clear();
                let ident = self.settings.identity(s.req.identity);
                crate::avatars::set_local(&s.my_uid, ident.avatar_color, ident.avatar_bytes());
                // Direct messages are kept per server, under its verified fingerprint.
                s.server_key = self.settings.known_servers.get(&s.req.address).cloned().unwrap_or_default();
                s.restore_unread();
                s.channels = channels.into_iter().map(|c| (c.id, c)).collect();
                s.clients = clients.into_iter().map(|c| (c.id, c)).collect();
                s.groups = groups.into_iter().map(|g| (g.id, g)).collect();
                s.log(EventKind::Good, tf!("Connected to server \"{}\"", server.name));
                if !server.welcome_message.is_empty() {
                    s.log(EventKind::Info, server.welcome_message.clone());
                }
                if !server.host_message.is_empty() {
                    self.dlg.error = Some(server.host_message.clone());
                }
                let supports_limits = server_at_least(&server.version, "1.3.0");
                let accounts = server_at_least(&server.version, ACCOUNTS_SERVER);
                s.server = Some(server);
                if s.supports("1.31.0") {
                    s.conn.send(C2S::ClientTransferLimits(self.settings.transfers));
                    s.activity.configure(&self.settings, &s.conn);
                }
                // A remembered device signs in before anything else is asked for.
                if accounts && !s.account_resumed && !s.supports("1.32.0") {
                    if let Some(t) = self.settings.account_tokens.get(&account_key(&s.req.address, &s.my_uid)) {
                        s.account_resumed = true;
                        s.conn.send(C2S::ResumeAccount(crate::protect::open(t)));
                    }
                }
                if supports_limits {
                    s.conn.send(C2S::GetFileLimits);
                }
                // The Server tab's history is fetched once you may see it (`server_events`).
                s.server_history_asked = false;
                let ch = s.my_channel();
                if ch == NO_CHANNEL {
                    s.tab = ChatKey::Server;
                } else {
                    s.channel_logs.entry(ch).or_default().loading = true;
                    s.conn.send(C2S::FetchHistory { target: TextTarget::Channel(ch), before: None, limit: 50 });
                    s.fetch_pins(TextTarget::Channel(ch));
                }
                // Your status from last time (servers 1.17.0+; away works everywhere).
                match self.settings.presence {
                    Presence::Online => {}
                    Presence::Away => s.conn.send(C2S::UpdateSelf(SelfUpdate { away: Some(Some(String::new())), ..Default::default() })),
                    p if s.supports("1.17.0") => s.conn.send(C2S::SetPresence(p)),
                    _ => {}
                }
                let mut playback = Playback::default();
                for c in s.clients.values() {
                    s.bind_playback(&mut playback, &self.settings, c);
                }
                *shared.playback.lock() = playback;
                self.dlg.voice_key = Some(voice.key);
                self.dlg.voice_port = voice.udp_port;
                shared.play_tones(&[(523.0, 80), (659.0, 80), (784.0, 120)]);
                self.restart_voice();
                self.update_voice_flags();
                return;
            }
            S2C::Refused(r) => s.log(EventKind::Error, crate::i18n::server_text(&r)),
            S2C::Error(e) => {
                // This device's sign-in expired: forget it and ask for the password.
                if e.contains("sign-in has expired") {
                    self.settings.account_tokens.remove(&account_key(&s.req.address, &s.my_uid));
                    self.settings.save();
                    if self.dlg.account.is_none() && (s.account_limited() || s.account.as_ref().is_some_and(|a| a.username.is_some())) {
                        self.dlg.account = Some(Default::default());
                    }
                }
                let e = crate::i18n::server_text(&e);
                if s.signing_in.is_some() {
                    self.dlg.account.get_or_insert_with(Default::default).error = Some(e);
                    self.want_show = true;
                    return;
                }
                s.log(EventKind::Error, e.clone());
                self.dlg.error = Some(e);
            }
            S2C::Notice(n) if s.signing_in.is_some() => {
                self.dlg.account.get_or_insert_with(Default::default).notice = Some(crate::i18n::server_text(&n));
            }
            S2C::Notice(n) => s.log(EventKind::Info, crate::i18n::server_text(&n)),
            S2C::AccountPolicy(p) => s.account_policy = Some(p),
            S2C::AccountState(a) => {
                let key = account_key(&s.req.address, &s.my_uid);
                if !a.signed_in && s.account.as_ref().is_some_and(|prev| prev.signed_in) {
                    s.account_prompted = false;
                    s.recovery_codes = None;
                    s.mfa_setup = None;
                    if self.settings.account_tokens.remove(&key).is_some() {
                        self.settings.save();
                    }
                }
                // Turning MFA on signs remembered devices out (they must sign in with it).
                if a.mfa && s.account.as_ref().is_some_and(|o| !o.mfa) && self.settings.account_tokens.remove(&key).is_some() {
                    self.settings.save();
                }
                // Older servers send the account state only after Welcome.
                if !a.signed_in && a.username.is_some() && !s.account_resumed && !s.supports("1.32.0") {
                    s.account_resumed = true;
                    if let Some(t) = self.settings.account_tokens.get(&key) {
                        s.conn.send(C2S::ResumeAccount(crate::protect::open(t)));
                    }
                }
                let optional = s.account_policy.is_some_and(|p| p.mode == AccountMode::Optional);
                let resuming = s.account_resumed && self.settings.account_tokens.contains_key(&key);
                if !s.account_prompted && !a.signed_in && (a.limited || (optional && a.username.is_some())) && (a.username.is_none() || !resuming) {
                    s.account_prompted = true;
                    self.dlg.account = Some(Default::default());
                }
                // A temporary password or required MFA enrolment still needs the account page.
                if a.signed_in && (a.must_change || (a.limited && !s.account_prompted)) && self.dlg.account.is_none() {
                    self.dlg.account = Some(Default::default());
                }
                s.account_prompted |= a.signed_in;
                s.account = Some(a);
            }
            S2C::AccountToken(t) => {
                let key = account_key(&s.req.address, &s.my_uid);
                self.settings.account_tokens.insert(key, crate::protect::seal(&t));
                self.settings.save();
            }
            S2C::MfaSetup { secret, uri } => s.mfa_setup = Some((secret, uri)),
            S2C::AccountReset { uid: _, username, password } => self.dlg.account_reset = Some((username, password)),
            S2C::RecoveryCodes(codes) => {
                s.mfa_setup = None;
                s.recovery_codes = Some(codes);
            }
            S2C::HiddenChannels(list) => s.hidden_channels = list.into_iter().collect(),
            S2C::ViewingAs(groups) => s.view_as = groups,
            S2C::ServerIcon(image) => {
                s.server_icon = image
                    .as_deref()
                    .and_then(crate::avatars::decode)
                    .map(|img| self.ctx.load_texture("server-icon", img, egui::TextureOptions::LINEAR));
                if !s.server_key.is_empty() {
                    self.rail_icons.insert(s.server_key.clone(), s.server_icon.clone());
                    let p = crate::avatars::server_icon_path(&s.server_key);
                    if let Some(data) = image.filter(|_| s.server_icon.is_some()) {
                        if let Some(dir) = p.parent() {
                            let _ = std::fs::create_dir_all(dir);
                        }
                        let tmp = p.with_extension("tmp");
                        if std::fs::write(&tmp, data).is_ok() {
                            let _ = std::fs::rename(tmp, p);
                        }
                    } else {
                        let _ = std::fs::remove_file(p);
                    }
                }
            }
            S2C::TransferLimits(l) => {
                if l.valid() {
                    s.transfer_limits = Some(l);
                    s.upload_server_rate.set(l.upload_kib);
                    if let Some(d) = self.dlg.server.as_mut().filter(|d| d.transfers.is_none()) {
                        d.transfers = Some(l);
                    }
                }
            }
            S2C::Playing { client, game } => {
                if let Some(name) = game.filter(|g| s.clients.contains_key(&client) && g.len() <= 240) {
                    s.games.insert(client, name);
                } else {
                    s.games.remove(&client);
                }
            }
            S2C::DmBlocks(list) => s.blocks = list,
            S2C::OfflineVideoSent { uid, text, ts } => {
                // Without a name the conversation keeps the one it has.
                let name = s.people.iter().find(|p| p.uid == uid).map(|p| p.nickname.clone()).unwrap_or_default();
                let id = s.dm_open(&uid, &name);
                s.dm_push(
                    id,
                    ChatMessage {
                        id: 0,
                        target: TextTarget::Private(0),
                        from: Some(s.me),
                        from_uid: s.my_uid.clone(),
                        from_name: s.client_name(s.me),
                        ts,
                        text,
                    },
                );
            }
            S2C::MediaOffer { from, stream, camera } => {
                let Some(peer) = s.clients.get(&from).filter(|p| !s.blocks.contains(&p.uid)).cloned() else { return };
                if !s.direct.offer(from, stream, camera, peer.uid.clone()) {
                    s.conn.send(C2S::AnswerMedia { from, stream, accept: false });
                    return;
                }
                let dm = s.dm_open(&peer.uid, &peer.nickname);
                crate::ui::show_dm(s, dm, self.settings.dm_window);
            }
            S2C::MediaAnswer { peer, stream, accept } => s.direct.answer(&self.ctx, &s.conn, peer, stream, accept),
            S2C::MediaEnded { peer, stream } => s.direct.ended(peer, stream),
            S2C::GifSearch(provider) => s.gif.provider = Some(provider),
            S2C::Gifs { query, items, next } => s.gif.got(query, items, next),
            S2C::ServerGifs { query, items, categories, next, total } => s.gif.got_library(query, items, categories, next, total),
            // Channels that came into or went out of view (not made or deleted): no log line.
            S2C::ChannelsVisible { shown, hidden } => {
                for id in hidden {
                    s.channels.remove(&id);
                    s.channel_logs.remove(&id);
                    s.calendars.remove(&id);
                    s.polls.retain(|k| k.0 != id);
                    if s.selected == Selection::Channel(id) {
                        s.selected = Selection::Server;
                    }
                }
                for c in shown {
                    s.channels.insert(c.id, c);
                }
            }
            S2C::Pong(t) => {
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
                s.tcp_ping = now.saturating_sub(t) as u32;
            }
            S2C::ServerUpdated(info) => {
                s.log(EventKind::Info, t!("Server settings were changed"));
                s.server = Some(info);
            }
            S2C::ChannelCreated(c) => {
                s.log(EventKind::Info, tf!("Channel \"{}\" was created", c.name));
                s.channels.insert(c.id, c);
            }
            S2C::ChannelEdited(c) => {
                s.channels.insert(c.id, c);
            }
            S2C::ChannelDeleted(id) => {
                s.calendars.remove(&id);
                s.polls.retain(|k| k.0 != id);
                if let Some(c) = s.channels.remove(&id) {
                    s.log(EventKind::Info, tf!("Channel \"{}\" was deleted", c.name));
                }
                s.channel_logs.remove(&id);
                if s.selected == Selection::Channel(id) {
                    s.selected = Selection::Server;
                }
            }
            S2C::ClientJoined(c) => {
                s.bind_playback(&mut shared.playback.lock(), &self.settings, &c);
                if c.channel == s.my_channel() && c.channel != NO_CHANNEL && c.id != s.me {
                    shared.play_tones(JOIN_TONES);
                }
                s.log(EventKind::Good, format!("\"{}\" connected", c.nickname));
                s.clients.insert(c.id, c);
            }
            S2C::ClientLeft { id, reason } => {
                s.games.remove(&id);
                s.direct.peer_left(id);
                if s.clients.get(&id).map(|c| c.channel == s.my_channel() && c.channel != NO_CHANNEL && id != s.me).unwrap_or(false) {
                    shared.play_tones(LEAVE_TONES);
                }
                if let Some(c) = s.clients.remove(&id) {
                    let text = match reason {
                        LeaveReason::Disconnected(m) if m.is_empty() => format!("\"{}\" disconnected", c.nickname),
                        LeaveReason::Disconnected(m) => format!("\"{}\" disconnected ({m})", c.nickname),
                        LeaveReason::Kicked { by, reason } => tf!("\"{}\" was kicked from the server by {by} ({reason})", c.nickname; by = by, reason = reason),
                        LeaveReason::Banned { by, reason } => tf!("\"{}\" was banned by {by} ({reason})", c.nickname; by = by, reason = reason),
                        LeaveReason::TimedOut => tf!("\"{}\" timed out", c.nickname),
                    };
                    s.log(EventKind::Info, text);
                }
                s.watching.remove(&id);
                s.presences.remove(&id);
                s.viewer.clear(id);
                s.cameras.remove(&id);
                s.camera_viewer.clear(id);
                self.textures.remove(&id);
                shared.stop_stream_audio(id);
                shared.playback.lock().forget(id);
                shared.talking.lock().remove(&id);
                if s.selected == Selection::Client(id) {
                    s.selected = Selection::Server;
                }
            }
            S2C::ClientMoved { id, channel, by } => {
                let my_channel = s.my_channel();
                let was_here = s.clients.get(&id).map(|c| c.channel == my_channel).unwrap_or(false);
                let name = s.client_name(id);
                let cname = s.channels.get(&channel).map(|c| c.name.clone()).unwrap_or_default();
                if let Some(c) = s.clients.get_mut(&id) {
                    c.channel = channel;
                }
                if id == s.me {
                    // Event and calendar IDs are local to a channel. Never carry
                    // an open editor or an invitation list into a different one.
                    if channel != my_channel {
                        s.cal_ui = Default::default();
                        s.calendar_asked = None;
                        if my_channel != NO_CHANNEL {
                            s.calendars.remove(&my_channel);
                        }
                        s.polls.moved_to(channel);
                    }
                    match by {
                        Some(by) => s.log(EventKind::Warn, tf!("You were moved to \"{cname}\" by {by}"; cname = cname, by = by)),
                        None if channel == NO_CHANNEL => s.log(EventKind::Info, t!("You left the channel (still on the server)").to_string()),
                        None => s.log(EventKind::Info, tf!("You switched to channel \"{cname}\""; cname = cname)),
                    }
                    // Pictures of the old channel's cameras go (the server turned mine off).
                    let cams: Vec<ClientId> = s.cameras.keys().copied().collect();
                    for c in cams {
                        s.camera_viewer.clear(c);
                    }
                    s.camera_asked.clear();
                    s.camera_focus = None;
                    // Stop watching streams from the old channel.
                    let ids: Vec<ClientId> = s.watching.drain().collect();
                    for w in ids {
                        s.viewer.clear(w);
                        shared.stop_stream_audio(w);
                        self.textures.remove(&w);
                    }
                    s.pins_open = false;
                    // A call I started: its channel is ready, invite the conversation.
                    if s.pending_call.as_ref().is_some_and(|p| s.channels.get(&channel).is_some_and(|c| c.name == p.1)) {
                        if let Some((dm, _, pw)) = s.pending_call.take() {
                            let target = s.dm_target(dm);
                            s.conn.send(C2S::SendText { target, text: format!("📞 I started a call (join it with Voxa 1.29.0 or newer)\n[voxa-call:{channel}:{pw}]") });
                        }
                    }
                    if channel == NO_CHANNEL {
                        // On the server, in no channel: only the server chat and messages.
                        if s.tab == ChatKey::Channel {
                            s.tab = ChatKey::Server;
                        }
                    } else {
                        let log = s.channel_logs.entry(channel).or_default();
                        *log = ChatLog { loading: true, ..Default::default() };
                        s.conn.send(C2S::FetchHistory { target: TextTarget::Channel(channel), before: None, limit: 50 });
                        s.fetch_pins(TextTarget::Channel(channel));
                    }
                } else {
                    // Outside a channel nobody joins or leaves "your" channel.
                    let in_channel = my_channel != NO_CHANNEL;
                    if in_channel && channel == my_channel {
                        shared.play_tones(JOIN_TONES);
                    } else if in_channel && was_here {
                        shared.play_tones(LEAVE_TONES);
                    }
                    if channel != my_channel && s.watching.remove(&id) {
                        s.viewer.clear(id);
                        shared.stop_stream_audio(id);
                        self.textures.remove(&id);
                    }
                    if let Some(by) = by {
                        s.log(EventKind::Info, tf!("\"{name}\" was moved to \"{cname}\" by {by}"; name = name, cname = cname, by = by));
                    }
                }
            }
            S2C::ClientUpdated(c) => {
                if s.clients.get(&c.id).is_none_or(|old| old.uid != c.uid) {
                    s.bind_playback(&mut shared.playback.lock(), &self.settings, &c);
                }
                if let Some(old) = s.clients.get(&c.id).cloned() {
                    if old.talk_request.is_none() && c.talk_request.is_some() && c.channel == s.my_channel() {
                        let msg = c.talk_request.clone().unwrap_or_default();
                        s.log(EventKind::Warn, tf!("\"{}\" requests talk power: {msg}", c.nickname; msg = msg));
                    }
                    if old.nickname != c.nickname {
                        s.log(EventKind::Info, tf!("\"{}\" is now known as \"{}\"", old.nickname, c.nickname));
                    }
                    if old.streaming.is_none() && c.streaming.is_some() && c.id != s.me {
                        s.log(EventKind::Info, tf!("\"{}\" started sharing their screen", c.nickname));
                    }
                    if old.streaming.is_some() && c.streaming.is_none() && s.watching.remove(&c.id) {
                        s.viewer.clear(c.id);
                        self.voice_shared.stop_stream_audio(c.id);
                        self.textures.remove(&c.id);
                    }
                }
                s.clients.insert(c.id, c);
            }
            S2C::Text(msg) => {
                let from_me = msg.from == Some(s.me);
                if let TextTarget::Private(other) = msg.target {
                    // Direct message: kept by the other person's identity, saved on this PC.
                    let (uid, name) = if from_me {
                        (s.clients.get(&other).map(|c| c.uid.clone()).unwrap_or_default(), s.client_name(other))
                    } else {
                        (msg.from_uid.clone(), msg.from_name.clone())
                    };
                    if uid.is_empty() {
                        return;
                    }
                    let id = s.dm_open(&uid, &name);
                    s.dm_push(id, msg);
                    if s.dm_arrived(id, from_me, self.settings.dm_window, self.settings.presence == Presence::Busy) {
                        shared.play_tones(MESSAGE_TONES);
                    }
                    return;
                }
                // A group chat message (servers 1.19.0+).
                if let TextTarget::Group(gid) = msg.target {
                    let id = match s.group_index(gid) {
                        Some(i) => i,
                        // A chat we were not told about yet: shown under a plain name.
                        None => s.group_conv(GroupChatInfo { id: gid, name: "Group chat".into(), owner: String::new(), members: Vec::new(), created: 0 }, true),
                    };
                    s.dms[id].open = true;
                    let from_me = msg.from_uid == s.my_uid;
                    s.dm_push(id, msg);
                    if s.dm_arrived(id, from_me, self.settings.dm_window, self.settings.presence == Presence::Busy) {
                        shared.play_tones(MESSAGE_TONES);
                    }
                    return;
                }
                let key = if matches!(msg.target, TextTarget::Server) { ChatKey::Server } else { ChatKey::Channel };
                let log = match msg.target {
                    TextTarget::Channel(ch) => s.channel_logs.entry(ch).or_default(),
                    _ => &mut s.server_log,
                };
                log.lines.push(ChatLine::Msg(msg));
                if s.tab != key {
                    log.unread += 1;
                }
            }
            S2C::People(people) => {
                s.people = people;
            }
            S2C::EventInvitations(mut list) => {
                list.truncate(MAX_EVENT_INBOX);
                list.retain(|i| !s.blocks.contains(&i.from_uid) && i.from_uid != s.my_uid);
                let new: Vec<String> = list.iter().filter(|i| !s.invitations.contains(i)).map(|i| tf!("{} invited you to an event", i.from_name)).collect();
                s.invitations = list;
                self.inbox_news(crate::inbox::Tab::Invites, new);
            }
            S2C::PollInvitations(mut list) => {
                list.truncate(MAX_EVENT_INBOX);
                list.retain(|i| !s.blocks.contains(&i.from_uid) && i.from_uid != s.my_uid);
                let known = std::mem::replace(&mut s.polls.invitations, list);
                let new: Vec<String> = s.polls.invitations.iter().filter(|i| !known.contains(i) && s.polls.awaits_me(i)).map(|i| tf!("{} invited you to a poll", i.from_name)).collect();
                let here = s.my_channel();
                s.polls.moved_to(here);
                self.inbox_news(crate::inbox::Tab::Invites, new);
            }
            S2C::Polls(list) => s.polls.update(list),
            S2C::PollVoters { channel, id, voters } => {
                let key = (channel, id);
                if let (Some(d), Some(p)) = (self.dlg.poll_voters.as_mut().filter(|d| d.key == key), s.polls.get(key)) {
                    d.fill(p, voters);
                }
            }
            S2C::EventInvitesSent { sent, skipped } => {
                let text = tf!("Invitations sent: {} · skipped: {}", sent, skipped);
                s.log(if skipped == 0 { EventKind::Good } else { EventKind::Warn }, text.clone());
                // Calendars show it themselves; for a poll it goes next to the Inbox button.
                if !s.calendar_open && !s.server_calendar_open {
                    s.announce(None, text.clone());
                }
                s.invitation_status = Some((text, Instant::now()));
            }
            S2C::OfflineMessages(msgs) => {
                let n = msgs.len();
                for m in msgs {
                    let id = s.dm_open(&m.from_uid, &m.from_name);
                    let msg = ChatMessage { id: 0, target: TextTarget::Private(0), from: None, from_uid: m.from_uid, from_name: m.from_name, ts: m.ts, text: m.text };
                    s.dm_push(id, msg);
                    s.dms[id].log.unread += 1;
                }
                s.save_unread();
                let text = tf!("{n} direct message(s) arrived while you were away"; n = n);
                s.log(EventKind::Good, text.clone());
                self.inbox_news(crate::inbox::Tab::Messages, vec![text]);
            }
            S2C::MessageEdited { target, id, text, edited_at } => {
                if let Some(log) = s.log_for(target) {
                    for l in log.lines.iter_mut() {
                        if let ChatLine::Msg(m) = l {
                            if m.id == id {
                                m.text = text.clone();
                            }
                        }
                    }
                    log.edited.insert(id, edited_at);
                }
                if let Some(p) = s.pins.get_mut(&target) {
                    for x in p.iter_mut().filter(|x| x.message.id == id) {
                        x.message.text = text.clone();
                    }
                }
            }
            S2C::EditedMessages { target, edits } => {
                if let Some(log) = s.log_for(target) {
                    log.edited.extend(edits);
                }
            }
            S2C::AvatarInfo(metas) => {
                for m in &metas {
                    crate::avatars::set_meta(&m.uid, m.color, m.image);
                }
                // The first list after connecting: give the server your avatar if it differs.
                if !s.avatars_synced {
                    s.avatars_synced = true;
                    let ident = self.settings.identity(s.req.identity);
                    let image = ident.avatar_bytes();
                    let hash = image.as_deref().map(voxa_proto::avatar_hash).unwrap_or(0);
                    let server = metas.iter().find(|m| m.uid == s.my_uid).map(|m| (m.color, m.image)).unwrap_or((None, 0));
                    let local_empty = ident.avatar_color.is_none() && image.is_none();
                    if server != (ident.avatar_color, hash) && local_empty && server != (None, 0) {
                        // Set elsewhere (another PC, the web page): keep it with this identity.
                        let idx = s.req.identity;
                        if let Some(i) = self.settings.identities.get_mut(idx) {
                            i.avatar_color = server.0;
                        }
                        self.settings.save();
                        if server.1 != 0 {
                            s.adopt_avatar = true;
                            s.conn.send(C2S::GetAvatar(s.my_uid.clone()));
                        }
                    } else {
                        if server != (ident.avatar_color, hash) {
                            s.conn.send(C2S::SetAvatar { color: ident.avatar_color, image: image.clone() });
                        }
                        crate::avatars::set_local(&s.my_uid, ident.avatar_color, image);
                    }
                }
            }
            S2C::ServerOptions(o) => {
                // Sent right after the welcome: report this PC's hardware tokens (once).
                // The tokens are bound to the fingerprint Voxa verified (pinned on first
                // connect), not the one the server claims, so a server cannot pose as another
                // to get tokens that would match there.
                if s.server_options.is_none() && !s.server_key.is_empty() {
                    s.conn.send(C2S::Hardware(crate::hardware::tokens(&s.server_key)));
                }
                s.server_options = Some(o);
            }
            S2C::BannedHardware(ids) => s.hw_bans = ids.into_iter().collect(),
            S2C::GroupChats(list) => {
                for info in list {
                    let id = s.group_conv(info, false);
                    s.dms[id].open |= s.dms[id].log.unread > 0;
                }
                // What is left was in chats that are gone.
                s.unread_before.clear();
            }
            S2C::GroupChatUpdated(info) => {
                let known = s.group_index(info.id).is_some();
                let mine = info.owner == s.my_uid;
                let names: Vec<String> = info.members.iter().map(|(_, n)| n.clone()).collect();
                // Only a new group chat opens; changes (a rename, people added) don't reopen
                // one you closed.
                let id = s.group_conv(info, !known);
                if !known {
                    let text = if mine { tf!("You started this group chat with {}", names.join(", ")) } else { tf!("You were added to this group chat ({})", names.join(", ")) };
                    s.dms[id].log.lines.push(ChatLine::Event { ts: now_unix(), text, kind: EventKind::Info });
                    // The one you just made opens right away.
                    if mine && std::mem::take(&mut s.dm_win.pending_group) {
                        s.dm_win.sel = Some(id);
                    }
                }
            }
            S2C::GroupChatLeft(gid) => {
                if let Some(i) = s.group_index(gid) {
                    let d = &mut s.dms[i];
                    d.left = true;
                    d.open = false;
                    d.log.lines.push(ChatLine::Event { ts: now_unix(), text: "You left this group chat".into(), kind: EventKind::Info });
                }
            }
            S2C::Calendar { channel, calendars, events } => {
                // New events in my channel are announced in its chat.
                if channel == s.my_channel() {
                    if let Some(old) = s.calendars.get(&channel) {
                        for e in events.iter().filter(|e| !old.events.iter().any(|o| o.id == e.id)) {
                            let text = format!("{} arranged \"{}\" for {}", e.created_by, e.title, crate::calendar::when(e.start));
                            s.channel_logs.entry(channel).or_default().lines.push(ChatLine::Event { ts: now_unix(), text, kind: EventKind::Good });
                        }
                    }
                }
                s.calendars.insert(channel, crate::calendar::CalendarData { calendars, events, meet: Default::default() });
            }
            S2C::ServerCalendar { calendars, events, meet } => {
                // New events are announced (in the open chat), like a channel's.
                if let Some(old) = s.calendars.get(&SERVER_CALENDAR) {
                    let new: Vec<String> = events.iter().filter(|e| !old.events.iter().any(|o| o.id == e.id)).map(|e| format!("{} arranged \"{}\" for {} in the server calendar", e.created_by, e.title, crate::calendar::when(e.start))).collect();
                    for text in new {
                        s.log(EventKind::Good, &text);
                    }
                }
                s.calendars.insert(SERVER_CALENDAR, crate::calendar::CalendarData { calendars, events, meet: meet.into_iter().collect() });
            }
            S2C::Cameras(list) => {
                s.cameras = list.into_iter().collect();
            }
            S2C::CameraChanged { client, camera } => match camera {
                Some(info) => {
                    s.cameras.insert(client, info);
                }
                None => {
                    s.cameras.remove(&client);
                    s.camera_viewer.clear(client);
                    s.camera_asked.remove(&client);
                    if s.camera_focus == Some(client) {
                        s.camera_focus = None;
                    }
                    // The server turned mine off (I left the channel).
                    if client == s.me && s.camera.take().is_some() {
                        s.log(EventKind::Info, t!("Your camera was turned off").to_string());
                    }
                }
            },
            S2C::ClientPresence { id, presence } => {
                if presence == Presence::Online {
                    s.presences.remove(&id);
                } else {
                    s.presences.insert(id, presence);
                }
            }
            S2C::AvatarImage { uid, image, data } => {
                if uid == s.my_uid && s.adopt_avatar && voxa_proto::avatar_hash(&data) == image && crate::avatars::decode(&data).is_some() {
                    s.adopt_avatar = false;
                    use base64::Engine;
                    let idx = s.req.identity;
                    if let Some(i) = self.settings.identities.get_mut(idx) {
                        i.avatar_image = Some(base64::engine::general_purpose::STANDARD.encode(&data));
                    }
                    self.settings.save();
                }
                crate::avatars::set_image(&uid, image, data);
            }
            S2C::OfflineQueued { to_uid, ts } => {
                if let Some(d) = s.dms.iter_mut().find(|d| d.uid == to_uid) {
                    let text = tf!("{} is offline: your message will be delivered when they come online", d.name);
                    d.log.lines.push(ChatLine::Event { ts, text, kind: EventKind::Info });
                }
            }
            S2C::History { target, messages, complete } => {
                let log = match target {
                    TextTarget::Server => &mut s.server_log,
                    TextTarget::Channel(ch) => s.channel_logs.entry(ch).or_default(),
                    TextTarget::Private(_) | TextTarget::Group(_) => return,
                };
                log.loading = false;
                log.complete = complete;
                log.merge(messages);
            }
            S2C::MessageDeleted { target, id } => {
                let log = match target {
                    TextTarget::Server => Some(&mut s.server_log),
                    TextTarget::Channel(ch) => s.channel_logs.get_mut(&ch),
                    _ => None,
                };
                if let Some(log) = log {
                    log.lines.retain(|l| !matches!(l, ChatLine::Msg(m) if m.id == id));
                }
                if let Some(p) = s.pins.get_mut(&target) {
                    p.retain(|x| x.message.id != id);
                }
                if let TextTarget::Channel(ch) = target {
                    s.polls.retain(|k| k != (ch, id));
                }
            }
            S2C::Poked { from, from_name, message } => {
                let _ = from;
                shared.play_tones(&[(988.0, 90), (0.0, 40), (988.0, 90), (0.0, 40), (1319.0, 160)]);
                s.log(EventKind::Warn, tf!("\"{from_name}\" poked you: {message}"; from_name = from_name, message = message));
                // Do not disturb: the poke is only logged.
                if self.settings.presence != Presence::Busy {
                    self.dlg.pokes.push((from_name, message));
                    self.want_show = true;
                    self.ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational));
                }
            }
            S2C::Kicked(_) => {}
            S2C::GroupsUpdated(groups) => {
                s.groups = groups.into_iter().map(|g| (g.id, g)).collect();
            }
            S2C::GroupMembers { group, members } => {
                if let Some(d) = &mut self.dlg.groups {
                    if d.selected == Some(group) {
                        d.members = members;
                    }
                }
            }
            S2C::BanList(list) => {
                if let Some(d) = &mut self.dlg.bans {
                    d.list = list;
                }
            }
            S2C::PrivilegeKeyCreated(key) => {
                if let Some(d) = &mut self.dlg.privkey_create {
                    d.result = Some(key);
                }
            }
            S2C::YourPerms(p) => {
                s.extra_perms = p;
            }
            S2C::ClientPerms { uid, perms } => {
                if let Some(d) = &mut self.dlg.client_perms {
                    if d.uid == uid {
                        d.perms = Some(perms);
                        d.edit = perms;
                    }
                }
            }
            S2C::Pins { target, pins } => {
                s.pins.insert(target, pins);
            }
            S2C::PinChanged { target, id: _, pinned, by } => {
                let log = match target {
                    TextTarget::Server => Some(&mut s.server_log),
                    TextTarget::Channel(ch) => s.channel_logs.get_mut(&ch),
                    TextTarget::Private(_) | TextTarget::Group(_) => None,
                };
                if let Some(log) = log {
                    let what = if pinned { "pinned a message to this chat" } else { "unpinned a message" };
                    log.lines.push(ChatLine::Event { ts: now_unix(), text: format!("📌 {by} {what}"), kind: EventKind::Info });
                }
                // Without "See server events" the Server tab's pins would only be refused.
                if target != TextTarget::Server || s.sees_server_events() {
                    s.fetch_pins(target);
                }
            }
            S2C::ChatCleared { target, by } => {
                s.pins.remove(&target);
                if let TextTarget::Channel(ch) = target {
                    s.polls.retain(|k| k.0 != ch);
                }
                let log = match target {
                    TextTarget::Server => Some(&mut s.server_log),
                    TextTarget::Channel(ch) => s.channel_logs.get_mut(&ch),
                    TextTarget::Private(_) | TextTarget::Group(_) => None,
                };
                if let Some(log) = log {
                    log.lines.retain(|l| !matches!(l, ChatLine::Msg(_)));
                    log.complete = true;
                    log.lines.push(ChatLine::Event { ts: now_unix(), text: tf!("{by} cleared the chat history"; by = by), kind: EventKind::Warn });
                }
            }
            S2C::FileLimits(l) => {
                s.file_limits = Some(l);
                if let Some(d) = &mut self.dlg.server {
                    d.set_limits(l);
                }
            }
            S2C::FileList { channel, path, entries } => {
                // Recursive folder download: queue the files, descend into sub-folders.
                if let Some(local) = s.pending_downloads.remove(&(channel, path.clone())) {
                    let depth = path.split('/').filter(|p| !p.is_empty()).count();
                    for e in &entries {
                        let Some(name) = safe_local_name(&e.name) else {
                            s.log(EventKind::Warn, tf!("Skipped a file with an unsafe name: \"{}\"", e.name.escape_debug()));
                            continue;
                        };
                        let remote = format!("{path}/{name}");
                        if e.is_dir {
                            if depth >= MAX_DOWNLOAD_DEPTH {
                                s.log(EventKind::Warn, tf!("Skipped \"{remote}\": folders are nested too deeply"; remote = remote));
                                continue;
                            }
                            let sub = local.join(name);
                            let _ = std::fs::create_dir_all(&sub);
                            s.pending_downloads.insert((channel, remote.clone()), sub);
                            s.conn.send(C2S::FileList { channel, path: remote });
                        } else {
                            s.queue_download(channel, remote, local.join(name));
                        }
                    }
                }
                if let Some(fb) = &mut self.dlg.files {
                    if fb.channel == channel && fb.path == path {
                        // Row numbers change with a new listing (shift-click ranges use them).
                        fb.anchor = None;
                        fb.entries = entries;
                        fb.loading = false;
                    }
                }
            }
        }
        self.update_voice_flags();
    }

    /// Something new is waiting in the Inbox: counted on its button, and unless I am busy
    /// announced next to it with a sound.
    fn inbox_news(&mut self, tab: crate::inbox::Tab, lines: Vec<String>) {
        let Some(s) = self.sess.as_mut().filter(|_| !lines.is_empty() && self.settings.presence != Presence::Busy) else { return };
        for line in lines {
            s.announce(Some(tab), line);
        }
        self.voice_shared.play_tones(MESSAGE_TONES);
        self.want_show = true;
        self.ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational));
    }

    /// Brings the chat or calendar of the server into view: from Home, a full-screen
    /// stream or video, or a side panel of a phone.
    pub fn show_main_view(&mut self) {
        self.home = false;
        self.mobile_drawer = crate::ui::Drawer::None;
        self.fullscreen_stream = None;
        self.player.full = false;
    }

    /// Queues a file upload into `dir` of a channel (started by `pump_transfers`).
    pub fn start_upload(&mut self, channel: ChannelId, dir: &str, local: std::path::PathBuf) {
        if let Some(s) = &mut self.sess {
            s.queue_upload(channel, dir, local);
        }
    }

    /// Queues a download of `remote` to the local file `local`.
    pub fn start_download(&mut self, channel: ChannelId, remote: String, local: std::path::PathBuf) {
        if let Some(s) = &mut self.sess {
            s.queue_download(channel, remote, local);
        }
    }

    /// Uploads a whole local folder (recursively, keeping its structure) into `dir`.
    pub fn upload_folder(&mut self, channel: ChannelId, dir: &str, root: std::path::PathBuf) {
        let Some(s) = &mut self.sess else { return };
        let name = root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "folder".into());
        let base = if dir.is_empty() { name.clone() } else { format!("{dir}/{name}") };
        s.conn.send(C2S::FileMkdir { channel, path: base.clone() });
        let mut stack = vec![(root, base)];
        let (mut files, mut folders) = (0usize, 0usize);
        while let Some((local_dir, remote_dir)) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&local_dir) else { continue };
            let mut entries: Vec<_> = rd.flatten().collect();
            entries.sort_by_key(|e| e.file_name());
            for e in entries {
                let name = e.file_name().to_string_lossy().to_string();
                let Ok(ft) = e.file_type() else { continue };
                if ft.is_dir() {
                    let sub = format!("{remote_dir}/{name}");
                    // Create it explicitly so empty folders are kept too.
                    s.conn.send(C2S::FileMkdir { channel, path: sub.clone() });
                    stack.push((e.path(), sub));
                    folders += 1;
                } else if ft.is_file() {
                    s.queue_upload(channel, &remote_dir, e.path());
                    files += 1;
                }
            }
        }
        s.log(EventKind::Info, tf!("Uploading folder \"{name}\": {files} file(s) in {} folder(s)", folders + 1; name = name, files = files));
    }

    /// Downloads several files / folders into a local destination folder. Folders are
    /// listed on the server and downloaded recursively.
    pub fn download_many(&mut self, channel: ChannelId, items: Vec<(String, bool)>, dest: std::path::PathBuf) {
        let Some(s) = &mut self.sess else { return };
        for (remote, is_dir) in items {
            let name = remote.rsplit('/').next().unwrap_or(&remote).to_string();
            let Some(name) = safe_local_name(&name) else {
                s.log(EventKind::Warn, tf!("Skipped a file with an unsafe name: \"{}\"", name.escape_debug()));
                continue;
            };
            let local = dest.join(name);
            if is_dir {
                let _ = std::fs::create_dir_all(&local);
                s.pending_downloads.insert((channel, remote.clone()), local);
                s.conn.send(C2S::FileList { channel, path: remote });
            } else {
                s.queue_download(channel, remote, local);
            }
        }
    }

    /// Restarts a failed transfer with the same file and destination.
    pub fn retry_transfer(&mut self, id: u32) {
        let Some(s) = &mut self.sess else { return };
        let Some(t) = s.transfers.remove(&id) else { return };
        if t.upload {
            let dir = t.remote.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default();
            s.queue_upload(t.channel, &dir, t.local);
        } else {
            s.queue_download(t.channel, t.remote, t.local);
        }
    }

    pub fn cancel_transfer(&mut self, id: u32) {
        let Some(s) = &mut self.sess else { return };
        if let Some(t) = s.transfers.get_mut(&id) {
            if matches!(t.state, TransferState::Queued) {
                t.state = TransferState::Failed(t!("Cancelled").into());
            } else if t.is_running() {
                t.fail("Cancelled");
                s.conn.bulk_control(BulkC2S::Cancel { id });
            }
        }
    }

    /// Starts queued transfers within both personal and server limits.
    fn pump_transfers(&mut self) {
        let Some(s) = &mut self.sess else { return };
        if !s.bulk_ready {
            return;
        }
        let mut queued = Vec::new();
        for upload in [true, false] {
            let limit = |l: voxa_proto::transfers::TransferLimits| if upload { l.uploads } else { l.downloads };
            let safety = if upload { 8 } else { 64 };
            let cap = [Some(self.settings.transfers), s.transfer_limits]
                .into_iter()
                .flatten()
                .map(limit)
                .filter(|n| *n > 0)
                .map(usize::from)
                .fold(safety, usize::min);
            let active = s.transfers.values().filter(|t| t.upload == upload && t.is_running()).count();
            queued.extend(
                s.transfers
                    .iter()
                    .filter(|(_, t)| {
                        t.upload == upload && matches!(t.state, TransferState::Queued) && t.retry_after.is_none_or(|when| Instant::now() >= when)
                    })
                    .take(cap.saturating_sub(active))
                    .map(|(&id, _)| id),
            );
        }
        let limit = s.file_limits.map(|l| l.max_upload_mb).unwrap_or(0);
        for id in queued {
            let Some(t) = s.transfers.get_mut(&id) else { continue };
            if t.upload {
                let size = match std::fs::metadata(&t.local) {
                    Ok(m) => m.len(),
                    Err(e) => {
                        t.state = TransferState::Failed(tf!("Cannot read file: {e}"; e = e));
                        continue;
                    }
                };
                t.size = size;
                if limit > 0 && size > limit.saturating_mul(1024 * 1024) {
                    t.state = TransferState::Failed(tf!(
                        "File is larger than the server limit ({})",
                        crate::ui::fmt_size(limit.saturating_mul(1024 * 1024))
                    ));
                    continue;
                }
                t.state = TransferState::Waiting;
                t.last_change = Instant::now();
                s.conn.bulk_control(BulkC2S::UploadBegin { id, channel: t.channel, path: t.remote.clone(), size, overwrite: true });
            } else {
                t.state = TransferState::Waiting;
                t.last_change = Instant::now();
                s.conn.bulk_control(BulkC2S::Download { id, channel: t.channel, path: t.remote.clone() });
            }
        }
    }

    /// Fails transfers that made no progress for a while instead of hanging forever.
    fn transfer_watchdog(&mut self) {
        let Some(s) = &mut self.sess else { return };
        let mut stalled = Vec::new();
        for (id, t) in s.transfers.iter_mut().filter(|(_, t)| t.is_running()) {
            let done = t.done.load(Ordering::Relaxed);
            if done != t.last_done {
                t.last_done = done;
                t.last_change = Instant::now();
            } else if t.last_change.elapsed() > TRANSFER_STALL {
                t.fail("Stalled (no data for 60 s) - click Retry");
                stalled.push(*id);
            }
        }
        for id in stalled {
            s.conn.bulk_control(BulkC2S::Cancel { id });
            let name = s.transfers.get(&id).map(|t| t.name.clone()).unwrap_or_default();
            s.log(EventKind::Warn, tf!("Transfer of \"{name}\" stalled and was stopped"; name = name));
        }
    }
}

/// Android: Voxa while it is not on screen (the service that keeps it alive is in
/// `crate::background`, and `crate::pump` runs `background_tick`).
#[cfg(target_os = "android")]
impl VoxaApp {
    /// Voxa left the screen (another app is shown, or the screen is off), or is back on it.
    pub fn set_background(&mut self, background: bool) {
        if self.background == background {
            return;
        }
        self.background = background;
        if let Some(s) = &mut self.sess {
            if background {
                // Android gives the camera only to the app on screen.
                if s.camera.take().is_some() {
                    s.conn.send(C2S::StopCamera);
                    s.camera_viewer.clear(s.me);
                    s.log(EventKind::Info, t!("Your camera was turned off"));
                }
                s.direct.left_screen(&s.conn);
            } else {
                // The others' cameras start from a full picture: what came in meanwhile
                // was not put together.
                let ch = s.my_channel();
                let cameras: Vec<ClientId> =
                    s.cameras.keys().copied().filter(|id| *id != s.me && s.clients.get(id).is_some_and(|c| c.channel == ch)).collect();
                for id in cameras {
                    s.camera_viewer.clear(id);
                    let _ = s.conn.bulk_ctl.send(BulkC2S::RequestCameraKeyframe(id));
                }
                s.camera_asked.clear();
            }
        }
        // Screen shares stop coming in at once, and come back with Voxa.
        self.sync_stage();
    }

    /// There is something to keep going while Voxa is not on screen: a connection its
    /// owner wants kept (Options ▸ Application), or a screen share - that one is always
    /// made from another app.
    pub fn works_in_background(&self) -> bool {
        self.sess.as_ref().is_some_and(|s| self.settings.run_in_background || s.streamer.is_some() || s.direct.capturing())
    }

    /// One round of `tick` while Voxa has no window, and so no frames.
    pub fn background_tick(&mut self) {
        let ctx = self.ctx.clone();
        let mut input = egui::RawInput { focused: false, ..Default::default() };
        input.viewports.insert(egui::ViewportId::ROOT, egui::ViewportInfo { focused: Some(false), occluded: Some(true), ..Default::default() });
        // What the round asks of the window (there is none) is dropped.
        let _ = ctx.run_logic(&input, |ctx| self.tick(ctx));
    }

    /// The service and its notification follow the connection, and the notification's
    /// Disconnect button is obeyed.
    fn sync_background_service(&mut self) {
        if crate::background::take_disconnect() {
            self.disconnect("Leaving");
        }
        let notice = self.sess.as_ref().filter(|s| s.welcomed && self.settings.run_in_background).map(|s| {
            // Names are the server's: one line of sensible length each.
            let name = |text: &str| -> String { text.chars().filter(|c| !c.is_control()).take(80).collect() };
            let server = name(s.server.as_ref().map(|i| i.name.as_str()).unwrap_or_default());
            match s.channels.get(&s.my_channel()) {
                Some(c) if s.my_channel() != NO_CHANNEL => crate::background::Notice {
                    title: crate::i18n::system_text("📶 Voice Connected"),
                    text: format!("{} / {server}", name(&c.name)),
                },
                _ => crate::background::Notice {
                    title: crate::i18n::system_text("🌐 Connected"),
                    text: crate::i18n::system_text("Not in a channel / {srv}").replace("{srv}", &server),
                },
            }
        });
        crate::background::sync(notice, !self.background);
    }
}

impl VoxaApp {
    /// What Voxa does whether it is seen or not: network events, pokes, tray clicks and
    /// transfers. Runs before every frame, while the window is hidden in the tray, and on
    /// Android while Voxa is in the background.
    pub fn tick(&mut self, ctx: &egui::Context) {
        let covered = self.home || self.fullscreen_stream.is_some() || (self.player.full && self.player.video.is_some());
        let seen = !self.hidden && !self.background && !covered && ctx.input(|i| i.viewport().visible()) != Some(false);
        if let Some(s) = &mut self.sess {
            s.chat_seen = seen && !s.calendar_open && !s.server_calendar_open;
        }
        self.process_events();
        if let Some(s) = self.sess.as_mut().filter(|s| s.welcomed && s.supports("1.31.0")) {
            s.direct.tick(&s.conn, ctx);
        }
        self.handle_tray(ctx);
        self.handle_hotkeys();
        self.auto_away();
        // What the voice and sound threads need to know.
        let no_channel = self.sess.as_ref().map(|s| s.welcomed && s.my_channel() == NO_CHANNEL).unwrap_or(false);
        self.voice_shared.no_channel.store(no_channel, Ordering::Relaxed);
        // Alone in the channel (or only with web pages / people whose speakers are muted,
        // who get no voice): talking is not sent to the server at all.
        let no_listeners = self
            .sess
            .as_ref()
            .map(|s| {
                let ch = s.my_channel();
                s.welcomed && ch != NO_CHANNEL && !s.clients.values().any(|c| c.id != s.me && c.channel == ch && c.platform != "Web" && !c.output_muted)
            })
            .unwrap_or(false);
        self.voice_shared.no_listeners.store(no_listeners, Ordering::Relaxed);
        self.voice_shared.busy.store(self.settings.presence == Presence::Busy, Ordering::Relaxed);
        // Avatar pictures that were drawn but are not here yet.
        let wants = crate::avatars::take_wants();
        if let Some(s) = self.sess.as_ref().filter(|s| s.supports("1.15.0")) {
            for uid in wants {
                s.conn.send(C2S::GetAvatar(uid));
            }
        }
        self.transfer_watchdog();
        self.pump_transfers();
        // Keep the watchdog ticking (also while hidden in the tray) during transfers.
        if self.sess.as_ref().map(|s| s.transfers.values().any(|t| t.is_running() || matches!(t.state, TransferState::Queued))).unwrap_or(false) {
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        }
        if self.settings.auto_update {
            self.updater.auto_check();
        }
        self.startup_retry(ctx);
        if let Some(s) = &mut self.sess {
            s.server_events();
            for r in s.calendar_tick() {
                s.channel_logs.entry(s.my_channel()).or_default().lines.push(ChatLine::Event { ts: now_unix(), text: tf!("Reminder - {r}"; r = r), kind: EventKind::Warn });
                self.voice_shared.play_tones(MESSAGE_TONES);
            }
        }
        if self.hide_frames > 0 {
            self.hide_frames -= 1;
            if self.hidden {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            }
            ctx.request_repaint();
        }
        match self.updater.get() {
            crate::updater::UpdState::Available(_) if !self.update_notified => {
                self.update_notified = true;
                self.dlg.update = true;
            }
            crate::updater::UpdState::Installing if !self.quitting => {
                // The installer replaces voxa.exe and starts it again afterwards.
                self.quitting = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            _ => {}
        }
        #[cfg(target_os = "android")]
        self.sync_background_service();
    }
}

impl eframe::App for VoxaApp {
    /// Runs before every frame and also while the window is hidden in the tray, so
    /// network events, pokes and tray clicks are handled without a visible window.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.limit_frame_rate();
        self.tick(ctx);
    }

    #[cfg(target_os = "android")]
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        self.touch.hook(ctx, raw_input);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        // Android: the microphone permission, and the on-screen keyboard while typing.
        #[cfg(target_os = "android")]
        crate::mobile::ask_startup_permissions();
        crate::ui::draw(self, ui);
        self.player.sync(ui.ctx(), frame);
        let actions: Vec<crate::ui::Action> = std::mem::take(&mut self.actions);
        for a in actions {
            crate::ui::apply(self, a);
        }
        // After the actions, so their copies ("Copy text") reach Android's clipboard too.
        #[cfg(target_os = "android")]
        {
            self.touch.after_frame(ui.ctx());
            crate::mobile::keyboard(ui.ctx().text_edit_focused());
        }
        // Keep talk indicators and meters fresh.
        if self.sess.is_some() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    fn on_exit(&mut self) {
        self.disconnect("Leaving");
        self.settings.save();
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
}

/// Guest, the server's built-in group for people with the fewest rights.
pub const GUEST_GROUP: GroupId = 3;

/// The first Voxa Server with accounts (and the account messages this Voxa speaks).
pub const ACCOUNTS_SERVER: &str = "1.25.1";

/// Where this device's account sign-in is remembered: per server and identity.
pub fn account_key(address: &str, uid: &str) -> String {
    format!("{address}|{uid}")
}

#[cfg(test)]
mod tests {
    use super::safe_local_name;

    #[test]
    fn partial_download_only_replaces_the_destination_on_success() {
        use std::{fs, io::Write};
        let dir = std::env::temp_dir().join(format!("voxa-download-{:016x}", rand::random::<u64>()));
        fs::create_dir(&dir).unwrap();
        let dest = dir.join("report.txt");
        fs::write(&dest, b"original").unwrap();
        let mut cancelled = super::PartialDownload::create(&dest).unwrap();
        cancelled.file.as_mut().unwrap().write_all(b"incomplete").unwrap();
        let scratch = cancelled.path.clone();
        drop(cancelled);
        assert!(!scratch.exists());
        assert_eq!(fs::read(&dest).unwrap(), b"original");
        let mut complete = super::PartialDownload::create(&dest).unwrap();
        complete.file.as_mut().unwrap().write_all(b"updated").unwrap();
        complete.finish(&dest).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), b"updated");
        fs::remove_file(dest).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    /// Server-provided names must never leave the chosen download folder.
    #[test]
    fn unsafe_download_names_are_rejected() {
        for bad in ["..", ".", "", "..\\x", "../x", "a/b", "a\\b", "C:\\Windows", "C:x", "\\\\server\\share", "x:stream", "con", "CON.txt", "nul", "com1", "LPT9.log", "trailing.", "trailing ", "tab\tname", "a|b", "a?b"] {
            assert_eq!(safe_local_name(bad), None, "{bad:?}");
        }
        for ok in ["report.pdf", "..hidden", "unicode \u{e9}\u{6587}.txt", "console.log", "com10", "a.b.c"] {
            assert_eq!(safe_local_name(ok), Some(ok), "{ok:?}");
        }
    }
}
