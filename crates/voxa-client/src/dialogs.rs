use std::collections::HashMap;
use std::sync::atomic::Ordering;

use egui::{Color32, Frame, Margin, RichText, Ui};
use voxa_proto::*;

use crate::app::*;
use crate::config::*;
use crate::ui::{fmt_date, fmt_size, Action};
use crate::i18n::{t, tf};
use crate::updater::ShowFill;

pub enum Open {
    Connect,
    AddBookmark,
    Bookmarks,
    Nickname,
    MyDescription,
    Description(ClientId),
    Groups(GroupKind),
    UsePrivKey,
    CreatePrivKey,
    Bans,
    ServerEdit,
    Options,
    Identities,
    Files(ChannelId),
    Transfers,
    ConnectionInfo,
    About,
    CreateChannel(Option<ChannelId>),
    EditChannel(ChannelId),
    DeleteChannel(ChannelId),
    CloneChannel(ChannelId),
    Poke(ClientId),
    Kick(ClientId, bool),
    Ban(ClientId),
    ChannelPassword(ChannelId),
    Away,
    TalkRequest,
    Share,
    Updates,
    DeleteMessage(TextTarget, MessageId, String, String),
    ClearChat(TextTarget),
    ClientPerms(ClientId),
    /// The avatar editor for an identity.
    Avatar(usize),
    /// Remove someone who is offline from the server (uid, nickname).
    ForgetClient(String, String),
    /// Your account on this server (sign in, MFA, recovery).
    Account,
    Invitations,
    /// An administrator resets someone's account password (uid, nickname).
    ResetAccount(String, String),
    /// Preview the server as other server groups.
    ViewAs,
}

/// Someone who sent direct messages while you were offline.
pub struct OfflineSender {
    pub uid: String,
    pub name: String,
    pub count: usize,
    /// Their latest message.
    pub last: String,
}

pub struct ConnectDlg {
    pub req: ConnectRequest,
    pub raw_address: String,
    pub more: bool,
}

pub struct BookmarksDlg {
    pub selected: Option<usize>,
}

pub struct OptionsDlg {
    pub clock_12h: bool,
    pub transfers: voxa_proto::transfers::TransferLimits,
    pub game_detection: bool,
    pub games: std::collections::BTreeMap<String, String>,
    pub game_apps: Vec<(String, String)>,
    pub tab: u8,
    pub audio: AudioSettings,
    pub stream: StreamSettings,
    pub camera: crate::config::CameraSettings,
    /// The cameras found when the dialog opened.
    pub cameras: Vec<crate::camera::CameraDevice>,
    pub nickname: String,
    /// The language (None: the system's).
    pub language: Option<String>,
    pub theme: crate::config::ThemeKind,
    /// The "Your picture" theme: the picture (a copy in Voxa's folder), how dark, and why
    /// a picture could not be used.
    pub background: Option<String>,
    pub background_dim: f32,
    pub background_error: Option<String>,
    pub scale: f32,
    pub max_fps: u32,
    pub timestamps: bool,
    pub tray: bool,
    /// Android: keep Voxa connected while it is not on screen.
    pub run_in_background: bool,
    pub link_previews: bool,
    pub auto_away: bool,
    pub join_channel: bool,
    pub dm_window: bool,
    /// Start with Windows (read from the registry when the dialog opens).
    pub autostart: bool,
    /// Which device each device choice means right now ((input, setting) -> name).
    pub resolved: HashMap<(bool, Option<String>), Option<String>>,
    /// Application sub-tab: 0 General, 1 Themes.
    pub app_tab: u8,
    pub auto_update: bool,
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
    pub capturing_key: bool,
    pub hotkeys: Vec<crate::hotkeys::HotkeyEntry>,
    pub capturing_hotkey: Option<crate::hotkeys::HotkeyAction>,
    /// Running applications that can be captured: (program file, window title).
    pub apps: Vec<(String, String)>,
    pub mic_test: crate::audio::MicTest,
    pub mic_test_error: Option<String>,
    pub auto_watch: bool,
}

/// Running applications for "Capture from": one entry per program (first window title).
fn capture_apps() -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = Vec::new();
    for s in crate::capture::sources() {
        if let crate::capture::Source::Window { app, title, .. } = s {
            if !app.is_empty() && !v.iter().any(|(a, _)| a.eq_ignore_ascii_case(&app)) {
                v.push((app, title));
            }
        }
    }
    v.sort_by_key(|(a, _)| a.to_lowercase());
    v
}

pub struct IdentitiesDlg {
    pub selected: usize,
    pub import: String,
    pub new_name: String,
}

pub struct ChannelDlg {
    pub id: Option<ChannelId>,
    pub edit: ChannelEdit,
    pub password: String,
    pub change_password: bool,
    pub had_password: bool,
    pub unlimited: bool,
    pub max: u32,
    /// Server groups that do not see this channel (None: not editable here, e.g. a new
    /// channel or a server older than 1.25.0).
    pub hidden: Option<Vec<GroupId>>,
}

pub struct ServerDlg {
    pub transfers: Option<voxa_proto::transfers::TransferLimits>,
    pub icon_change: Option<Option<Vec<u8>>>,
    pub icon_error: Option<String>,
    pub edit: ServerEdit,
    pub password: String,
    pub change_password: bool,
    pub had_password: bool,
    /// File limits as loaded from the server (None = not loaded / unsupported).
    pub limits: Option<FileLimits>,
    pub max_unlimited: bool,
    pub max_gb: f64,
    pub quota_unlimited: bool,
    pub quota_gb: f64,
    /// Auto-away minutes (None: server older than 1.16.0).
    pub auto_away: Option<u32>,
    /// Who must sign in to an account (None: server older than 1.25.0).
    pub accounts: Option<AccountPolicy>,
}

impl ServerDlg {
    pub fn set_limits(&mut self, l: FileLimits) {
        self.limits = Some(l);
        self.max_unlimited = l.max_upload_mb == 0;
        self.max_gb = if l.max_upload_mb == 0 { 10.0 } else { l.max_upload_mb as f64 / 1024.0 };
        self.quota_unlimited = l.channel_quota_mb == 0;
        self.quota_gb = if l.channel_quota_mb == 0 { 100.0 } else { l.channel_quota_mb as f64 / 1024.0 };
    }

    fn edited_limits(&self) -> FileLimits {
        let mb = |gb: f64| ((gb * 1024.0).round() as u64).max(1);
        FileLimits {
            max_upload_mb: if self.max_unlimited { 0 } else { mb(self.max_gb) },
            channel_quota_mb: if self.quota_unlimited { 0 } else { mb(self.quota_gb) },
        }
    }
}

pub struct GroupsDlg {
    pub kind: GroupKind,
    pub selected: Option<GroupId>,
    pub edit: Option<GroupInfo>,
    pub new_name: String,
    pub members: Vec<GroupMember>,
    pub add_uid: String,
}

pub struct BansDlg {
    pub list: Vec<BanEntry>,
    pub uid: String,
    pub ip: String,
    pub reason: String,
    pub minutes: u64,
}

pub struct PrivKeyCreateDlg {
    pub group: GroupId,
    pub channel: ChannelId,
    pub description: String,
    pub result: Option<String>,
}

pub struct FileBrowser {
    pub channel: ChannelId,
    pub path: String,
    pub entries: Vec<FileEntry>,
    pub loading: bool,
    pub selected: std::collections::BTreeSet<String>,
    /// Row of the last plain / Ctrl click (start of a Shift+click range).
    pub anchor: Option<usize>,
    pub new_folder: Option<String>,
    pub confirm_delete: bool,
}

pub struct ShareDlg {
    pub direct_to: Option<(ClientId, String)>,
    pub sources: Vec<crate::capture::Source>,
    /// Key of the chosen source (see Source::key).
    pub selected: Option<String>,
    /// 0 = Applications, 1 = Screens.
    pub tab: usize,
    pub settings: StreamSettings,
    /// Live previews; started when the window is first shown, stopped when it closes.
    pub thumbs: Option<crate::share_picker::Thumbs>,
}

pub struct ClientPermsDlg {
    pub uid: String,
    pub name: String,
    pub client: ClientId,
    /// Saved value from the server (None until loaded).
    pub perms: Option<u64>,
    pub edit: u64,
}

pub struct TextPrompt {
    pub target: ClientId,
    pub text: String,
    pub flag: bool,
    pub number: u64,
}

#[derive(Default)]
pub struct Dialogs {
    pub voice_key: Option<[u8; 32]>,
    pub voice_port: u16,
    pub connect: Option<ConnectDlg>,
    pub bookmarks: Option<BookmarksDlg>,
    pub options: Option<OptionsDlg>,
    pub identities: Option<IdentitiesDlg>,
    pub channel: Option<ChannelDlg>,
    pub delete_channel: Option<(ChannelId, bool)>,
    /// Clone channel: (source, new name, with sub-channels).
    pub clone_channel: Option<(ChannelId, String, bool)>,
    pub server: Option<ServerDlg>,
    pub groups: Option<GroupsDlg>,
    pub bans: Option<BansDlg>,
    pub ban_client: Option<TextPrompt>,
    /// What the ban dialog bans: unique ID, IP address, hardware.
    pub ban_what: [bool; 3],
    pub kick: Option<TextPrompt>,
    pub poke: Option<TextPrompt>,
    pub pokes: Vec<(String, String)>,
    pub privkey_use: Option<String>,
    pub privkey_create: Option<PrivKeyCreateDlg>,
    pub files: Option<FileBrowser>,
    pub transfers: bool,
    pub conn_info: bool,
    pub about: bool,
    pub update: bool,
    pub delete_msg: Option<(TextTarget, MessageId, String, String)>,
    /// Removing someone from the server: (uid, nickname).
    pub forget: Option<(String, String)>,
    /// Resetting someone's account password: (uid, nickname, also turn off their MFA).
    pub reset_account: Option<(String, String, bool)>,
    /// The temporary password from a reset: (username, password), shown once.
    pub account_reset: Option<(String, String)>,
    /// "View as": the server groups ticked.
    pub view_as: Option<Vec<GroupId>>,
    /// Your account on this server.
    pub account: Option<crate::account::AccountDlg>,
    pub clear_chat: Option<TextTarget>,
    /// The chat a delete / clear confirmation was opened for (the selected tab may change,
    /// or it came from the Messages window).
    pub chat_key: Option<ChatKey>,
    pub client_perms: Option<ClientPermsDlg>,
    pub channel_password: Option<(ChannelId, String)>,
    pub away: Option<String>,
    pub talk_request: Option<String>,
    pub share: Option<ShareDlg>,
    pub nickname: Option<String>,
    pub description: Option<TextPrompt>,
    pub fingerprint: Option<(ConnectRequest, String, String)>,
    /// A voxa:// link (from a web page etc.) waiting for the user to confirm.
    pub link_prompt: Option<String>,
    /// A web admin page asking to be signed in, and the identity to use.
    pub web_login: Option<(crate::weblogin::WebLogin, usize)>,
    /// Who wrote while you were offline (shown once after connecting).
    pub offline: Option<Vec<OfflineSender>>,
    pub invitations: bool,
    pub avatar: Option<crate::avatar_editor::AvatarDlg>,
    pub error: Option<String>,
}

impl Dialogs {
    /// Closes one open dialog, the small prompts first (Android's back button). False if
    /// none was open.
    pub fn close_one(&mut self) -> bool {
        macro_rules! close {
            ($($f:ident),*) => {$(
                if self.$f.is_some() {
                    self.$f = None;
                    return true;
                }
            )*};
        }
        close!(error, link_prompt, web_login, fingerprint, delete_msg, forget, reset_account, account_reset, view_as, clear_chat, channel_password, away, talk_request, nickname, description);
        close!(ban_client, kick, poke, privkey_use, privkey_create, delete_channel, clone_channel, client_perms, avatar, share, offline, files, account);
        if std::mem::take(&mut self.invitations) {
            return true;
        }
        if self.transfers || self.conn_info || self.about || self.update {
            (self.transfers, self.conn_info, self.about, self.update) = (false, false, false, false);
            return true;
        }
        close!(bans, groups, server, channel, identities, bookmarks, options, connect);
        false
    }

    /// A dialog is open (the same ones `close_one` closes).
    pub fn any_open(&self) -> bool {
        macro_rules! open {
            ($($f:ident),*) => { false $(|| self.$f.is_some())* };
        }
        open!(error, link_prompt, web_login, fingerprint, delete_msg, forget, reset_account, account_reset, view_as, clear_chat, channel_password, away, talk_request, nickname, description)
            || open!(ban_client, kick, poke, privkey_use, privkey_create, delete_channel, clone_channel, client_perms, avatar, share, offline, files, account)
            || self.invitations
            || self.transfers
            || self.conn_info
            || self.about
            || self.update
            || open!(bans, groups, server, channel, identities, bookmarks, options, connect)
    }

    pub fn close_session_dialogs(&mut self) {
        self.delete_msg = None;
        self.offline = None;
        self.invitations = false;
        self.pokes.clear();
        self.account = None;
        self.forget = None;
        self.reset_account = None;
        self.view_as = None;
        self.account_reset = None;
        self.clear_chat = None;
        self.client_perms = None;
        self.channel = None;
        self.delete_channel = None;
        self.clone_channel = None;
        self.server = None;
        self.groups = None;
        self.bans = None;
        self.ban_client = None;
        self.kick = None;
        self.poke = None;
        self.privkey_use = None;
        self.privkey_create = None;
        self.files = None;
        self.transfers = false;
        self.conn_info = false;
        self.channel_password = None;
        self.away = None;
        self.talk_request = None;
        self.share = None;
        self.nickname = None;
        self.description = None;
        self.voice_key = None;
    }

    pub fn open_offline(&mut self, o: Open, settings: &Settings) {
        match o {
            Open::Connect => self.open_connect(settings),
            Open::Bookmarks => self.bookmarks = Some(BookmarksDlg { selected: if settings.bookmarks.is_empty() { None } else { Some(0) } }),
            Open::Options => self.options = Some(options_dlg(settings)),
            Open::Identities => self.identities = Some(IdentitiesDlg { selected: settings.default_identity, import: String::new(), new_name: String::new() }),
            Open::About => self.about = true,
            Open::Updates => self.update = true,
            Open::Avatar(i) => self.avatar = Some(crate::avatar_editor::AvatarDlg::new(settings, i)),
            _ => {}
        }
    }

    fn open_connect(&mut self, settings: &Settings) {
        self.connect = Some(ConnectDlg {
            req: ConnectRequest {
                address: String::new(),
                label: String::new(),
                nickname: settings.nickname.clone(),
                server_password: String::new(),
                default_channel: String::new(),
                channel_password: String::new(),
                identity: settings.default_identity,
            },
            raw_address: settings.recent.first().cloned().unwrap_or_default(),
            more: false,
        });
    }

    pub fn open(&mut self, o: Open, settings: &Settings, s: &Session) {
        let prompt = |target: ClientId, text: &str| TextPrompt { target, text: text.into(), flag: false, number: 0 };
        match o {
            Open::Connect | Open::Bookmarks | Open::Options | Open::Identities | Open::About | Open::Updates | Open::Avatar(_) => self.open_offline(o, settings),
            Open::AddBookmark => {
                let _ = s;
                self.bookmarks = Some(BookmarksDlg { selected: None });
            }
            Open::Nickname => self.nickname = Some(s.me().map(|m| m.nickname.clone()).unwrap_or_default()),
            Open::MyDescription => self.description = Some(prompt(s.me, &s.me().map(|m| m.description.clone()).unwrap_or_default())),
            Open::Description(id) => self.description = Some(prompt(id, &s.clients.get(&id).map(|c| c.description.clone()).unwrap_or_default())),
            Open::Groups(kind) => {
                self.groups = Some(GroupsDlg { kind, selected: None, edit: None, new_name: String::new(), members: Vec::new(), add_uid: String::new() })
            }
            Open::UsePrivKey => self.privkey_use = Some(String::new()),
            Open::CreatePrivKey => {
                self.privkey_create = Some(PrivKeyCreateDlg {
                    group: s.groups.values().find(|g| g.kind == GroupKind::Server).map(|g| g.id).unwrap_or(0),
                    channel: s.my_channel(),
                    description: String::new(),
                    result: None,
                })
            }
            Open::Bans => {
                s.conn.send(C2S::BanList);
                self.bans = Some(BansDlg { list: Vec::new(), uid: String::new(), ip: String::new(), reason: String::new(), minutes: 0 });
            }
            Open::ServerEdit => {
                if let Some(i) = &s.server {
                    self.server = Some(ServerDlg {
                        transfers: s.transfer_limits,
                        icon_change: None,
                        icon_error: None,
                        edit: ServerEdit {
                            name: i.name.clone(),
                            welcome_message: i.welcome_message.clone(),
                            host_message: i.host_message.clone(),
                            max_clients: i.max_clients,
                            password: PasswordChange::Keep,
                            default_server_group: i.default_server_group,
                            default_channel_group: i.default_channel_group,
                            channel_admin_group: i.channel_admin_group,
                            chat_retention_days: i.chat_retention_days,
                        },
                        password: String::new(),
                        change_password: false,
                        had_password: i.has_password,
                        accounts: s.account_policy,
                        limits: None,
                        max_unlimited: false,
                        max_gb: 2.0,
                        quota_unlimited: true,
                        quota_gb: 100.0,
                        auto_away: s.server_options.map(|o| o.auto_away_minutes),
                    });
                    if crate::app::server_at_least(&i.version, "1.3.0") {
                        if let (Some(d), Some(l)) = (&mut self.server, s.file_limits) {
                            d.set_limits(l);
                        }
                        // Refresh: another admin may have changed it.
                        s.conn.send(C2S::GetFileLimits);
                    }
                }
            }
            Open::Files(ch) => {
                if s.server.as_ref().map(|i| crate::app::server_at_least(&i.version, "1.3.0")).unwrap_or(false) {
                    s.conn.send(C2S::GetFileLimits);
                }
                s.conn.send(C2S::FileList { channel: ch, path: String::new() });
                self.files = Some(FileBrowser { channel: ch, path: String::new(), entries: Vec::new(), loading: true, selected: Default::default(), anchor: None, new_folder: None, confirm_delete: false });
            }
            Open::Transfers => self.transfers = true,
            Open::ConnectionInfo => self.conn_info = true,
            Open::CreateChannel(parent) => {
                let edit = ChannelEdit::new_default(parent);
                self.channel = Some(ChannelDlg { id: None, edit, password: String::new(), change_password: true, had_password: false, unlimited: true, max: 10, hidden: None });
            }
            Open::EditChannel(id) => {
                if let Some(c) = s.channels.get(&id) {
                    self.channel = Some(ChannelDlg {
                        id: Some(id),
                        edit: ChannelEdit::from_info(c),
                        password: String::new(),
                        change_password: false,
                        had_password: c.has_password,
                        unlimited: c.max_clients.is_none(),
                        max: c.max_clients.unwrap_or(10),
                        hidden: (s.account_policy.is_some() && s.has(perm::CHANNEL_EDIT)).then(|| s.hidden_channels.get(&id).cloned().unwrap_or_default()),
                    });
                }
            }
            Open::DeleteChannel(id) => self.delete_channel = Some((id, false)),
            Open::CloneChannel(id) => {
                let name = s.channels.get(&id).map(|c| format!("{} (copy)", c.name)).unwrap_or_default();
                self.clone_channel = Some((id, name, false));
            }
            Open::Poke(id) => self.poke = Some(prompt(id, "")),
            Open::Kick(id, server) => self.kick = Some(TextPrompt { target: id, text: String::new(), flag: server, number: 0 }),
            Open::Ban(id) => {
                self.ban_client = Some(TextPrompt { target: id, text: String::new(), flag: false, number: 60 });
                self.ban_what = [true, true, false];
            }
            Open::ChannelPassword(ch) => self.channel_password = Some((ch, String::new())),
            Open::Away => self.away = Some(String::new()),
            Open::TalkRequest => self.talk_request = Some(String::new()),
            Open::DeleteMessage(t, id, author, text) => {
                self.chat_key = Some(s.tab);
                self.delete_msg = Some((t, id, author, text));
            }
            Open::ClearChat(t) => {
                self.chat_key = Some(s.tab);
                self.clear_chat = Some(t);
            }
            Open::ForgetClient(uid, name) => self.forget = Some((uid, name)),
            Open::ResetAccount(uid, name) => self.reset_account = Some((uid, name, false)),
            Open::ViewAs => self.view_as = Some(s.view_as.clone().unwrap_or_else(|| vec![GUEST_GROUP])),
            Open::Account => self.account = Some(Default::default()),
            Open::Invitations => self.invitations = true,
            Open::ClientPerms(id) => {
                if let Some(c) = s.clients.get(&id) {
                    s.conn.send(C2S::GetClientPerms(c.uid.clone()));
                    self.client_perms = Some(ClientPermsDlg { uid: c.uid.clone(), name: c.nickname.clone(), client: id, perms: None, edit: 0 });
                }
            }
            Open::Share => {
                let sources = crate::capture::sources();
                let tab = if sources.iter().any(|s| matches!(s, crate::capture::Source::Window { .. })) { 0 } else { 1 };
                self.share = Some(ShareDlg { sources, selected: None, tab, settings: settings.stream.clone(), thumbs: None, direct_to: None });
            }
        }
    }
}

/// A fixed width, made smaller where the space is narrower (phones).
fn fit(ui: &Ui, w: f32) -> f32 {
    w.min(ui.available_width() - 8.0).max(120.0)
}

/// Too narrow for a list beside its editor (phones in portrait, small windows).
fn narrow_dialog(ui: &Ui) -> bool {
    crate::ui::is_mobile(ui.ctx()) || ui.available_width() < 520.0
}

/// A list and its editor side by side, or (narrow) one above the other so nothing is
/// pushed off the right edge of the screen.
fn side_or_stacked(narrow: bool) -> egui::Layout {
    if narrow {
        egui::Layout::top_down(egui::Align::Min)
    } else {
        egui::Layout::left_to_right(egui::Align::Min)
    }
}

/// The search box above a permission list (the text is kept while the dialog is open).
/// Returns what to search for.
fn perm_search(ui: &mut Ui, key: &str) -> String {
    let id = egui::Id::unique(key);
    let mut q: String = ui.data_mut(|d| d.get_temp(id).unwrap_or_default());
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut q).hint_text(t!("🔍 Search permissions")).desired_width(220.0));
        if !q.is_empty() && ui.small_button("✖").on_hover_text(t!("Show all permissions")).clicked() {
            q.clear();
        }
        let shown = perm::NAMES.iter().filter(|(_, n)| perm_matches(&q, n)).count();
        if !q.is_empty() {
            ui.label(RichText::new(format!("{shown} of {}", perm::NAMES.len())).small().weak());
        }
    });
    ui.data_mut(|d| d.insert_temp(id, q.clone()));
    q
}

/// Every word of the search appears in the permission's name (in any order, any case).
fn perm_matches(q: &str, name: &str) -> bool {
    let name = name.to_lowercase();
    q.to_lowercase().split_whitespace().all(|w| name.contains(w))
}

fn options_dlg(s: &Settings) -> OptionsDlg {
    OptionsDlg {
        clock_12h: s.clock_12h,
        transfers: s.transfers,
        game_detection: s.game_detection,
        games: s.games.clone(),
        game_apps: Vec::new(),
        tab: 0,
        audio: s.audio.clone(),
        stream: s.stream.clone(),
        camera: s.camera.clone(),
        cameras: crate::camera::devices(),
        nickname: s.nickname.clone(),
        language: s.language.clone(),
        theme: s.theme_kind(),
        background: s.background_image.clone(),
        background_dim: s.background_dim,
        background_error: None,
        scale: s.ui_scale,
        max_fps: s.max_fps,
        timestamps: s.show_timestamps,
        tray: s.minimize_to_tray,
        run_in_background: s.run_in_background,
        link_previews: s.link_previews,
        auto_away: s.auto_away,
        join_channel: s.join_channel,
        dm_window: s.dm_window,
        app_tab: 0,
        autostart: crate::autostart::enabled(),
        resolved: HashMap::new(),
        auto_update: s.auto_update,
        inputs: crate::audio::input_devices(),
        outputs: crate::audio::output_devices(),
        capturing_key: false,
        hotkeys: s.hotkeys.clone(),
        capturing_hotkey: None,
        apps: capture_apps(),
        mic_test: Default::default(),
        mic_test_error: None,
        auto_watch: s.auto_watch_streams,
    }
}

fn window(title: &str) -> egui::Window<'_> {
    egui::Window::new(title).collapsible(false).resizable(true).min_width(280.0)
}

fn form_row(ui: &mut Ui, label: &str, f: impl FnOnce(&mut Ui)) {
    // Phones: the label above its field, which gets the whole width (side by side, both
    // were squeezed and the text ran into the boxes).
    if crate::ui::is_mobile(ui.ctx()) {
        ui.vertical(|ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(label).small().strong());
            f(ui);
            ui.add_space(4.0);
        });
        ui.end_row();
        return;
    }
    ui.label(label);
    f(ui);
    ui.end_row();
}

fn ok_cancel(ui: &mut Ui, ok: &str) -> (bool, bool) {
    let mut r = (false, false);
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        r.0 = ui.button(ok).clicked();
        r.1 = ui.button(t!("Cancel")).clicked();
    });
    r
}

/// Simple single text prompt window. Returns Some(text) on OK, None while open,
/// and closes on cancel through `keep`.
fn text_prompt(ctx: &egui::Context, title: &str, label: &str, text: &mut String, keep: &mut bool, multiline: bool) -> bool {
    let mut ok = false;
    let mut open = true;
    window(title).open(&mut open).show_fill(ctx, |ui| {
        ui.label(label);
        let r = if multiline {
            ui.add(egui::TextEdit::multiline(text).desired_width(360.0).desired_rows(4))
        } else {
            ui.add(egui::TextEdit::singleline(text).desired_width(360.0))
        };
        r.request_focus();
        let enter = !multiline && r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let (o, c) = ok_cancel(ui, "OK");
        ok = o || enter;
        if c {
            *keep = false;
        }
    });
    if !open || ok {
        *keep = false;
    }
    ok
}

pub fn draw_all(app: &mut VoxaApp, ctx: &egui::Context) {
    connect_dialog(app, ctx);
    crate::account::draw(app, ctx);
    bookmarks_dialog(app, ctx);
    options_dialog(app, ctx);
    identities_dialog(app, ctx);
    channel_dialog(app, ctx);
    server_dialog(app, ctx);
    groups_dialog(app, ctx);
    bans_dialog(app, ctx);
    privkey_dialogs(app, ctx);
    files_dialog(app, ctx);
    transfers_dialog(app, ctx);
    share_dialog(app, ctx);
    small_dialogs(app, ctx);
    chat_dialogs(app, ctx);
    // Login, a channel password and messages received while offline take precedence.
    if app.dlg.invitations && app.dlg.account.is_none() && app.dlg.channel_password.is_none()
        && app.dlg.offline.is_none() && app.dlg.error.is_none() && app.whats_new.is_none()
    {
        crate::calendar::invitations_window(app, ctx);
    }
}

// ---------------------------------------------------------------- connect & bookmarks

fn connect_dialog(app: &mut VoxaApp, ctx: &egui::Context) {
    let Some(mut d) = app.dlg.connect.take() else { return };
    let mut open = true;
    let mut close = false;
    window(t!("Connect")).open(&mut open).show_fill(ctx, |ui| {
        egui::Grid::new("conn").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            form_row(ui, t!("Server address:"), |ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut d.raw_address).hint_text(t!("host or host:port")).desired_width(230.0));
                    ui.menu_button("▾", |ui| {
                        for r in &app.settings.recent {
                            if ui.button(r).clicked() {
                                d.raw_address = r.clone();
                                ui.close();
                            }
                        }
                    });
                });
            });
            form_row(ui, t!("Nickname:"), |ui| {
                ui.add(egui::TextEdit::singleline(&mut d.req.nickname).desired_width(260.0));
            });
            form_row(ui, t!("Server password:"), |ui| {
                ui.add(egui::TextEdit::singleline(&mut d.req.server_password).password(true).desired_width(260.0));
            });
        });
        ui.checkbox(&mut d.more, t!("More options"));
        if d.more {
            egui::Grid::new("conn2").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                form_row(ui, t!("Identity:"), |ui| {
                    egui::ComboBox::from_id_salt("connid").selected_text(app.settings.identity(d.req.identity).name.clone()).show_ui(ui, |ui| {
                        for (i, id) in app.settings.identities.iter().enumerate() {
                            ui.selectable_value(&mut d.req.identity, i, &id.name);
                        }
                    });
                });
                form_row(ui, t!("Default channel:"), |ui| {
                    ui.add(egui::TextEdit::singleline(&mut d.req.default_channel).hint_text(t!("Channel/Sub-channel")).desired_width(260.0));
                });
                form_row(ui, t!("Channel password:"), |ui| {
                    ui.add(egui::TextEdit::singleline(&mut d.req.channel_password).password(true).desired_width(260.0));
                });
            });
        }
        let (ok, cancel) = ok_cancel(ui, "Connect");
        if ok && !d.raw_address.trim().is_empty() {
            let mut req = d.req.clone();
            req.address = normalize_address(&d.raw_address);
            req.label = d.raw_address.trim().to_string();
            if req.nickname.trim().is_empty() {
                req.nickname = app.settings.nickname.clone();
            } else {
                app.settings.nickname = req.nickname.clone();
            }
            app.actions.push(Action::Connect(req));
            close = true;
        }
        if cancel {
            close = true;
        }
    });
    if open && !close {
        app.dlg.connect = Some(d);
    }
}

fn bookmarks_dialog(app: &mut VoxaApp, ctx: &egui::Context) {
    let Some(mut d) = app.dlg.bookmarks.take() else { return };
    // "Add to bookmarks" opens with selected = None while connected: create one.
    if d.selected.is_none() {
        if let Some(s) = &app.sess {
            let name = s.server.as_ref().map(|i| i.name.clone()).unwrap_or(s.req.label.clone());
            let b = Bookmark {
                name,
                address: s.req.address.clone(),
                nickname: s.req.nickname.clone(),
                server_password: s.req.server_password.clone(),
                default_channel: s.channel_path(s.my_channel()),
                channel_password: String::new(),
                identity: s.req.identity,
                connect_on_startup: false,
            };
            if !app.settings.bookmarks.iter().any(|x| x.address == b.address) {
                app.settings.bookmarks.push(b);
                app.settings.save();
            }
            d.selected = app.settings.bookmarks.iter().position(|x| x.address == s.req.address);
        }
    }
    let mut open = true;
    let mut connect = None;
    // A bookmark that was just set to connect on startup (the others are turned off).
    let mut only_startup: Option<usize> = None;
    egui::Window::new(t!("Bookmarks")).open(&mut open).collapsible(false).resizable(true).default_size([620.0, 360.0]).show_fill(ctx, |ui| {
        let narrow = narrow_dialog(ui);
        ui.with_layout(side_or_stacked(narrow), |ui| {
            ui.vertical(|ui| {
                ui.set_width(if narrow { ui.available_width() } else { 200.0 });
                let list = |ui: &mut Ui| {
                    for (i, b) in app.settings.bookmarks.iter().enumerate() {
                        let label = if b.name.is_empty() { b.address.clone() } else { b.name.clone() };
                        if ui.selectable_label(d.selected == Some(i), label).clicked() {
                            d.selected = Some(i);
                        }
                    }
                };
                if narrow {
                    egui::ScrollArea::vertical().id_salt("list1").max_height(200.0).auto_shrink([false, true]).show(ui, list);
                } else {
                    crate::updater::fill_list(ui, "list1", 40.0, 120.0, list);
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.button(t!("➕ Add")).clicked() {
                        app.settings.bookmarks.push(Bookmark { name: "New Bookmark".into(), nickname: app.settings.nickname.clone(), ..Default::default() });
                        d.selected = Some(app.settings.bookmarks.len() - 1);
                    }
                    if ui.add_enabled(d.selected.is_some(), egui::Button::new(t!("➖ Remove"))).clicked() {
                        if let Some(i) = d.selected {
                            app.settings.bookmarks.remove(i);
                            d.selected = None;
                        }
                    }
                });
            });
            ui.separator();
            ui.vertical(|ui| {
                let ids: Vec<String> = app.settings.identities.iter().map(|i| i.name.clone()).collect();
                if let Some(b) = d.selected.and_then(|i| app.settings.bookmarks.get_mut(i)) {
                    egui::Grid::new("bm").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                        form_row(ui, t!("Label:"), |ui| {
                            ui.add(egui::TextEdit::singleline(&mut b.name).desired_width(fit(ui, 280.0)));
                        });
                        form_row(ui, t!("Address:"), |ui| {
                            ui.add(egui::TextEdit::singleline(&mut b.address).desired_width(fit(ui, 280.0)));
                        });
                        form_row(ui, t!("Nickname:"), |ui| {
                            ui.add(egui::TextEdit::singleline(&mut b.nickname).desired_width(fit(ui, 280.0)));
                        });
                        form_row(ui, t!("Server password:"), |ui| {
                            ui.add(egui::TextEdit::singleline(&mut b.server_password).password(true).desired_width(fit(ui, 280.0)));
                        });
                        form_row(ui, t!("Default channel:"), |ui| {
                            ui.add(egui::TextEdit::singleline(&mut b.default_channel).desired_width(fit(ui, 280.0)));
                        });
                        form_row(ui, t!("Channel password:"), |ui| {
                            ui.add(egui::TextEdit::singleline(&mut b.channel_password).password(true).desired_width(fit(ui, 280.0)));
                        });
                        form_row(ui, t!("Identity:"), |ui| {
                            egui::ComboBox::from_id_salt("bmid").width(fit(ui, 240.0)).selected_text(ids.get(b.identity).cloned().unwrap_or_default()).show_ui(ui, |ui| {
                                for (i, n) in ids.iter().enumerate() {
                                    ui.selectable_value(&mut b.identity, i, n);
                                }
                            });
                        });
                        form_row(ui, t!("Startup:"), |ui| {
                            if ui
                                .checkbox(&mut b.connect_on_startup, t!("Connect when Voxa starts"))
                                .on_hover_text(t!("Voxa connects to this server by itself when it starts (also with Windows, in the tray). Only one bookmark can do this."))
                                .changed()
                                && b.connect_on_startup
                            {
                                only_startup = d.selected;
                            }
                        });
                    });
                    ui.add_space(8.0);
                    if ui.button(t!("🔌 Connect")).clicked() {
                        connect = d.selected;
                    }
                } else {
                    ui.label(t!("Select or add a bookmark."));
                }
            });
        });
    });
    if let Some(only) = only_startup {
        for (i, b) in app.settings.bookmarks.iter_mut().enumerate() {
            b.connect_on_startup = i == only;
        }
    }
    if let Some(i) = connect {
        app.actions.push(Action::ConnectBookmark(i));
        open = false;
    }
    if open {
        app.dlg.bookmarks = Some(d);
    } else {
        app.settings.save();
    }
}

// ---------------------------------------------------------------- options

fn options_dialog(app: &mut VoxaApp, ctx: &egui::Context) {
    let Some(mut d) = app.dlg.options.take() else { return };
    let mut open = true;
    let mut close = false;
    let mut apply = false;
    egui::Window::new(t!("Options")).open(&mut open).collapsible(false).resizable(true).default_size([600.0, 480.0]).show_fill(ctx, |ui| {
        ui.horizontal_wrapped(|ui| {
            for (i, t) in [t!("Capture"), t!("Playback"), t!("Video"), t!("Hotkeys"), t!("Application")].iter().enumerate() {
                // Android: no global hotkeys.
                if cfg!(target_os = "android") && i == 3 {
                    continue;
                }
                if ui.selectable_label(d.tab == i as u8, *t).clicked() {
                    d.tab = i as u8;
                }
            }
        });
        ui.separator();
        match d.tab {
            0 => {
                egui::Grid::new("cap").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                    form_row(ui, t!("Capture from:"), |ui| {
                        let label = |s: &CaptureSource| match s {
                            CaptureSource::Microphone => t!("🎙 Microphone").to_string(),
                            CaptureSource::SystemSound => t!("🔊 System sound (everything except Voxa)").to_string(),
                            CaptureSource::Application(a) => format!("🎵 {a}"),
                        };
                        egui::ComboBox::from_id_salt("capsrc").width(fit(ui, 300.0)).selected_text(label(&d.audio.source)).show_ui(ui, |ui| {
                            ui.selectable_value(&mut d.audio.source, CaptureSource::Microphone, label(&CaptureSource::Microphone));
                            ui.selectable_value(&mut d.audio.source, CaptureSource::SystemSound, label(&CaptureSource::SystemSound));
                            ui.separator();
                            ui.label(RichText::new(t!("Only this application:")).small().weak());
                            for (app_name, title) in &d.apps {
                                let src = CaptureSource::Application(app_name.clone());
                                ui.selectable_value(&mut d.audio.source, src, format!("🎵 {app_name}")).on_hover_text(title);
                            }
                        });
                        if ui.small_button("⟳").on_hover_text(t!("Refresh the list of applications")).clicked() {
                            d.apps = capture_apps();
                        }
                    });
                    if d.audio.source != CaptureSource::Microphone {
                        form_row(ui, "", |ui| {
                            ui.label(
                                RichText::new(t!("You transmit this sound instead of your microphone (for example music). Use a channel with the Opus Music codec for the best quality, and Continuous Transmission so quiet parts are not cut off."))
                                    .small()
                                    .weak(),
                            );
                        });
                    }
                    if d.audio.source == CaptureSource::Microphone {
                        form_row(ui, t!("Capture device:"), |ui| {
                            egui::ComboBox::from_id_salt("indev")
                                .width(fit(ui, 300.0))
                                .selected_text(crate::audio::device_label(&d.audio.input_device))
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut d.audio.input_device, None, crate::audio::device_label(&None))
                                        .on_hover_text(t!("The microphone Windows uses for calls, like other voice apps (with SteelSeries Sonar: Sonar - Microphone)"));
                                    let wd = Some(crate::audio::WINDOWS_DEFAULT.to_string());
                                    ui.selectable_value(&mut d.audio.input_device, wd.clone(), crate::audio::device_label(&wd));
                                    for n in &d.inputs {
                                        ui.selectable_value(&mut d.audio.input_device, Some(n.clone()), n);
                                    }
                                });
                        });
                        device_now(ui, &mut d.resolved, true, &d.audio.input_device);
                    }
                    form_row(ui, t!("Transmission:"), |ui| {
                        ui.vertical(|ui| {
                            ui.radio_value(&mut d.audio.mode, VoiceMode::PushToTalk, t!("Push-To-Talk"));
                            ui.radio_value(&mut d.audio.mode, VoiceMode::VoiceActivation, t!("Voice Activation Detection"));
                            ui.radio_value(&mut d.audio.mode, VoiceMode::Continuous, t!("Continuous Transmission"));
                        });
                    });
                    if d.audio.mode == VoiceMode::PushToTalk {
                        form_row(ui, t!("Push-To-Talk key:"), |ui| {
                            if d.capturing_key {
                                ui.label(RichText::new(t!("Press any key or mouse button...")).color(Color32::YELLOW));
                                if let Some(k) = crate::audio::any_key_down() {
                                    d.audio.ptt_key = k;
                                    d.capturing_key = false;
                                }
                                ctx.request_repaint();
                            } else if ui.button(crate::audio::key_name(d.audio.ptt_key)).on_hover_text(t!("Click to change")).clicked() {
                                d.capturing_key = true;
                            }
                        });
                        form_row(ui, t!("Release delay:"), |ui| {
                            ui.add(egui::Slider::new(&mut d.audio.ptt_release_ms, 0..=1000).suffix(" ms"));
                        });
                    }
                    if d.audio.mode == VoiceMode::VoiceActivation {
                        form_row(ui, t!("Activation level:"), |ui| {
                            ui.add(egui::Slider::new(&mut d.audio.vad_threshold_db, -70.0..=0.0).suffix(" dB"));
                        });
                    }
                    form_row(ui, if d.audio.source == CaptureSource::Microphone { t!("Microphone boost:") } else { t!("Volume:") }, |ui| {
                        ui.add(egui::Slider::new(&mut d.audio.input_gain, 0.1..=4.0).custom_formatter(|v, _| format!("{:.0}%", v * 100.0)));
                    });
                    form_row(ui, t!("Input level:"), |ui| {
                        if app.sess.as_ref().map(|s| s.voice.is_some()).unwrap_or(false) {
                            let db = app.voice_shared.input_level_db();
                            let frac = ((db + 70.0) / 70.0).clamp(0.0, 1.0);
                            let over = db >= d.audio.vad_threshold_db;
                            ui.add(egui::ProgressBar::new(frac).desired_width(260.0).text(format!("{db:.0} dB")).fill(if over { Color32::from_rgb(0x4C, 0xC0, 0x5A) } else { Color32::GRAY }));
                            ctx.request_repaint();
                        } else {
                            ui.label(RichText::new(t!("Connect to a server to see the live level (or record a test below)")).weak());
                        }
                    });
                    form_row(ui, t!("Test:"), |ui| {
                        mic_test_ui(ui, &mut d, &app.voice_shared);
                    });
                });
            }
            1 => {
                egui::Grid::new("play").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                    form_row(ui, t!("Playback device:"), |ui| {
                        egui::ComboBox::from_id_salt("outdev")
                            .width(fit(ui, 300.0))
                            .selected_text(crate::audio::device_label(&d.audio.output_device))
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut d.audio.output_device, None, crate::audio::device_label(&None))
                                    .on_hover_text(t!("Where Windows plays calls, like other voice apps (with SteelSeries Sonar: Sonar - Chat, so Sonar's Chat slider sets Voxa's volume)"));
                                let wd = Some(crate::audio::WINDOWS_DEFAULT.to_string());
                                ui.selectable_value(&mut d.audio.output_device, wd.clone(), crate::audio::device_label(&wd))
                                    .on_hover_text(t!("Where Windows plays everything else (with SteelSeries Sonar: Sonar - Game)"));
                                for n in &d.outputs {
                                    ui.selectable_value(&mut d.audio.output_device, Some(n.clone()), n);
                                }
                            });
                    });
                    device_now(ui, &mut d.resolved, false, &d.audio.output_device);
                    // SteelSeries Sonar: voice belongs in its Chat channel.
                    let sonar_chat = d.outputs.iter().find(|n| n.contains("Sonar") && n.contains("Chat")).cloned();
                    if let Some(chat) = sonar_chat {
                        let now = d.resolved.get(&(false, d.audio.output_device.clone())).cloned().flatten().unwrap_or_default();
                        form_row(ui, t!("SteelSeries Sonar:"), |ui| {
                            if now == chat {
                                ui.label(RichText::new(t!("✔ Voxa plays through Sonar's Chat channel: set its volume with Sonar's Chat slider.")).small().color(Color32::from_rgb(0x3B, 0xA5, 0x5D)));
                            } else {
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(t!("Voxa isn't playing through Sonar's Chat channel, so Sonar's Chat slider won't change its volume.")).small().color(Color32::YELLOW));
                                    if ui.button(t!("Use Sonar Chat and Sonar Microphone")).clicked() {
                                        d.audio.output_device = Some(chat.clone());
                                        if let Some(mic) = d.inputs.iter().find(|n| n.contains("Sonar") && n.contains("Microphone")) {
                                            d.audio.input_device = Some(mic.clone());
                                        }
                                    }
                                });
                            }
                        });
                    }
                    form_row(ui, t!("Voice volume:"), |ui| {
                        ui.add(egui::Slider::new(&mut d.audio.output_volume, 0.0..=2.0).custom_formatter(|v, _| format!("{:.0}%", v * 100.0)));
                    });
                    form_row(ui, t!("Volume while ducked:"), |ui| {
                        ui.add(egui::Slider::new(&mut d.audio.ducking_percent, 0..=100).suffix("%"))
                            .on_hover_text(crate::ui::ducking_hint(d.audio.ducking_percent));
                    });
                    form_row(ui, t!("Notification sounds:"), |ui| {
                        ui.checkbox(&mut d.audio.sounds, t!("Play sounds for pokes, messages and joins"));
                    });
                    form_row(ui, t!("Muted warning:"), |ui| {
                        ui.checkbox(&mut d.audio.muted_warning, t!("Play a warning when I talk while my microphone is muted"))
                            .on_hover_text(t!("Uses your Voice Activation level (or your push-to-talk key) to notice that you are talking."));
                    });
                    form_row(ui, "", |ui| {
                        if ui.button(t!("▶ Play test sound")).clicked() {
                            app.voice_shared.play_tones(&[(523.0, 120), (659.0, 120), (784.0, 200)]);
                        }
                        if ui.button(t!("🎙 Hear the muted warning")).clicked() {
                            app.voice_shared.queue_tones(crate::audio::MUTED_WARNING);
                        }
                    });
                });
            }
            2 => {
                ui.label(RichText::new(t!("Camera")).strong());
                camera_options(ui,&mut d.camera);
                egui::Grid::new("cam").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                    form_row(ui, t!("Camera:"), |ui| {
                        let current = d.cameras.iter().find(|c| c.id == d.camera.device).map(|c| c.name.clone());
                        let label = match (&current, d.camera.device.is_empty()) {
                            (_, true) => t!("Default").to_string(),
                            (Some(n), _) => n.clone(),
                            (None, _) => "(not connected)".to_string(),
                        };
                        egui::ComboBox::from_id_salt("camdev").selected_text(label).width(fit(ui, 260.0)).show_ui(ui, |ui| {
                            ui.selectable_value(&mut d.camera.device, String::new(), t!("Default"));
                            for c in &d.cameras {
                                ui.selectable_value(&mut d.camera.device, c.id.clone(), &c.name);
                            }
                        });
                        if d.cameras.is_empty() {
                            ui.label(RichText::new(t!("No camera found")).weak());
                        }
                    });
                    form_row(ui, t!("Picture size:"), |ui| {
                        egui::ComboBox::from_id_salt("camres").selected_text(format!("{}p", d.camera.size().1)).show_ui(ui, |ui| {
                            for h in [360u32, 480, 720] {
                                ui.selectable_value(&mut d.camera.height, h, format!("{h}p"));
                            }
                        });
                    });
                    form_row(ui, t!("Frame rate:"), |ui| {
                        ui.add(egui::Slider::new(&mut d.camera.fps, 5..=30).suffix(" fps"));
                    });
                    form_row(ui, t!("Image quality:"), |ui| {
                        ui.add(egui::Slider::new(&mut d.camera.quality, 20..=90));
                    });
                });
                ui.label(RichText::new(t!("Turn your camera on with the camera button while you are in a channel: everyone in the channel sees it (needs Voxa Server 1.21.0). Bigger pictures and more frames need a faster connection.")).weak());
                if cfg!(any(windows,target_os="android")) {
                    ui.add_space(8.0);
                    ui.separator();
                    ui.label(RichText::new(t!("Screen sharing")).strong());
                    egui::Grid::new("ss").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                        form_row(ui, t!("Watching:"), |ui| {
                            ui.checkbox(&mut d.auto_watch, t!("Open screen shares in my channel automatically"))
                                .on_hover_text(t!("When someone in your channel starts sharing, their screen opens above the chat. With several streams, use the tabs to switch."));
                        });
                        form_row(ui, t!("Frame rate:"), |ui| {
                            ui.add(egui::Slider::new(&mut d.stream.fps, 1..=60).suffix(" fps"));
                        });
                        form_row(ui, t!("Maximum width:"), |ui| {
                            egui::ComboBox::from_id_salt("ssw").selected_text(format!("{} px", d.stream.max_width)).show_ui(ui, |ui| {
                                for w in [854u32, 1280, 1600, 1920, 2560, 3840] {
                                    ui.selectable_value(&mut d.stream.max_width, w, format!("{w} px"));
                                }
                            });
                        });
                        form_row(ui, t!("Image quality:"), |ui| {
                            ui.add(egui::Slider::new(&mut d.stream.quality, 20..=95));
                        });
                    });
                    ui.label(RichText::new(t!("Screen shares are relayed through the server to viewers in your channel.")).weak());
                }
            }
            3 => {
                use crate::hotkeys::{Binding, HotkeyAction, HotkeyEntry};
                ui.label(
                    RichText::new(t!("Global hotkeys work even while Voxa is in the background, minimised or in the system tray. Use any key or mouse button (with Ctrl / Alt / Shift), or a button on an Xbox or PlayStation controller, flight stick or other game controller. An action can have several bindings."))
                        .weak(),
                );
                let pads = crate::gamepad::connected();
                ui.label(RichText::new(if pads.is_empty() { t!("🎮 No game controller found.").to_string() } else { tf!("🎮 Found: {}", pads.join(", ")) }).small().weak());
                ui.add_space(4.0);
                // Recording a new binding (key combination or controller button).
                if let Some(action) = d.capturing_hotkey {
                    app.hotkeys.paused.store(true, std::sync::atomic::Ordering::Relaxed);
                    if crate::audio::key_down(0x1B) {
                        d.capturing_hotkey = None;
                    } else if let Some(b) = Binding::capture() {
                        // The same key / button does one thing: it moves here from any other action.
                        d.hotkeys.retain(|e| e.binding != b);
                        d.hotkeys.push(HotkeyEntry { action, binding: b });
                        d.capturing_hotkey = None;
                    }
                    ctx.request_repaint();
                } else {
                    app.hotkeys.paused.store(false, std::sync::atomic::Ordering::Relaxed);
                }
                egui::Grid::new("hotkeys").num_columns(2).striped(true).spacing([16.0, 6.0]).show(ui, |ui| {
                    ui.label(RichText::new(t!("Action")).strong());
                    ui.label(RichText::new(t!("Bindings")).strong());
                    ui.end_row();
                    for action in HotkeyAction::ALL {
                        ui.label(action.label());
                        ui.horizontal_wrapped(|ui| {
                            if action == HotkeyAction::PushToTalk && d.audio.ptt_key != 0 {
                                ui.label(RichText::new(crate::audio::key_name(d.audio.ptt_key)).monospace()).on_hover_text(t!("The push-to-talk key set under Capture"));
                            }
                            let mut remove = None;
                            for (i, e) in d.hotkeys.iter().enumerate().filter(|(_, e)| e.action == action && e.binding.is_set()) {
                                Frame::new().fill(ui.visuals().faint_bg_color).corner_radius(6).inner_margin(Margin::symmetric(6, 2)).show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(e.binding.label()).monospace().color(ui.visuals().strong_text_color()));
                                        if ui.small_button("✖").on_hover_text(t!("Remove this binding")).clicked() {
                                            remove = Some(i);
                                        }
                                    });
                                });
                            }
                            if let Some(i) = remove {
                                d.hotkeys.remove(i);
                            }
                            if d.capturing_hotkey == Some(action) {
                                ui.label(RichText::new(t!("Press a key or controller button... (Esc cancels)")).color(Color32::YELLOW));
                            } else if ui.add_enabled(d.capturing_hotkey.is_none(), egui::Button::new(t!("+ Add"))).clicked() {
                                d.capturing_hotkey = Some(action);
                            }
                        });
                        ui.end_row();
                    }
                });
                ui.add_space(6.0);
                ui.label(RichText::new(t!("Click OK or Apply to activate changed hotkeys.")).small().weak());
            }
            _ if d.app_tab == 1 => {
                app_tabs(ui, &mut d.app_tab);
                // A plain ScrollArea that fills the window stops it from being resized.
                crate::updater::fill_list(ui, "themes", 60.0, 120.0, |ui| {
                    ui.set_width(ui.available_width());
                    background_picker(ui, &mut d);
                    ui.add_space(10.0);
                    let all = crate::config::ThemeKind::ALL;
                    for (title, note, kinds) in [
                        ("Solid", "One colour family per theme.", all.iter().filter(|k| !k.is_gradient()).copied().collect::<Vec<_>>()),
                        ("Two-tone", "A colour that blends into another, behind see-through panels.", all.iter().filter(|k| k.is_gradient() && **k != crate::config::ThemeKind::OwnPicture).copied().collect()),
                    ] {
                        ui.label(RichText::new(title).strong());
                        ui.label(RichText::new(note).small().weak());
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                            for k in kinds {
                                theme_tile(ui, &mut d.theme, k, None);
                            }
                        });
                        ui.add_space(10.0);
                    }
                    ui.label(RichText::new(t!("Click OK or Apply to use the chosen theme.")).small().weak());
                });
            }
            _ if d.app_tab==2 => {
                app_tabs(ui,&mut d.app_tab);
                transfer_options(ui,&mut d.transfers);
                game_options(ui,&mut d);
            }
            _ => {
                app_tabs(ui, &mut d.app_tab);
                egui::Grid::new("app").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                    form_row(ui, t!("Default nickname:"), |ui| {
                        ui.text_edit_singleline(&mut d.nickname);
                    });
                    form_row(ui, t!("🌐 Language:"), |ui| language_picker(ui, &mut d.language));
                    form_row(ui,t!("Clock"),|ui|{ui.selectable_value(&mut d.clock_12h,false,"24 h");ui.selectable_value(&mut d.clock_12h,true,"12 h (AM/PM)");});
                    form_row(ui, t!("Theme:"), |ui| {
                        ui.horizontal(|ui| {
                            ui.label(d.theme.name());
                            if ui.small_button(t!("Change...")).clicked() {
                                d.app_tab = 1;
                            }
                        });
                    });
                    form_row(ui, t!("UI scale:"), |ui| {
                        ui.add(egui::Slider::new(&mut d.scale, 0.75..=2.0));
                    });
                    form_row(ui, t!("Frame rate limit:"), |ui| {
                        let label = |f: u32| if f == 0 { "Monitor refresh rate".to_string() } else { format!("{f} fps") };
                        egui::ComboBox::from_id_salt("max_fps").selected_text(label(d.max_fps)).show_ui(ui, |ui| {
                            for f in [30u32, 60, 120, 144, 0] {
                                ui.selectable_value(&mut d.max_fps, f, label(f));
                            }
                        })
                        .response
                        .on_hover_text(t!("Voxa only redraws when something changes (e.g. the mouse moves). Lower limits use less GPU; 60 fps is smooth for a chat app."));
                    });
                    form_row(ui, t!("Chat:"), |ui| {
                        ui.vertical(|ui| {
                            ui.checkbox(&mut d.timestamps, t!("Show timestamps"));
                            ui.checkbox(&mut d.link_previews, t!("Show previews of YouTube, TikTok and X links and play them in Voxa"))
                                .on_hover_text(t!("Loading a preview contacts YouTube, TikTok or X from your device, like opening the link would."));
                            ui.checkbox(&mut d.dm_window, t!("Open direct messages in their own window"))
                                .on_hover_text(t!("Like Steam: conversations open in a Messages window you can move to another screen. A new message opens it (without taking the keyboard from your game) and flashes it in the taskbar. Off: direct messages are tabs in the chat."));
                            ui.checkbox(&mut d.join_channel, t!("Join a channel when connecting"))
                                .on_hover_text(t!("Off: you are on the server (shown online) without being in a channel, like Discord. Double-click a channel to join it. A bookmark's default channel is still joined."));
                            ui.checkbox(&mut d.auto_away, t!("Set me away when I'm idle"))
                                .on_hover_text(t!("After the time the server's admin chose (10 minutes by default) without keyboard, mouse or talking. Coming back sets you online again."));
                        });
                    });
                    // Android has no tray and no sign-in to start with: there, Voxa can stay
                    // connected while it is not on screen.
                    if cfg!(target_os = "android") {
                        form_row(ui, t!("Background:"), |ui| {
                            ui.vertical(|ui| {
                                ui.checkbox(&mut d.run_in_background, t!("Keep Voxa running in the background"));
                                ui.label(
                                    RichText::new(t!("You stay connected and can talk and listen while another app is on screen or the screen is off. Android shows a notification the whole time. Video waits until you are back. This uses more battery."))
                                        .small()
                                        .weak(),
                                );
                            });
                        });
                    } else {
                        form_row(ui, t!("System tray:"), |ui| {
                            ui.vertical(|ui| {
                                ui.checkbox(&mut d.tray, t!("Minimize to the system tray when the window is closed (✕)"));
                                // Test profiles (VOXA_CONFIG_DIR) would point Windows at the wrong settings.
                                let profile = std::env::var_os("VOXA_CONFIG_DIR").is_some();
                                ui.add_enabled(!profile, egui::Checkbox::new(&mut d.autostart, t!("Start Voxa when I sign in to Windows")))
                                    .on_hover_text(t!("Voxa starts hidden in the system tray (with the tray turned off, the window opens)."))
                                    .on_disabled_hover_text(t!("Not available for a custom profile (VOXA_CONFIG_DIR)."));
                                ui.label(
                                    RichText::new(t!("Voxa keeps running in the notification area so you stay connected. Right-click the tray icon to quit."))
                                        .small()
                                        .weak(),
                                );
                            });
                        });
                    }
                    form_row(ui, t!("Updates:"), |ui| {
                        ui.vertical(|ui| {
                            ui.checkbox(&mut d.auto_update, t!("Automatically check GitHub for new versions"));
                            if ui.button(t!("⬆ Check for updates now")).clicked() {
                                app.dlg.update = true;
                                app.updater.check();
                            }
                        });
                    });
                });
            }
        }
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button(t!("OK")).clicked() {
                apply = true;
                close = true;
            }
            if ui.button(t!("Apply")).clicked() {
                apply = true;
            }
            if ui.button(t!("Cancel")).clicked() {
                close = true;
            }
        });
    });
    if apply {
        let devices_changed = d.audio.input_device != app.settings.audio.input_device
            || d.audio.output_device != app.settings.audio.output_device
            || d.audio.source != app.settings.audio.source;
        app.settings.auto_watch_streams = d.auto_watch;
        app.settings.audio = d.audio.clone();
        app.settings.stream = d.stream.clone();
        app.settings.camera = d.camera.clone();
        app.settings.clock_12h = d.clock_12h;
        let activity_changed = app.settings.game_detection != d.game_detection || app.settings.games != d.games;
        app.settings.game_detection = d.game_detection;
        app.settings.games = d.games.clone();
        app.settings.transfers = d.transfers;
        if let Some(s) = &mut app.sess {
            s.upload_rate.set(d.transfers.upload_kib);
            s.conn.download_rate.set(d.transfers.download_kib);
            if s.supports("1.31.0") {
                s.conn.send(C2S::ClientTransferLimits(d.transfers));
            }
            if activity_changed && s.supports("1.31.0") {
                s.activity.configure(&app.settings, &s.conn);
            }
        }
        if !d.nickname.trim().is_empty() {
            app.settings.nickname = d.nickname.trim().to_string();
        }
        if app.settings.language != d.language {
            app.settings.language = d.language.clone();
            crate::i18n::apply(&crate::i18n::chosen(d.language.as_deref()), ctx);
        }
        app.settings.set_theme(d.theme);
        app.settings.background_image = d.background.clone();
        app.settings.background_dim = d.background_dim.clamp(0.0, 0.8);
        forget_old_backgrounds(d.background.as_deref());
        app.settings.ui_scale = d.scale;
        app.settings.max_fps = d.max_fps;
        app.settings.show_timestamps = d.timestamps;
        app.settings.minimize_to_tray = d.tray;
        #[cfg(target_os = "android")]
        if d.run_in_background && !app.settings.run_in_background {
            crate::mobile::ask_notifications();
        }
        app.settings.run_in_background = d.run_in_background;
        app.settings.link_previews = d.link_previews;
        app.settings.auto_away = d.auto_away;
        app.settings.join_channel = d.join_channel;
        app.settings.dm_window = d.dm_window;
        app.settings.auto_update = d.auto_update;
        if d.autostart != crate::autostart::enabled() && std::env::var_os("VOXA_CONFIG_DIR").is_none() {
            if let Err(e) = crate::autostart::set(d.autostart) {
                app.dlg.error = Some(tf!("Could not change starting with Windows: {e}"; e = e));
                d.autostart = crate::autostart::enabled();
            }
        }
        app.settings.hotkeys = d.hotkeys.iter().filter(|e| e.binding.is_set()).cloned().collect();
        app.hotkeys.set(app.settings.hotkeys.clone());
        app.ensure_tray();
        app.settings.save();
        crate::ui::apply_style(ctx, &app.settings);
        *app.voice_shared.settings.lock() = app.settings.audio.clone();
        if devices_changed {
            app.restart_voice();
        }
    }
    if open && !close {
        app.dlg.options = Some(d);
    } else {
        app.hotkeys.paused.store(false, std::sync::atomic::Ordering::Relaxed);
        app.voice_shared.testing.store(false, std::sync::atomic::Ordering::Relaxed);
    }
}

fn identities_dialog(app: &mut VoxaApp, ctx: &egui::Context) {
    let Some(mut d) = app.dlg.identities.take() else { return };
    let mut open = true;
    egui::Window::new(t!("Identities")).open(&mut open).collapsible(false).resizable(true).default_size([600.0, 380.0]).show_fill(ctx, |ui| {
        ui.label(RichText::new(t!("Your identity is a cryptographic key pair that the server uses to recognize you. Keep a backup (Export) to keep your permissions.")).weak());
        ui.separator();
        let narrow = narrow_dialog(ui);
        ui.with_layout(side_or_stacked(narrow), |ui| {
            ui.vertical(|ui| {
                ui.set_width(if narrow { ui.available_width() } else { 180.0 });
                for (i, id) in app.settings.identities.iter().enumerate() {
                    let label = if i == app.settings.default_identity { format!("{} (default)", id.name) } else { id.name.clone() };
                    if ui.selectable_label(d.selected == i, label).clicked() {
                        d.selected = i;
                    }
                }
                ui.add_space(6.0);
                ui.add(egui::TextEdit::singleline(&mut d.new_name).hint_text(t!("New identity name")).desired_width(fit(ui, 180.0)));
                if ui.button(t!("➕ Create")).clicked() {
                    let name = if d.new_name.trim().is_empty() { tf!("Identity {}", app.settings.identities.len() + 1) } else { d.new_name.trim().to_string() };
                    app.settings.identities.push(Identity::generate(&name));
                    d.selected = app.settings.identities.len() - 1;
                    d.new_name.clear();
                    app.settings.save();
                }
            });
            ui.separator();
            ui.vertical(|ui| {
                let count = app.settings.identities.len();
                let is_default = d.selected == app.settings.default_identity;
                if let Some(id) = app.settings.identities.get_mut(d.selected) {
                    egui::Grid::new("idg").num_columns(2).show(ui, |ui| {
                        form_row(ui, t!("Name:"), |ui| {
                            ui.add(egui::TextEdit::singleline(&mut id.name).desired_width(fit(ui, 280.0)));
                        });
                        form_row(ui, t!("Unique ID:"), |ui| {
                            // Long IDs wrap on phones instead of widening the page.
                            ui.add(egui::Label::new(RichText::new(id.uid()).monospace()).selectable(true).wrap());
                        });
                    });
                    let key = id.key.clone();
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(t!("📋 Export (copy key)")).on_hover_text(t!("Copies the private key to the clipboard. Keep it secret!")).clicked() {
                            ctx.copy_text(key.clone());
                        }
                        if ui.add_enabled(!is_default, egui::Button::new(t!("Set as default"))).clicked() {
                            app.settings.default_identity = d.selected;
                        }
                        if ui.add_enabled(count > 1, egui::Button::new(t!("🗑 Delete"))).clicked() {
                            app.settings.identities.remove(d.selected);
                            if app.settings.default_identity >= app.settings.identities.len() {
                                app.settings.default_identity = 0;
                            }
                            d.selected = 0;
                        }
                    });
                }
                ui.separator();
                ui.label(t!("Import identity (paste an exported key):"));
                ui.add(egui::TextEdit::singleline(&mut d.import).password(true).desired_width(fit(ui, 300.0)));
                if ui.button(t!("Import")).clicked() {
                    if voxa_proto::identity::KeyPair::import(&d.import).is_some() {
                        app.settings.identities.push(Identity { name: format!("Imported {}", app.settings.identities.len() + 1), key: d.import.trim().to_string(), avatar_color: None, avatar_image: None });
                        d.selected = app.settings.identities.len() - 1;
                        d.import.clear();
                    } else {
                        app.dlg.error = Some(t!("That is not a valid Voxa identity key.").into());
                    }
                }
            });
        });
    });
    if open {
        app.dlg.identities = Some(d);
    } else {
        app.settings.save();
    }
}

// ---------------------------------------------------------------- channels & server

fn channel_dialog(app: &mut VoxaApp, ctx: &egui::Context) {
    let Some(mut d) = app.dlg.channel.take() else { return };
    let Some(s) = &app.sess else { return };
    let mut open = true;
    let mut close = false;
    let title = if d.id.is_some() { t!("Edit Channel") } else { t!("Create Channel") };
    egui::Window::new(title).open(&mut open).collapsible(false).resizable(true).default_width(480.0).show_fill(ctx, |ui| {
        egui::Grid::new("chg").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            // A separator is a channel whose name carries a TeamSpeak-style tag
            // ("[cspacer]Games"); the controls below edit the parts of that name.
            let mut sep = voxa_proto::spacer(&d.edit.name);
            form_row(ui, t!("Kind:"), |ui| {
                ui.vertical(|ui| {
                    let was = sep.is_some();
                    let mut is_sep = was;
                    ui.radio_value(&mut is_sep, false, t!("Channel"));
                    ui.radio_value(&mut is_sep, true, t!("Separator (organises the list, nobody can join it)"));
                    if is_sep && !was {
                        sep = Some(voxa_proto::Spacer { align: voxa_proto::SpacerAlign::Center, number: None, text: std::mem::take(&mut d.edit.name) });
                        if d.edit.kind == ChannelKind::Temporary {
                            d.edit.kind = ChannelKind::Permanent;
                        }
                        d.edit.is_default = false;
                    } else if !is_sep && was {
                        d.edit.name = sep.take().map(|s| s.text).unwrap_or_default();
                    }
                });
            });
            if let Some(sp) = &mut sep {
                use voxa_proto::SpacerAlign;
                form_row(ui, t!("Style:"), |ui| {
                    ui.vertical(|ui| {
                        ui.radio_value(&mut sp.align, SpacerAlign::Center, t!("Text in the middle"));
                        ui.radio_value(&mut sp.align, SpacerAlign::Left, t!("Text on the left"));
                        ui.radio_value(&mut sp.align, SpacerAlign::Right, t!("Text on the right"));
                        ui.radio_value(&mut sp.align, SpacerAlign::Repeat, t!("Line (the text repeated across the row)"));
                    });
                });
                form_row(ui, t!("Text:"), |ui| {
                    ui.vertical(|ui| {
                        let hint = if sp.align == SpacerAlign::Repeat { "e.g. ─ or - (empty = a thin line)" } else { "e.g. Games" };
                        ui.add(egui::TextEdit::singleline(&mut sp.text).hint_text(hint).desired_width(320.0));
                        if sp.align == SpacerAlign::Repeat {
                            ui.horizontal(|ui| {
                                for (label, text) in [("────", "─"), ("════", "═"), ("- - -", "- "), ("· · ·", "· "), ("~~~~", "~")] {
                                    if ui.small_button(label).clicked() {
                                        sp.text = text.into();
                                    }
                                }
                            });
                        }
                    });
                });
                d.edit.name = sp.name();
                form_row(ui, t!("Parent:"), |ui| {
                    let label = d.edit.parent.and_then(|p| s.channels.get(&p)).map(|c| s.channel_path(c.id)).unwrap_or("(server root)".into());
                    egui::ComboBox::from_id_salt("chparent").width(fit(ui, 320.0)).selected_text(label).show_ui(ui, |ui| {
                        ui.selectable_value(&mut d.edit.parent, None, t!("(server root)"));
                        for c in s.channels.values().filter(|c| Some(c.id) != d.id && !voxa_proto::is_spacer(&c.name)) {
                            ui.selectable_value(&mut d.edit.parent, Some(c.id), s.channel_path(c.id));
                        }
                    });
                });
                form_row(ui, t!("Kept:"), |ui| {
                    ui.vertical(|ui| {
                        ui.radio_value(&mut d.edit.kind, ChannelKind::Permanent, t!("Permanent"));
                        ui.radio_value(&mut d.edit.kind, ChannelKind::SemiPermanent, t!("Until the server restarts"));
                    });
                });
                form_row(ui, t!("Sort order:"), |ui| {
                    ui.add(egui::DragValue::new(&mut d.edit.sort));
                });
                return;
            }
            form_row(ui, t!("Name:"), |ui| {
                ui.add(egui::TextEdit::singleline(&mut d.edit.name).desired_width(320.0));
            });
            form_row(ui, t!("Topic:"), |ui| {
                ui.add(egui::TextEdit::singleline(&mut d.edit.topic).desired_width(320.0));
            });
            form_row(ui, t!("Description:"), |ui| {
                ui.add(egui::TextEdit::multiline(&mut d.edit.description).desired_width(320.0).desired_rows(4));
            });
            form_row(ui, t!("Password:"), |ui| {
                ui.vertical(|ui| {
                    if d.id.is_some() {
                        ui.checkbox(&mut d.change_password, if d.had_password { t!("Change password (empty = remove)") } else { t!("Set password") });
                    }
                    if d.change_password {
                        ui.add(egui::TextEdit::singleline(&mut d.password).password(true).desired_width(320.0));
                    }
                });
            });
            form_row(ui, t!("Parent:"), |ui| {
                let label = d.edit.parent.and_then(|p| s.channels.get(&p)).map(|c| s.channel_path(c.id)).unwrap_or("(server root)".into());
                egui::ComboBox::from_id_salt("chparent").width(fit(ui, 320.0)).selected_text(label).show_ui(ui, |ui| {
                    ui.selectable_value(&mut d.edit.parent, None, t!("(server root)"));
                    for c in s.channels.values() {
                        if Some(c.id) != d.id {
                            ui.selectable_value(&mut d.edit.parent, Some(c.id), s.channel_path(c.id));
                        }
                    }
                });
            });
            form_row(ui, t!("Channel type:"), |ui| {
                ui.vertical(|ui| {
                    ui.radio_value(&mut d.edit.kind, ChannelKind::Permanent, t!("Permanent"));
                    ui.radio_value(&mut d.edit.kind, ChannelKind::SemiPermanent, t!("Semi-Permanent (until server restart)"));
                    ui.radio_value(&mut d.edit.kind, ChannelKind::Temporary, t!("Temporary (deleted when empty)"));
                    ui.checkbox(&mut d.edit.is_default, t!("Default channel"));
                });
            });
            form_row(ui, t!("Max clients:"), |ui| {
                ui.checkbox(&mut d.unlimited, t!("Unlimited"));
                if !d.unlimited {
                    ui.add(egui::DragValue::new(&mut d.max).range(1..=1000));
                }
            });
            // Opus Music needs servers 1.10.0+ (older ones would drop the codec choice).
            let music_ok = s.supports("1.10.0");
            // Lossless needs servers 1.11.0+ (they keep the choice and protect old clients).
            let lossless_ok = s.supports("1.11.0");
            let mut codec = voxa_proto::codec_of(d.edit.codec_quality);
            let mut quality = voxa_proto::quality_of(d.edit.codec_quality);
            if music_ok {
                form_row(ui, t!("Codec:"), |ui| {
                    ui.vertical(|ui| {
                        ui.radio_value(&mut codec, voxa_proto::VoiceCodec::OpusVoice, t!("Opus Voice")).on_hover_text(t!("Mono, tuned for speech. Best for talking."));
                        ui.radio_value(&mut codec, voxa_proto::VoiceCodec::OpusMusic, t!("Opus Music")).on_hover_text(t!("Stereo, full sound quality, higher bitrate. For playing music; use Continuous transmission or push-to-talk so quiet passages are not cut off."));
                        if lossless_ok || codec == voxa_proto::VoiceCodec::Lossless {
                            ui.radio_value(&mut codec, voxa_proto::VoiceCodec::Lossless, t!("Lossless (16-bit, FLAC quality)")).on_hover_text(t!("Uncompressed-quality 16-bit 48 kHz stereo, bit exact. Uses about 0.8-1.5 Mbit/s per listener (the server's upload must carry it for everyone listening)."));
                        }
                    });
                });
            } else {
                codec = voxa_proto::VoiceCodec::OpusVoice;
            }
            if codec == voxa_proto::VoiceCodec::Lossless {
                form_row(ui, t!("Bandwidth:"), |ui| {
                    ui.label(RichText::new(t!("Up to 1.5 Mbit/s per listener (music is usually 0.8-1.1). No quality setting: every sample arrives exactly.")).small().weak());
                });
            } else {
                form_row(ui, t!("Codec quality:"), |ui| {
                    ui.add(egui::Slider::new(&mut quality, 0..=10));
                    let packed = voxa_proto::pack_codec(codec, quality);
                    ui.label(format!("~{} kbit/s{}", voxa_proto::channel_bitrate(packed) / 1000, if codec.stereo() { " stereo" } else { "" }));
                });
            }
            d.edit.codec_quality = voxa_proto::pack_codec(codec, quality);
            form_row(ui, t!("Needed talk power:"), |ui| {
                ui.add(egui::DragValue::new(&mut d.edit.needed_talk_power).range(0..=100));
            });
            form_row(ui, t!("Needed join power:"), |ui| {
                ui.add(egui::DragValue::new(&mut d.edit.needed_join_power).range(0..=100));
                ui.label(RichText::new(t!("0 = everyone · 10 = members (Normal) · 75 = admins")).small().weak());
            });
            form_row(ui, t!("Voice encryption:"), |ui| {
                ui.checkbox(&mut d.edit.voice_encrypted, t!("Encrypt voice (always on in Voxa)"));
            });
            form_row(ui, t!("Sort order:"), |ui| {
                ui.add(egui::DragValue::new(&mut d.edit.sort));
            });
            // Voxa Server 1.25.0+: groups that do not see this channel at all.
            if let Some(hidden) = &mut d.hidden {
                form_row(ui, t!("Hidden from:"), |ui| {
                    ui.vertical(|ui| {
                        let mut groups: Vec<&GroupInfo> = s.groups.values().filter(|g| g.kind == GroupKind::Server).collect();
                        groups.sort_by_key(|g| (g.sort, g.id));
                        let mine = s.me().map(|m| m.server_groups.clone()).unwrap_or_default();
                        for g in groups {
                            let mut on = hidden.contains(&g.id);
                            let own = mine.contains(&g.id);
                            let r = ui.add_enabled(!own || on, egui::Checkbox::new(&mut on, g.name.as_str()));
                            let r = if own { r.on_hover_text(t!("You are in this group")) } else { r };
                            if r.changed() {
                                hidden.retain(|x| *x != g.id);
                                if on {
                                    hidden.push(g.id);
                                }
                            }
                        }
                        ui.label(RichText::new(t!("People in these groups do not see this channel, its sub-channels, people or chat. Administrators always see it.")).small().weak());
                    });
                });
            }
        });
        let (ok, cancel) = ok_cancel(ui, "OK");
        if ok {
            let mut e = d.edit.clone();
            e.max_clients = if d.unlimited { None } else { Some(d.max) };
            e.password = if d.change_password {
                if d.password.is_empty() {
                    if d.id.is_some() { PasswordChange::Clear } else { PasswordChange::Keep }
                } else {
                    PasswordChange::Set(d.password.clone())
                }
            } else {
                PasswordChange::Keep
            };
            if let Some(mut sp) = voxa_proto::spacer(&e.name) {
                // Several separators can sit side by side: names must stay unique among
                // siblings, so a number goes into the tag when needed ("[*spacer2]─").
                let taken = |n: &str| s.channels.values().any(|c| Some(c.id) != d.id && c.parent == e.parent && c.name.eq_ignore_ascii_case(n));
                let mut k = sp.number.unwrap_or(0);
                while taken(&sp.name()) && k < 99_999 {
                    k += 1;
                    sp.number = Some(k);
                }
                e.name = sp.name();
                e.max_clients = None;
                e.password = if d.id.is_some() { PasswordChange::Clear } else { PasswordChange::Keep };
            }
            if let (Some(id), Some(h)) = (d.id, &d.hidden) {
                let mut new = h.clone();
                new.sort();
                let mut old = s.hidden_channels.get(&id).cloned().unwrap_or_default();
                old.sort();
                if new != old {
                    s.conn.send(C2S::SetChannelHidden { channel: id, groups: new });
                }
            }
            match d.id {
                Some(id) => s.conn.send(C2S::EditChannel { id, edit: e }),
                None => s.conn.send(C2S::CreateChannel(e)),
            }
            close = true;
        }
        if cancel {
            close = true;
        }
    });
    if open && !close {
        app.dlg.channel = Some(d);
    }
}

fn group_combo(ui: &mut Ui, id: &str, s: &Session, kind: GroupKind, v: &mut GroupId) {
    egui::ComboBox::from_id_salt(id).selected_text(s.group_name(*v)).show_ui(ui, |ui| {
        for g in s.groups.values().filter(|g| g.kind == kind) {
            ui.selectable_value(v, g.id, &g.name);
        }
    });
}

fn server_dialog(app: &mut VoxaApp, ctx: &egui::Context) {
    let Some(mut d) = app.dlg.server.take() else { return };
    let Some(s) = &app.sess else { return };
    let mut open = true;
    let mut close = false;
    egui::Window::new(t!("Edit Virtual Server")).open(&mut open).collapsible(false).resizable(true).default_width(520.0).show_fill(ctx, |ui| {
        egui::Grid::new("srv").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            form_row(ui, t!("Server name:"), |ui| {
                ui.add(egui::TextEdit::singleline(&mut d.edit.name).desired_width(340.0));
            });
            form_row(ui, t!("Welcome message:"), |ui| {
                ui.add(egui::TextEdit::multiline(&mut d.edit.welcome_message).desired_width(340.0).desired_rows(3));
            });
            form_row(ui, t!("Host message (popup):"), |ui| {
                ui.add(egui::TextEdit::multiline(&mut d.edit.host_message).desired_width(340.0).desired_rows(2));
            });
            form_row(ui, t!("Max clients:"), |ui| {
                ui.add(egui::DragValue::new(&mut d.edit.max_clients).range(1..=1024));
            });
            form_row(ui, t!("Password:"), |ui| {
                ui.vertical(|ui| {
                    ui.checkbox(&mut d.change_password, if d.had_password { t!("Change password (empty = remove)") } else { t!("Set a server password") });
                    if d.change_password {
                        ui.add(egui::TextEdit::singleline(&mut d.password).password(true));
                    }
                });
            });
            form_row(ui, t!("Default server group:"), |ui| group_combo(ui, "dsg", s, GroupKind::Server, &mut d.edit.default_server_group));
            form_row(ui, t!("Default channel group:"), |ui| group_combo(ui, "dcg", s, GroupKind::Channel, &mut d.edit.default_channel_group));
            form_row(ui, t!("Channel admin group:"), |ui| group_combo(ui, "cag", s, GroupKind::Channel, &mut d.edit.channel_admin_group));
            form_row(ui, t!("Chat history retention:"), |ui| {
                ui.add(egui::DragValue::new(&mut d.edit.chat_retention_days).range(0..=3650).suffix(" days"));
                ui.label(RichText::new(t!("(0 = keep forever)")).weak());
            });
            if let Some(m) = &mut d.auto_away {
                form_row(ui, t!("Auto away after:"), |ui| {
                    ui.add(egui::DragValue::new(m).range(0..=MAX_AUTO_AWAY_MINUTES).suffix(" min"));
                    ui.label(RichText::new(t!("without input (0 = never, at most 30)")).weak());
                });
            }
        });
        // Accounts (Voxa Server 1.25.0+).
        if let Some(p) = &mut d.accounts {
            ui.add_space(6.0);
            ui.label(RichText::new(t!("Accounts & security")).strong());
            ui.label(RichText::new(t!("Accounts add a username and password (and optionally an authenticator app) on top of each identity, so a copied identity key alone is not enough. People who must sign in only get Guest permissions until they do.")).small().weak());
            for (m, label, tip) in [
                (AccountMode::Off, t!("Off"), t!("The identity key alone, as before")),
                (AccountMode::Optional, t!("Optional"), t!("People may make an account to protect their identity")),
                (AccountMode::RequiredForStaff, t!("Required for staff"), t!("Staff must sign in: anyone whose groups give more than the default server group (e.g. moderators and admins)")),
                (AccountMode::Required, t!("Required for everyone"), t!("Everyone must sign in to get their permissions")),
            ] {
                ui.radio_value(&mut p.mode, m, label).on_hover_text(tip);
            }
            let required = matches!(p.mode, AccountMode::Required | AccountMode::RequiredForStaff);
            ui.add_enabled(required, egui::Checkbox::new(&mut p.mfa_for_staff, t!("Staff must also use an authenticator app (MFA)")));
            ui.label(RichText::new(t!("Forgotten passwords: people use a recovery code, or an administrator right-clicks them ▸ Reset Account Password to give them a temporary one.")).small().weak());
        }
        ui.add_space(6.0);
        ui.label(RichText::new(t!("File transfers")).strong());
        if let Some(l)=&mut d.transfers { transfer_options(ui,l); }
        if s.supports("1.31.0") {
            ui.horizontal_wrapped(|ui| {
                if ui.button(format!("{}…",t!("Server icon"))).clicked(){
                    if let Some(p)=crate::files::pick(crate::files::PickKind::ServerIcon,"Server icon",&["png","jpg","jpeg"],false,false).and_then(|v|v.into_iter().next()){
                        set_icon_picture(&mut d,&p);
                    }
                }
                if ui.button(t!("Use initials")).clicked(){d.icon_change=Some(None);d.icon_error=None;}
            });
            if let Some((_,paths))=crate::files::take(|k|*k==crate::files::PickKind::ServerIcon){if let Some(p)=paths.first(){set_icon_picture(&mut d,p);}}
            if let Some(note)=&d.icon_error{ui.label(note);}
        }
        if d.limits.is_some() {
            egui::Grid::new("srvfiles").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                form_row(ui, t!("Max file size:"), |ui| {
                    ui.checkbox(&mut d.max_unlimited, t!("Unlimited"));
                    if !d.max_unlimited {
                        ui.add(egui::DragValue::new(&mut d.max_gb).range(0.01..=1_000_000.0).speed(0.5).max_decimals(2).suffix(" GB"));
                    }
                });
                form_row(ui, t!("Storage per channel:"), |ui| {
                    ui.checkbox(&mut d.quota_unlimited, t!("Unlimited"));
                    if !d.quota_unlimited {
                        ui.add(egui::DragValue::new(&mut d.quota_gb).range(0.01..=10_000_000.0).speed(1.0).max_decimals(2).suffix(" GB"));
                    }
                });
            });
            ui.label(RichText::new(t!("Applies to uploads in every channel's file browser. Make sure the server disk has room.")).small().weak());
        } else if s.server.as_ref().map(|i| crate::app::server_at_least(&i.version, "1.3.0")).unwrap_or(false) {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(t!("Loading file limits..."));
            });
        } else {
            ui.label(RichText::new(t!("Update the server to 1.3.0 or newer to change file size limits here.")).weak());
        }
        let (ok, cancel) = ok_cancel(ui, "OK");
        if ok {
            let mut e = d.edit.clone();
            e.password = if d.change_password {
                if d.password.is_empty() { PasswordChange::Clear } else { PasswordChange::Set(d.password.clone()) }
            } else {
                PasswordChange::Keep
            };
            s.conn.send(C2S::EditServer(e));
            if let Some(icon)=d.icon_change.take(){s.conn.send(C2S::SetServerIcon(icon));}
            if let Some(l)=d.transfers.filter(|l|Some(*l)!=s.transfer_limits){s.conn.send(C2S::SetTransferLimits(l));}
            if let (Some(m), Some(old)) = (d.auto_away, s.server_options) {
                if m != old.auto_away_minutes {
                    s.conn.send(C2S::SetServerOptions(ServerOptions { auto_away_minutes: m }));
                }
            }
            if let (Some(new), Some(old)) = (d.accounts, s.account_policy) {
                if new.mode != old.mode || new.mfa_for_staff != old.mfa_for_staff {
                    s.conn.send(C2S::SetAccountPolicy(new));
                }
            }
            if let Some(old) = d.limits {
                let new = d.edited_limits();
                if new != old {
                    s.conn.send(C2S::SetFileLimits(new));
                }
            }
            close = true;
        }
        if cancel {
            close = true;
        }
    });
    if open && !close {
        app.dlg.server = Some(d);
    }
}

fn groups_dialog(app: &mut VoxaApp, ctx: &egui::Context) {
    let Some(mut d) = app.dlg.groups.take() else { return };
    let Some(s) = &app.sess else { return };
    let mut open = true;
    let title = if d.kind == GroupKind::Server { t!("Server Groups") } else { t!("Channel Groups") };
    egui::Window::new(title).open(&mut open).collapsible(false).resizable(true).default_size([760.0, 520.0]).show_fill(ctx, |ui| {
        let narrow = narrow_dialog(ui);
        ui.with_layout(side_or_stacked(narrow), |ui| {
            ui.vertical(|ui| {
                ui.set_width(if narrow { ui.available_width() } else { 200.0 });
                let mut groups: Vec<&GroupInfo> = s.groups.values().filter(|g| g.kind == d.kind).collect();
                groups.sort_by_key(|g| (g.sort, g.id));
                // The first group is shown right away (not an empty "Select a group").
                if d.edit.is_none() {
                    let first = d.selected.and_then(|id| s.groups.get(&id)).or(groups.first().copied());
                    if let Some(g) = first {
                        d.selected = Some(g.id);
                        d.edit = Some(g.clone());
                        d.members.clear();
                        s.conn.send(C2S::GroupMembers(g.id));
                    }
                }
                for g in groups {
                    if ui.selectable_label(d.selected == Some(g.id), &g.name).clicked() {
                        d.selected = Some(g.id);
                        d.edit = Some(g.clone());
                        d.members.clear();
                        s.conn.send(C2S::GroupMembers(g.id));
                    }
                }
                ui.separator();
                ui.add(egui::TextEdit::singleline(&mut d.new_name).hint_text(t!("New group name")).desired_width(fit(ui, 180.0)));
                if ui.button(t!("➕ Create group")).clicked() && !d.new_name.trim().is_empty() {
                    s.conn.send(C2S::CreateGroup { kind: d.kind, name: d.new_name.trim().to_string(), copy_from: d.selected });
                    d.new_name.clear();
                }
                ui.label(RichText::new(t!("New groups copy the selected group's permissions.")).weak().small());
            });
            ui.separator();
            ui.vertical(|ui| {
                let Some(g) = &mut d.edit else {
                    ui.label(t!("Select a group."));
                    return;
                };
                egui::Grid::new("gedit").num_columns(2).show(ui, |ui| {
                    form_row(ui, t!("Name:"), |ui| {
                        ui.add(egui::TextEdit::singleline(&mut g.name).desired_width(fit(ui, 280.0)));
                    });
                    form_row(ui, t!("Talk power:"), |ui| {
                        ui.add(egui::DragValue::new(&mut g.talk_power).range(0..=100));
                    });
                    form_row(ui, t!("Join power:"), |ui| {
                        ui.add(egui::DragValue::new(&mut g.join_power).range(0..=100))
                            .on_hover_text(t!("Members can enter channels whose \"needed join power\" is at most this value."));
                    });
                    form_row(ui, t!("Sort:"), |ui| {
                        ui.add(egui::DragValue::new(&mut g.sort));
                    });
                    form_row(ui, t!("Show name:"), |ui| {
                        ui.checkbox(&mut g.show_name, t!("Show group name next to members"));
                    });
                });
                ui.label(RichText::new(t!("Permissions")).strong());
                let q = perm_search(ui, "perm_search_groups");
                crate::updater::fill_list(ui, "perms", 250.0, 140.0, |ui| {
                    for (bit, name) in perm::NAMES.iter().filter(|(_, n)| perm_matches(&q, n)) {
                        let mut on = g.perms & bit != 0;
                        if ui.checkbox(&mut on, *name).changed() {
                            if on {
                                g.perms |= bit;
                            } else {
                                g.perms &= !bit;
                            }
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    if ui.button(t!("💾 Save group")).clicked() {
                        s.conn.send(C2S::EditGroup(g.clone()));
                    }
                    if ui.add_enabled(!g.builtin, egui::Button::new(t!("🗑 Delete group"))).clicked() {
                        s.conn.send(C2S::DeleteGroup(g.id));
                        d.selected = None;
                    }
                });
                ui.separator();
                ui.label(RichText::new(t!("Members")).strong());
                let gid = g.id;
                egui::ScrollArea::vertical().max_height(120.0).id_salt("members").show(ui, |ui| {
                    if d.members.is_empty() {
                        ui.label(RichText::new(t!("No members")).weak());
                    }
                    for m in &d.members {
                        ui.horizontal(|ui| {
                            ui.label(if m.online { "●" } else { "○" });
                            ui.label(&m.name);
                            ui.label(RichText::new(&m.uid).small().weak());
                            if d.kind == GroupKind::Server && ui.small_button(t!("Remove")).clicked() {
                                s.conn.send(C2S::SetServerGroup { uid: m.uid.clone(), group: gid, add: false });
                                s.conn.send(C2S::GroupMembers(gid));
                            }
                        });
                    }
                });
                if d.kind == GroupKind::Server {
                    ui.horizontal_wrapped(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut d.add_uid).hint_text(t!("Unique ID to add")).desired_width(fit(ui, 220.0)));
                        if ui.button(t!("Add member")).clicked() && !d.add_uid.trim().is_empty() {
                            s.conn.send(C2S::SetServerGroup { uid: d.add_uid.trim().to_string(), group: gid, add: true });
                            s.conn.send(C2S::GroupMembers(gid));
                            d.add_uid.clear();
                        }
                    });
                }
            });
        });
    });
    // Drop the edit copy when the group vanished.
    if let Some(sel) = d.selected {
        if !s.groups.contains_key(&sel) {
            d.selected = None;
            d.edit = None;
        }
    }
    if open {
        app.dlg.groups = Some(d);
    }
}

fn bans_dialog(app: &mut VoxaApp, ctx: &egui::Context) {
    let Some(mut d) = app.dlg.bans.take() else { return };
    let Some(s) = &app.sess else { return };
    let mut open = true;
    egui::Window::new(t!("Ban List")).open(&mut open).collapsible(false).resizable(true).default_size([760.0, 420.0]).show_fill(ctx, |ui| {
        crate::updater::fill_list(ui, "list3", 200.0, 100.0, |ui| {
            egui::Grid::new("bans").num_columns(8).striped(true).spacing([10.0, 4.0]).show(ui, |ui| {
                for h in [t!("Name"), t!("Unique ID"), t!("IP"), t!("Hardware"), t!("Reason"), t!("Expires"), t!("By"), ""] {
                    ui.label(RichText::new(h).strong());
                }
                ui.end_row();
                for b in &d.list {
                    ui.label(b.name.clone().unwrap_or_default());
                    ui.label(RichText::new(b.uid.clone().unwrap_or_default()).small());
                    ui.label(b.ip.clone().unwrap_or_default());
                    ui.label(if s.hw_bans.contains(&b.id) { t!("🖥 banned") } else { "" });
                    ui.label(&b.reason);
                    ui.label(b.expires.map(fmt_date).unwrap_or(t!("Never").into()));
                    ui.label(&b.by);
                    if ui.small_button(t!("Unban")).clicked() {
                        s.conn.send(C2S::Unban(b.id));
                    }
                    ui.end_row();
                }
            });
        });
        ui.separator();
        ui.label(RichText::new(t!("Add ban")).strong());
        egui::Grid::new("addban").num_columns(2).show(ui, |ui| {
            form_row(ui, t!("Unique ID:"), |ui| {
                ui.text_edit_singleline(&mut d.uid);
            });
            form_row(ui, t!("or IP address:"), |ui| {
                ui.text_edit_singleline(&mut d.ip);
            });
            form_row(ui, t!("Reason:"), |ui| {
                ui.text_edit_singleline(&mut d.reason);
            });
            form_row(ui, t!("Duration:"), |ui| {
                ui.add(egui::DragValue::new(&mut d.minutes).suffix(" min"));
                ui.label(RichText::new(t!("(0 = permanent)")).weak());
            });
        });
        ui.horizontal(|ui| {
            if ui.button(t!("Add ban")).clicked() {
                let target = if !d.uid.trim().is_empty() {
                    Some(BanTarget::Uid(d.uid.trim().into()))
                } else if !d.ip.trim().is_empty() {
                    Some(BanTarget::Ip(d.ip.trim().into()))
                } else {
                    None
                };
                if let Some(t) = target {
                    s.conn.send(C2S::Ban { target: t, duration_secs: Some(d.minutes * 60), reason: d.reason.clone() });
                    s.conn.send(C2S::BanList);
                    d.uid.clear();
                    d.ip.clear();
                }
            }
            if ui.button(t!("⟲ Refresh")).clicked() {
                s.conn.send(C2S::BanList);
            }
        });
    });
    if open {
        app.dlg.bans = Some(d);
    }
}

fn privkey_dialogs(app: &mut VoxaApp, ctx: &egui::Context) {
    if let Some(mut key) = app.dlg.privkey_use.take() {
        let mut keep = true;
        if text_prompt(ctx, t!("Use Privilege Key"), "Enter the privilege key you received:", &mut key, &mut keep, false) && !key.trim().is_empty() {
            app.send(C2S::UsePrivilegeKey(key.trim().to_string()));
        }
        if keep {
            app.dlg.privkey_use = Some(key);
        }
    }
    let Some(mut d) = app.dlg.privkey_create.take() else { return };
    let Some(s) = &app.sess else { return };
    let mut open = true;
    window(t!("Create Privilege Key")).open(&mut open).show_fill(ctx, |ui| {
        egui::Grid::new("pk").num_columns(2).show(ui, |ui| {
            form_row(ui, t!("Group:"), |ui| {
                egui::ComboBox::from_id_salt("pkg").selected_text(s.group_name(d.group)).show_ui(ui, |ui| {
                    for g in s.groups.values() {
                        let label = format!("{} ({})", g.name, if g.kind == GroupKind::Server { "server" } else { "channel" });
                        ui.selectable_value(&mut d.group, g.id, label);
                    }
                });
            });
            if s.groups.get(&d.group).map(|g| g.kind == GroupKind::Channel).unwrap_or(false) {
                form_row(ui, t!("Channel:"), |ui| {
                    egui::ComboBox::from_id_salt("pkc").selected_text(s.channel_path(d.channel)).show_ui(ui, |ui| {
                        for c in s.channels.values() {
                            ui.selectable_value(&mut d.channel, c.id, s.channel_path(c.id));
                        }
                    });
                });
            }
            form_row(ui, t!("Description:"), |ui| {
                ui.text_edit_singleline(&mut d.description);
            });
        });
        if ui.button(t!("Create key")).clicked() {
            s.conn.send(C2S::CreatePrivilegeKey { group: d.group, channel: Some(d.channel), description: d.description.clone() });
        }
        if let Some(k) = &d.result {
            ui.separator();
            ui.label(t!("Key created (single use):"));
            ui.horizontal(|ui| {
                ui.add(egui::Label::new(RichText::new(k).monospace()).selectable(true));
                if ui.button(t!("📋 Copy")).clicked() {
                    ctx.copy_text(k.clone());
                }
            });
        }
    });
    if open {
        app.dlg.privkey_create = Some(d);
    }
}

// ---------------------------------------------------------------- files

enum FileOp {
    UploadFiles(Vec<std::path::PathBuf>),
    UploadFolder(std::path::PathBuf),
    DownloadOne(String, std::path::PathBuf),
    DownloadMany(Vec<(String, bool)>, std::path::PathBuf),
}

fn files_dialog(app: &mut VoxaApp, ctx: &egui::Context) {
    let Some(mut d) = app.dlg.files.take() else { return };
    let Some(s) = &app.sess else { return };
    let mut open = true;
    let mut ops: Vec<FileOp> = Vec::new();
    let mut cmds: Vec<TransferCmd> = Vec::new();
    let cname = s.channels.get(&d.channel).map(|c| c.name.clone()).unwrap_or_default();
    let remote_of = |d: &FileBrowser, name: &str| if d.path.is_empty() { name.to_string() } else { format!("{}/{}", d.path, name) };

    // Files / folders dragged in from Explorer are uploaded into the current folder.
    let dropped: Vec<std::path::PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
    for p in dropped {
        if p.is_dir() {
            ops.push(FileOp::UploadFolder(p));
        } else {
            ops.push(FileOp::UploadFiles(vec![p]));
        }
    }
    let hovering_files = ctx.input(|i| !i.raw.hovered_files.is_empty());

    egui::Window::new(tf!("File Browser - {cname}"; cname = cname))
        .id(egui::Id::unique("filebrowser"))
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_size([700.0, 480.0])
        .show_fill(ctx, |ui| {
            let refresh = |d: &mut FileBrowser| {
                d.loading = true;
                d.selected.clear();
                d.anchor = None;
                d.confirm_delete = false;
                s.conn.send(C2S::FileList { channel: d.channel, path: d.path.clone() });
            };
            // Keyboard: Ctrl+A selects everything, Delete asks to delete the selection.
            let typing = ctx.memory(|m| m.focused().is_some());
            if !typing && ui.ui_contains_pointer() {
                if ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::A)) {
                    d.selected = d.entries.iter().map(|e| e.name.clone()).collect();
                }
                if ui.input(|i| i.key_pressed(egui::Key::Delete)) && !d.selected.is_empty() {
                    d.confirm_delete = true;
                }
            }

            ui.horizontal_wrapped(|ui| {
                if ui.add_enabled(!d.path.is_empty(), egui::Button::new(t!("⬆ Up"))).clicked() {
                    d.path = d.path.rsplit_once('/').map(|(a, _)| a.to_string()).unwrap_or_default();
                    refresh(&mut d);
                }
                if ui.button(t!("⟲ Refresh")).clicked() {
                    refresh(&mut d);
                }
                // Android: what was chosen in Voxa's file browser.
                if let Some((kind, files)) = crate::files::take(|k| matches!(k, crate::files::PickKind::Upload | crate::files::PickKind::UploadFolder)) {
                    match kind {
                        crate::files::PickKind::UploadFolder => ops.extend(files.into_iter().take(1).map(FileOp::UploadFolder)),
                        _ => ops.push(FileOp::UploadFiles(files)),
                    }
                }
                ui.separator();
                if ui.button(t!("📄 Upload Files...")).clicked() {
                    if let Some(files) = crate::files::pick(crate::files::PickKind::Upload, "Upload files", &[], true, false) {
                        ops.push(FileOp::UploadFiles(files));
                    }
                }
                if ui.button(t!("📂 Upload Folder...")).on_hover_text(t!("Uploads a whole folder including its sub-folders")).clicked() {
                    if let Some(folder) = crate::files::pick(crate::files::PickKind::UploadFolder, "Upload folder", &[], false, true).and_then(|f| f.into_iter().next()) {
                        ops.push(FileOp::UploadFolder(folder));
                    }
                }
                if ui.button(t!("📁 New Folder")).clicked() {
                    d.new_folder = Some(String::new());
                }
                ui.separator();
                let n = d.selected.len();
                let dl_label = if n > 1 { tf!("⬇ Download ({n})"; n = n) } else { t!("⬇ Download").to_string() };
                if ui.add_enabled(n > 0, egui::Button::new(dl_label)).clicked() {
                    let items: Vec<(String, bool)> = d
                        .entries
                        .iter()
                        .filter(|e| d.selected.contains(&e.name))
                        .map(|e| (remote_of(&d, &e.name), e.is_dir))
                        .collect();
                    if items.len() == 1 && !items[0].1 {
                        let name = items[0].0.rsplit('/').next().unwrap_or(&items[0].0).to_string();
                        if let Some(p) = crate::files::save_as(&name) {
                            ops.push(FileOp::DownloadOne(items[0].0.clone(), p));
                        }
                    } else if let Some(dest) = crate::files::save_folder("Download into folder") {
                        ops.push(FileOp::DownloadMany(items, dest));
                    }
                }
                let del_label = if n > 1 { tf!("🗑 Delete ({n})"; n = n) } else { t!("🗑 Delete").to_string() };
                if ui.add_enabled(n > 0, egui::Button::new(del_label)).clicked() {
                    d.confirm_delete = true;
                }
            });

            if let Some(name) = &mut d.new_folder {
                let mut create = false;
                let mut cancel = false;
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(name).hint_text(t!("Folder name")));
                    create = ui.button(t!("Create")).clicked();
                    cancel = ui.button(t!("Cancel")).clicked();
                });
                if create && !name.trim().is_empty() {
                    let p = if d.path.is_empty() { name.trim().to_string() } else { format!("{}/{}", d.path, name.trim()) };
                    s.conn.send(C2S::FileMkdir { channel: d.channel, path: p });
                    d.new_folder = None;
                    refresh(&mut d);
                } else if cancel {
                    d.new_folder = None;
                }
            }

            if d.confirm_delete {
                let n = d.selected.len();
                let folders = d.entries.iter().filter(|e| e.is_dir && d.selected.contains(&e.name)).count();
                Frame::new().fill(Color32::from_rgb(0x5A, 0x1E, 0x22)).corner_radius(6).inner_margin(Margin::same(8)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let what = if folders > 0 { tf!("{n} item(s), including everything inside {folders} folder(s)"; n = n, folders = folders) } else { format!("{n} file(s)") };
                    ui.label(RichText::new(tf!("Delete {what}? This cannot be undone."; what = what)).color(Color32::WHITE));
                    ui.horizontal(|ui| {
                        if ui.add(egui::Button::new(RichText::new(t!("Delete")).color(Color32::WHITE)).fill(Color32::from_rgb(0xED, 0x42, 0x45))).clicked() {
                            let names: Vec<String> = d.selected.iter().cloned().collect();
                            for name in names {
                                s.conn.send(C2S::FileDelete { channel: d.channel, path: remote_of(&d, &name) });
                            }
                            refresh(&mut d);
                        }
                        if ui.button(t!("Cancel")).clicked() {
                            d.confirm_delete = false;
                        }
                    });
                });
            }

            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("/{}", d.path)).monospace());
                if !d.selected.is_empty() {
                    ui.label(RichText::new(tf!("· {} of {} selected", d.selected.len(), d.entries.len())).weak());
                }
            });
            ui.separator();
            let mut enter_dir = None;
            crate::updater::fill_list(ui, "files", 220.0, 140.0, |ui| {
                if d.loading {
                    ui.spinner();
                }
                if hovering_files {
                    ui.label(RichText::new(t!("⬇ Drop here to upload into this folder")).strong().color(Color32::from_rgb(0x25, 0x80, 0xC3)));
                }
                egui::Grid::new("files").num_columns(4).striped(true).spacing([14.0, 4.0]).show(ui, |ui| {
                    // Header with "select all".
                    let all = !d.entries.is_empty() && d.selected.len() == d.entries.len();
                    let mut all_box = all;
                    if ui.checkbox(&mut all_box, "").on_hover_text(t!("Select all (Ctrl+A)")).changed() {
                        if all_box {
                            d.selected = d.entries.iter().map(|e| e.name.clone()).collect();
                        } else {
                            d.selected.clear();
                        }
                    }
                    ui.label(RichText::new(t!("Name")).strong());
                    ui.label(RichText::new(t!("Size")).strong());
                    ui.label(RichText::new(t!("Modified")).strong());
                    ui.end_row();
                    for (idx, e) in d.entries.clone().iter().enumerate() {
                        let mut checked = d.selected.contains(&e.name);
                        if ui.checkbox(&mut checked, "").changed() {
                            if checked {
                                d.selected.insert(e.name.clone());
                            } else {
                                d.selected.remove(&e.name);
                            }
                            d.anchor = Some(idx);
                        }
                        let label = format!("{} {}", if e.is_dir { "📁" } else { "📄" }, e.name);
                        let r = ui.selectable_label(d.selected.contains(&e.name), label);
                        if r.clicked() {
                            let m = ui.input(|i| i.modifiers);
                            if m.shift {
                                // Range from the last clicked row.
                                let a = d.anchor.filter(|a| *a < d.entries.len()).unwrap_or(idx);
                                if !m.command {
                                    d.selected.clear();
                                }
                                for x in d.entries[a.min(idx)..=a.max(idx)].iter() {
                                    d.selected.insert(x.name.clone());
                                }
                            } else if m.command {
                                if !d.selected.remove(&e.name) {
                                    d.selected.insert(e.name.clone());
                                }
                                d.anchor = Some(idx);
                            } else {
                                d.selected.clear();
                                d.selected.insert(e.name.clone());
                                d.anchor = Some(idx);
                            }
                        }
                        if r.double_clicked() && e.is_dir {
                            enter_dir = Some(e.name.clone());
                        }
                        ui.label(if e.is_dir { String::new() } else { fmt_size(e.size) });
                        ui.label(fmt_date(e.modified));
                        ui.end_row();
                    }
                });
                if d.entries.is_empty() && !d.loading {
                    ui.label(RichText::new(t!("This folder is empty. Upload files or a folder, or drag them in from Explorer.")).weak());
                }
            });
            if let Some(dir) = enter_dir {
                d.path = remote_of(&d, &dir);
                refresh(&mut d);
            }
            ui.label(RichText::new(t!("Tip: Ctrl+click / Shift+click to select several, Ctrl+A for all, Delete to remove.")).small().weak());
            if let Some(l) = s.file_limits {
                let lim = |mb: u64| if mb == 0 { "unlimited".to_string() } else { fmt_size(mb * 1024 * 1024) };
                ui.label(RichText::new(tf!("Max file size: {} · Storage per channel: {}", lim(l.max_upload_mb), lim(l.channel_quota_mb))).small().weak());
            }
            ui.separator();
            egui::ScrollArea::vertical().id_salt("fb_transfers").max_height(130.0).auto_shrink([false, true]).show(ui, |ui| {
                cmds = transfer_list(ui, s, 50);
            });
        });
    run_transfer_cmds(app, std::mem::take(&mut cmds));
    let (ch, path) = (d.channel, d.path.clone());
    if open {
        app.dlg.files = Some(d);
    }
    for op in ops {
        match op {
            FileOp::UploadFiles(files) => {
                for f in files {
                    app.start_upload(ch, &path, f);
                }
            }
            FileOp::UploadFolder(folder) => app.upload_folder(ch, &path, folder),
            FileOp::DownloadOne(remote, local) => app.start_download(ch, remote, local),
            FileOp::DownloadMany(items, dest) => app.download_many(ch, items, dest),
        }
    }
}

enum TransferCmd {
    Cancel(u32),
    Retry(u32),
}

fn transfer_list(ui: &mut Ui, s: &Session, max: usize) -> Vec<TransferCmd> {
    let mut cmds = Vec::new();
    let list: Vec<(&u32, &Transfer)> = s.transfers.iter().rev().take(max).collect();
    if list.is_empty() {
        ui.label(RichText::new(t!("No file transfers")).weak());
    }
    for (id, t) in list {
        ui.horizontal(|ui| {
            ui.label(if t.upload { "⬆" } else { "⬇" });
            ui.label(&t.name);
            let done = t.done.load(Ordering::Relaxed);
            match &t.state {
                TransferState::Queued => {
                    ui.label(RichText::new("queued").weak());
                }
                TransferState::Waiting => {
                    ui.spinner();
                    ui.label(t!("waiting for server..."));
                }
                TransferState::Active => {
                    let frac = if t.size > 0 { done as f32 / t.size as f32 } else { 0.0 };
                    ui.add(egui::ProgressBar::new(frac).desired_width(160.0).text(format!("{} / {}", fmt_size(done), fmt_size(t.size))));
                }
                TransferState::Done => {
                    ui.label(RichText::new(format!("done ({})", fmt_size(t.size.max(done)))).color(Color32::from_rgb(0x4C, 0xC0, 0x5A)));
                }
                TransferState::Failed(e) => {
                    ui.label(RichText::new(format!("failed: {e}")).color(Color32::from_rgb(0xE0, 0x50, 0x50)));
                }
            }
            if t.is_running() || matches!(t.state, TransferState::Queued) {
                if ui.small_button(t!("✖ Cancel")).clicked() {
                    cmds.push(TransferCmd::Cancel(*id));
                }
            } else if matches!(t.state, TransferState::Failed(_)) && ui.small_button(t!("⟲ Retry")).clicked() {
                cmds.push(TransferCmd::Retry(*id));
            }
        });
    }
    cmds
}

fn run_transfer_cmds(app: &mut VoxaApp, cmds: Vec<TransferCmd>) {
    for c in cmds {
        match c {
            TransferCmd::Cancel(id) => app.cancel_transfer(id),
            TransferCmd::Retry(id) => app.retry_transfer(id),
        }
    }
}

fn transfers_dialog(app: &mut VoxaApp, ctx: &egui::Context) {
    if !app.dlg.transfers {
        return;
    }
    let mut open = true;
    let mut clear = false;
    let mut cmds = Vec::new();
    if let Some(s) = &app.sess {
        egui::Window::new(t!("File Transfers")).open(&mut open).resizable(true).default_size([520.0, 320.0]).show_fill(ctx, |ui| {
            crate::updater::fill_list(ui, "list4", 36.0, 80.0, |ui| {
                cmds = transfer_list(ui, s, 500);
            });
            clear = ui.button(t!("Clear finished")).clicked();
        });
    }
    run_transfer_cmds(app, cmds);
    if clear {
        if let Some(s) = &mut app.sess {
            s.transfers.retain(|_, t| t.is_running());
        }
    }
    app.dlg.transfers = open;
}

// ---------------------------------------------------------------- screen share

/// Starts sharing `src` with the current channel.
pub fn start_share(app: &mut VoxaApp, ctx: &egui::Context, src: crate::capture::Source, settings: StreamSettings) {
    let Some(s) = &mut app.sess else { return };
    if s.direct.capturing() {
        app.dlg.error = Some("Stop private capture before starting a channel broadcast.".into());
        return;
    }
    if !s.bulk_ready {
        app.dlg.error = Some(t!("The stream connection is not ready yet. Please try again in a moment.").into());
        return;
    }
    app.settings.stream = settings.clone();
    app.settings.save();
    let (kind, title, w, h) = match &src {
        crate::capture::Source::Monitor { name, w, h, .. } => (StreamKind::Screen, name.clone(), *w as u32, *h as u32),
        crate::capture::Source::Window { title, .. } => (StreamKind::Window, title.clone(), 0, 0),
    };
    let (w, h) = if w > settings.max_width && w > 0 { (settings.max_width, h * settings.max_width / w) } else { (w, h) };
    s.conn.send(C2S::StartStream(StreamInfo { kind, title, width: w, height: h, fps: settings.fps }));
    let preview = crate::stream::PreviewSink { frames: s.viewer.frames.clone(), me: s.me, ctx: ctx.clone() };
    // Sound: screens share everything except Voxa itself, applications only their own.
    let audio_target = match &src {
        crate::capture::Source::Monitor { .. } => Some(crate::loopback::Target::AllExceptVoxa),
        crate::capture::Source::Window { hwnd, .. } => crate::loopback::window_process(*hwnd).map(crate::loopback::Target::Process),
    };
    let server_ok = s.supports("1.6.0");
    let audio = audio_target
        .filter(|_| cfg!(windows))
        .filter(|_| settings.audio && server_ok)
        .map(|target| crate::stream::AudioSetup { target, ctl: s.conn.bulk_ctl.clone() });
    let streamer = crate::stream::Streamer::start(src, settings.clone(), s.conn.bulk_tx.clone(), preview, audio);
    s.log(EventKind::Good, t!("You started sharing your screen - your own preview is shown above the chat"));
    if settings.audio && !server_ok {
        s.log(EventKind::Info, t!("Sound is not shared: this needs Voxa Server 1.6.0 or newer."));
    } else if let Some(e) = &streamer.audio_error {
        s.log(EventKind::Warn, tf!("Sound is not shared: {e}"; e = e));
    }
    s.streamer = Some(streamer);
}
fn share_dialog(app: &mut VoxaApp, ctx: &egui::Context) {
    let Some(mut d) = app.dlg.share.take() else { return };
    let mut open = true;
    let mut close = false;
    let mut start = None;
    if d.thumbs.is_none() {
        d.thumbs = Some(crate::share_picker::Thumbs::start(ctx, d.sources.clone()));
    }
    let (windows, screens): (Vec<_>, Vec<_>) = d.sources.iter().cloned().partition(|s| matches!(s, crate::capture::Source::Window { .. }));
    let title = d
        .direct_to
        .as_ref()
        .map(|(_, uid)| {
            format!(
                "Private screen share · {}",
                app.sess.as_ref().and_then(|s| s.clients.values().find(|c| c.uid == *uid)).map(|c| c.nickname.as_str()).unwrap_or("DM")
            )
        })
        .unwrap_or_else(|| t!("Share your screen").into());
    egui::Window::new(title)
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_size([800.0, 600.0])
        .show_fill(ctx, |ui| {
            ui.horizontal(|ui| {
                for (i, label) in [(0usize, format!("🗔 Applications ({})", windows.len())), (1, format!("🖥 Screens ({})", screens.len()))] {
                    if ui.selectable_label(d.tab == i, RichText::new(label).strong()).clicked() {
                        d.tab = i;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(t!("⟲ Refresh")).on_hover_text(t!("Find newly opened windows")).clicked() {
                        d.sources = crate::capture::sources();
                        if let Some(t) = &d.thumbs {
                            t.set_sources(d.sources.clone());
                        }
                    }
                    ui.label(RichText::new(t!("🔒 Encrypted")).small().weak())
                        .on_hover_text(t!("Voice and video are encrypted between every member and the server (like all Voxa traffic)"));
                });
            });
            ui.separator();
            let list = if d.tab == 0 { &windows } else { &screens };
            let thumbs = d.thumbs.as_ref().expect("started above");
            crate::updater::fill_list(ui, "share_sources", 150.0, 160.0, |ui| {
                if list.is_empty() {
                    ui.add_space(20.0);
                    ui.label(RichText::new(if d.tab == 0 { t!("No application windows found. Open the app you want to share and press Refresh.") } else { t!("No screens found.") }).weak());
                }
                if let Some(src) = crate::share_picker::grid(ui, list, thumbs, &mut d.selected) {
                    start = Some(src);
                }
            });
            ui.separator();
            if d.direct_to.is_none() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(t!("Frame rate:"));
                    ui.add(egui::Slider::new(&mut d.settings.fps, 1..=60).suffix(" fps"));
                    ui.add_space(8.0);
                    ui.label(t!("Quality:"));
                    ui.add(egui::Slider::new(&mut d.settings.quality, 20..=95));
                    ui.add_space(8.0);
                    if cfg!(windows) {
                        ui.checkbox(&mut d.settings.audio, t!("🔊 Share sound")).on_hover_text(t!("Screens: everything your PC plays, except Voxa itself (so nobody hears the voice chat twice). Applications: only that application's sound."));
                    }
                    ui.add_space(8.0);
                    ui.label(t!("Max width:"));
                    egui::ComboBox::from_id_salt("sharew").selected_text(format!("{} px", d.settings.max_width)).show_ui(ui, |ui| {
                        for w in [854u32, 1280, 1600, 1920, 2560, 3840] {
                            ui.selectable_value(&mut d.settings.max_width, w, format!("{w} px"));
                        }
                    });
                });
            }
            let chosen = d.selected.as_ref().and_then(|k| d.sources.iter().find(|s| &s.key() == k)).cloned();
            ui.horizontal(|ui| {
                let label = match &chosen {
                    Some(crate::capture::Source::Window { title, .. }) => tf!("📺 Share \"{}\"", crate::share_picker::ellipsize(title, 40)),
                    Some(crate::capture::Source::Monitor { name, .. }) => tf!("📺 Share {name}"; name = name),
                    None => t!("📺 Go Live").to_string(),
                };
                let go = egui::Button::new(RichText::new(label).color(Color32::WHITE).strong()).fill(Color32::from_rgb(0x25, 0x80, 0xC3));
                if ui.add_enabled(chosen.is_some(), go).on_disabled_hover_text(t!("Pick an application or screen first")).clicked() {
                    start = chosen.clone();
                }
                if ui.button(t!("Cancel")).clicked() {
                    close = true;
                }
                ui.label(RichText::new(if d.direct_to.is_some() {"Only the DM recipient can accept this invitation."}else{t!("Tip: double-click a preview to start right away. The stream is relayed through the server.")}).small().weak());
            });
        });
    if let Some(src) = start {
        close = true;
        if let Some((peer, uid)) = d.direct_to.take() {
            if let Some(s) = app.sess.as_mut().filter(|s| {
                s.streamer.is_none() && s.camera.is_none() && !s.blocks.contains(&uid)
                    && s.clients.get(&peer).is_some_and(|c| c.uid == uid)
                    && s.dms.iter().any(|d| d.open && d.uid == uid)
            }) {
                s.direct.invite(&s.conn, peer, uid, crate::private_media::Feed::Screen(src));
            }
        } else {
            start_share(app, ctx, src, d.settings.clone());
        }
    }
    if open && !close {
        app.dlg.share = Some(d);
    }
}

// ---------------------------------------------------------------- small prompts

fn chat_dialogs(app: &mut VoxaApp, ctx: &egui::Context) {
    // Remove someone from the server (Voxa Server 1.23.0+).
    if let Some((uid, name)) = app.dlg.forget.take() {
        let mut open = true;
        let mut close = false;
        window(t!("Remove from Server")).open(&mut open).show_fill(ctx, |ui| {
            ui.set_max_width(ui.available_width().min(440.0));
            ui.label(RichText::new(&name).strong());
            ui.label(RichText::new(&uid).small().monospace().weak());
            ui.add_space(4.0);
            ui.label(t!("The server forgets them: their server groups, personal permissions, channel groups, picture and messages waiting for them. Their chat messages stay."));
            ui.label(RichText::new(t!("If they connect again they start fresh, like someone new (to keep them out, ban them instead).")).small().weak());
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(RichText::new(t!("Remove")).color(Color32::WHITE)).fill(Color32::from_rgb(0xED, 0x42, 0x45))).clicked() {
                    app.send_mut(C2S::ForgetClient(uid.clone()));
                    close = true;
                }
                if ui.button(t!("Cancel")).clicked() {
                    close = true;
                }
            });
        });
        if open && !close {
            app.dlg.forget = Some((uid, name));
        }
    }
    // "View as" (Voxa Server 1.30.0+): pick the server groups to preview the server as.
    if let Some(mut picked) = app.dlg.view_as.take() {
        let mut open = true;
        let mut close = false;
        let Some(s) = app.sess.as_ref() else { return };
        let real = s.me().map(|m| s.real_server_perms_of(m)).unwrap_or(0);
        let real_talk = s.me().map(|m| s.real_talk_power(m)).unwrap_or(0);
        let real_join = s.me().map(|m| s.real_join_power(m)).unwrap_or(0);
        let mut groups: Vec<GroupInfo> = s.groups.values().filter(|g| g.kind == GroupKind::Server).cloned().collect();
        groups.sort_by_key(|g| (g.sort, g.id));
        let mut send: Option<C2S> = None;
        window(t!("View As")).open(&mut open).show_centered(ctx, |ui| {
            ui.set_max_width(ui.available_width().min(440.0));
            ui.label(t!("See the server as members of these groups see it: their permissions, the channels they see, their talk and join power. Your channel group counts as the default one. Nobody else notices."));
            ui.label(RichText::new(t!("A yellow bar shows while you preview; ✖ Stop (or disconnecting) brings your own permissions back.")).small().weak());
            ui.add_space(4.0);
            for g in &groups {
                let allowed = g.perms & !real == 0 && (real == perm::ALL || (g.talk_power <= real_talk && g.join_power <= real_join));
                let mut on = picked.contains(&g.id);
                let r = ui.add_enabled(allowed, egui::Checkbox::new(&mut on, g.name.as_str()));
                let r = if allowed { r } else { r.on_disabled_hover_text(t!("It has permissions you do not have")) };
                if r.changed() {
                    picked.retain(|x| *x != g.id);
                    if on {
                        picked.push(g.id);
                    }
                }
            }
            ui.horizontal(|ui| {
                if ui.add_enabled(!picked.is_empty(), egui::Button::new(t!("👁 View as these groups"))).clicked() {
                    send = Some(C2S::ViewAs(Some(picked.clone())));
                    close = true;
                }
                if s.view_as.is_some() && ui.button(t!("✖ Stop viewing")).clicked() {
                    send = Some(C2S::ViewAs(None));
                    close = true;
                }
                if ui.button(t!("Cancel")).clicked() {
                    close = true;
                }
            });
        });
        if let Some(m) = send {
            app.send_mut(m);
        }
        if open && !close {
            app.dlg.view_as = Some(picked);
        }
    }
    // Reset someone's account password (Voxa Server 1.25.1+).
    if let Some((uid, name, mut remove_mfa)) = app.dlg.reset_account.take() {
        let mut open = true;
        let mut close = false;
        window(t!("Reset Account Password")).open(&mut open).show_centered(ctx, |ui| {
            ui.set_max_width(ui.available_width().min(440.0));
            ui.label(RichText::new(&name).strong());
            ui.label(RichText::new(&uid).small().monospace().weak());
            ui.add_space(4.0);
            ui.label(t!("The server makes a temporary password for their account and shows it to you once. Give it to them: they sign in with it and must then choose a new password. Their remembered devices are signed out."));
            ui.checkbox(&mut remove_mfa, t!("Also turn off their authenticator app (they lost their phone or key)"));
            ui.label(RichText::new(t!("Make sure it really is them asking (e.g. in person or by voice): whoever has the temporary password gets the account.")).small().weak());
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(RichText::new(t!("Reset password")).color(Color32::WHITE)).fill(Color32::from_rgb(0xED, 0x42, 0x45))).clicked() {
                    app.send_mut(C2S::ResetAccount { uid: uid.clone(), remove_mfa });
                    close = true;
                }
                if ui.button(t!("Cancel")).clicked() {
                    close = true;
                }
            });
        });
        if open && !close {
            app.dlg.reset_account = Some((uid, name, remove_mfa));
        }
    }
    // The temporary password from a reset, shown once.
    if let Some((user, pw)) = app.dlg.account_reset.take() {
        let mut open = true;
        let mut close = false;
        window(t!("Temporary Password")).open(&mut open).show_centered(ctx, |ui| {
            ui.set_max_width(ui.available_width().min(440.0));
            ui.label(tf!("The password of the account \"{user}\" was reset. Give them this temporary password (it is not shown again):"; user = user));
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(&pw).monospace().size(18.0).strong());
                if ui.button(t!("📋 Copy")).clicked() {
                    ui.ctx().copy_text(pw.clone());
                }
            });
            ui.label(RichText::new(t!("They sign in with username and this password, then choose a new password.")).small().weak());
            if ui.button(t!("Done")).clicked() {
                close = true;
            }
        });
        if open && !close {
            app.dlg.account_reset = Some((user, pw));
        }
    }
    // Delete a single message.
    if let Some((target, id, author, text)) = app.dlg.delete_msg.take() {
        let mut open = true;
        let mut close = false;
        window(t!("Delete Message")).open(&mut open).show_fill(ctx, |ui| {
            ui.set_max_width(ui.available_width().min(420.0));
            ui.label(t!("Delete this message? It is removed for everyone and from the chat history."));
            Frame::new().fill(ui.visuals().faint_bg_color).corner_radius(6).inner_margin(Margin::same(8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(&author).strong());
                let preview: String = text.chars().take(300).collect();
                ui.label(RichText::new(preview).font(crate::ui::chat_font(13.0)));
            });
            ui.label(RichText::new(t!("Tip: hold Shift while clicking 🗑 to delete without this question.")).small().weak());
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(RichText::new(t!("Delete")).color(Color32::WHITE)).fill(Color32::from_rgb(0xED, 0x42, 0x45))).clicked() {
                    match app.dlg.chat_key {
                        Some(key) => app.send_mut_as(key, C2S::DeleteMessage { target, id }),
                        None => app.send_mut(C2S::DeleteMessage { target, id }),
                    }
                    close = true;
                }
                if ui.button(t!("Cancel")).clicked() {
                    close = true;
                }
            });
        });
        if open && !close {
            app.dlg.delete_msg = Some((target, id, author, text));
        }
    }
    // Clear a whole chat.
    if let Some(target) = app.dlg.clear_chat.take() {
        let mut open = true;
        let mut close = false;
        let what = match target {
            TextTarget::Server => "the server chat".to_string(),
            TextTarget::Channel(ch) => format!(
                "the chat of channel \"{}\"",
                app.sess.as_ref().and_then(|s| s.channels.get(&ch)).map(|c| c.name.clone()).unwrap_or_default()
            ),
            TextTarget::Private(_) | TextTarget::Group(_) => "this conversation".into(),
        };
        window(t!("Clear Chat History")).open(&mut open).show_fill(ctx, |ui| {
            ui.set_max_width(ui.available_width().min(420.0));
            ui.label(RichText::new(tf!("Delete every message in {what}?"; what = what)).strong());
            ui.label(if matches!(target, TextTarget::Private(_)) {
                "This deletes your copy of the conversation from this PC. The other person keeps their own copy. It cannot be undone."
            } else {
                "This removes all messages for everyone and permanently deletes them from the server's chat history. It cannot be undone."
            });
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(RichText::new(t!("Clear history")).color(Color32::WHITE)).fill(Color32::from_rgb(0xED, 0x42, 0x45))).clicked() {
                    match app.dlg.chat_key {
                        Some(key) => app.send_mut_as(key, C2S::ClearChat(target)),
                        None => app.send_mut(C2S::ClearChat(target)),
                    }
                    close = true;
                }
                if ui.button(t!("Cancel")).clicked() {
                    close = true;
                }
            });
        });
        if open && !close {
            app.dlg.clear_chat = Some(target);
        }
    }
    // Per-user permissions.
    if let Some(mut d) = app.dlg.client_perms.take() {
        let Some(s) = &app.sess else { return };
        let mut open = true;
        let mut close = false;
        let mine = s.perms();
        let (from_groups, channel_group) = match s.clients.get(&d.client) {
            Some(c) => (s.server_perms_of(c), s.groups.get(&c.channel_group).map(|g| g.perms).unwrap_or(0)),
            None => (0, 0),
        };
        egui::Window::new(tf!("Permissions - {}", d.name))
            .id(egui::Id::unique(("clientperms", d.uid.as_str())))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size([460.0, 520.0])
            .show_fill(ctx, |ui| {
                ui.label(t!("Personal permissions apply to this user on top of their server and channel groups."));
                ui.label(RichText::new(tf!("Unique ID: {}", d.uid)).small().weak());
                ui.separator();
                if d.perms.is_none() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(t!("Loading..."));
                    });
                    return;
                }
                let q = perm_search(ui, "perm_search_client");
                crate::updater::fill_list(ui, "list6", 50.0, 120.0, |ui| {
                    for (bit, name) in perm::NAMES.iter().filter(|(_, n)| perm_matches(&q, n)) {
                        let via_group = (from_groups | channel_group) & bit != 0;
                        let mut on = d.edit & bit != 0;
                        ui.horizontal(|ui| {
                            // You can only grant what you have yourself (the server enforces this too).
                            let r = ui.add_enabled(mine & bit != 0 || on, egui::Checkbox::new(&mut on, *name));
                            if r.changed() {
                                if on {
                                    d.edit |= bit;
                                } else {
                                    d.edit &= !bit;
                                }
                            }
                            if via_group {
                                ui.label(RichText::new(t!("✔ already via group")).small().color(Color32::from_rgb(0x3B, 0xA5, 0x5D)));
                            }
                        });
                    }
                });
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button(t!("💾 Save")).clicked() {
                        s.conn.send(C2S::SetClientPerms { uid: d.uid.clone(), perms: d.edit });
                        close = true;
                    }
                    if ui.button(t!("Clear all")).clicked() {
                        d.edit = 0;
                    }
                    if ui.button(t!("Cancel")).clicked() {
                        close = true;
                    }
                });
            });
        if open && !close {
            app.dlg.client_perms = Some(d);
        }
    }
}

/// The original projects, linked from About (the license asks forks to keep them).
const SOURCE_LINKS: [(&str, &str); 2] = [
    ("Original Voxa client source", "https://github.com/dylan0760/voxa-client"),
    ("Original Voxa server source", "https://github.com/dylan0760/voxa-server"),
];

fn small_dialogs(app: &mut VoxaApp, ctx: &egui::Context) {
    // Channel password.
    if let Some((ch, mut pw)) = app.dlg.channel_password.take() {
        let mut keep = true;
        if text_prompt(ctx, t!("Channel Password"), "This channel is password protected:", &mut pw, &mut keep, false) {
            app.send(C2S::SwitchChannel { channel: ch, password: Some(pw.clone()) });
        }
        if keep {
            app.dlg.channel_password = Some((ch, pw));
        }
    }
    // Away.
    if let Some(mut m) = app.dlg.away.take() {
        let mut keep = true;
        if text_prompt(ctx, t!("Set Away"), "Away message (optional):", &mut m, &mut keep, false) {
            app.send(C2S::UpdateSelf(SelfUpdate { away: Some(Some(m.clone())), ..Default::default() }));
        }
        if keep {
            app.dlg.away = Some(m);
        }
    }
    // Talk power request.
    if let Some(mut m) = app.dlg.talk_request.take() {
        let mut keep = true;
        if text_prompt(ctx, t!("Request Talk Power"), "Message to the channel moderators:", &mut m, &mut keep, false) {
            app.send(C2S::UpdateSelf(SelfUpdate { talk_request: Some(Some(m.clone())), ..Default::default() }));
        }
        if keep {
            app.dlg.talk_request = Some(m);
        }
    }
    // Nickname.
    if let Some(mut n) = app.dlg.nickname.take() {
        let mut keep = true;
        if text_prompt(ctx, t!("Change Nickname"), "New nickname:", &mut n, &mut keep, false) && !n.trim().is_empty() {
            app.send(C2S::UpdateSelf(SelfUpdate { nickname: Some(n.trim().to_string()), ..Default::default() }));
        }
        if keep {
            app.dlg.nickname = Some(n);
        }
    }
    // Description.
    if let Some(mut p) = app.dlg.description.take() {
        let mut keep = true;
        if text_prompt(ctx, t!("Edit Description"), "Description:", &mut p.text, &mut keep, false) {
            app.send(C2S::EditClientDescription { target: p.target, description: p.text.clone() });
        }
        if keep {
            app.dlg.description = Some(p);
        }
    }
    // Poke.
    if let Some(mut p) = app.dlg.poke.take() {
        let mut keep = true;
        let name = app.sess.as_ref().map(|s| s.client_name(p.target)).unwrap_or_default();
        if text_prompt(ctx, t!("Poke Client"), &tf!("Message to poke {name} with:"; name = name), &mut p.text, &mut keep, false) {
            app.send(C2S::Poke { target: p.target, message: p.text.clone() });
        }
        if keep {
            app.dlg.poke = Some(p);
        }
    }
    // Kick.
    if let Some(mut p) = app.dlg.kick.take() {
        let mut keep = true;
        let name = app.sess.as_ref().map(|s| s.client_name(p.target)).unwrap_or_default();
        let title = if p.flag { t!("Kick from Server") } else { t!("Kick from Channel") };
        if text_prompt(ctx, title, &tf!("Reason for kicking {name}:"; name = name), &mut p.text, &mut keep, false) {
            app.send(C2S::Kick { target: p.target, from_server: p.flag, reason: p.text.clone() });
        }
        if keep {
            app.dlg.kick = Some(p);
        }
    }
    // Ban client.
    if let Some(mut p) = app.dlg.ban_client.take() {
        let mut open = true;
        let mut close = false;
        let name = app.sess.as_ref().map(|s| s.client_name(p.target)).unwrap_or_default();
        let (hw_ok, web) = app.sess.as_ref().map(|s| (s.supports("1.16.0"), s.clients.get(&p.target).map(|c| c.platform == "Web").unwrap_or(false))).unwrap_or((false, false));
        let mut what = app.dlg.ban_what;
        window(t!("Ban Client")).open(&mut open).show_fill(ctx, |ui| {
            ui.label(RichText::new(tf!("Ban {name}"; name = name)).strong());
            ui.label(t!("Ban by (choose any):"));
            ui.checkbox(&mut what[0], t!("Unique ID (this identity)"));
            ui.checkbox(&mut what[1], t!("IP address (their current address)"));
            ui.add_enabled_ui(hw_ok && !web, |ui| {
                ui.checkbox(&mut what[2], t!("Hardware (this PC's network adapters and Windows machine ID)")).on_disabled_hover_text(if web { t!("The web page has no hardware to ban") } else { t!("Needs Voxa Server 1.16.0") });
            });
            if what[2] {
                ui.label(RichText::new(t!("Stops new identities from the same PC. Voxa only sends this server scrambled tokens, never the MAC addresses themselves.")).small().weak());
            }
            egui::Grid::new("banc").num_columns(2).show(ui, |ui| {
                form_row(ui, t!("Reason:"), |ui| {
                    ui.text_edit_singleline(&mut p.text);
                });
                form_row(ui, t!("Duration:"), |ui| {
                    ui.add(egui::DragValue::new(&mut p.number).suffix(" min"));
                    ui.label(RichText::new(t!("(0 = permanent)")).weak());
                });
            });
            let (ok, cancel) = ok_cancel(ui, "Ban");
            if ok && !what.iter().any(|w| *w) {
                app.dlg.error = Some(t!("Choose at least one thing to ban.").into());
            } else if ok {
                let duration_secs = Some(p.number * 60);
                if hw_ok {
                    app.send(C2S::BanWith { target: p.target, uid: what[0], ip: what[1], hardware: what[2] && !web, duration_secs, reason: p.text.clone() });
                } else {
                    app.send(C2S::Ban { target: BanTarget::Client(p.target), duration_secs, reason: p.text.clone() });
                }
                close = true;
            }
            if cancel {
                close = true;
            }
        });
        app.dlg.ban_what = what;
        if open && !close {
            app.dlg.ban_client = Some(p);
        }
    }
    // Delete channel.
    if let Some((id, mut force)) = app.dlg.delete_channel.take() {
        let mut open = true;
        let mut close = false;
        let name = app.sess.as_ref().and_then(|s| s.channels.get(&id)).map(|c| c.name.clone()).unwrap_or_default();
        let occupied = app.sess.as_ref().map(|s| s.clients.values().any(|c| c.channel == id)).unwrap_or(false);
        window(t!("Delete Channel")).open(&mut open).show_fill(ctx, |ui| {
            ui.label(tf!("Really delete channel \"{name}\" and all its sub-channels, files and chat history?"; name = name));
            if occupied {
                ui.checkbox(&mut force, t!("The channel is not empty - move clients out and delete anyway"));
            }
            let (ok, cancel) = ok_cancel(ui, "Delete");
            if ok {
                app.send(C2S::DeleteChannel { id, force });
                close = true;
            }
            if cancel {
                close = true;
            }
        });
        if open && !close {
            app.dlg.delete_channel = Some((id, force));
        }
    }
    // Clone channel.
    if let Some((id, mut name, mut children)) = app.dlg.clone_channel.take() {
        let mut open = true;
        let mut close = false;
        let (src, has_kids) = app
            .sess
            .as_ref()
            .map(|s| (s.channels.get(&id).map(|c| c.name.clone()).unwrap_or_default(), s.channels.values().any(|c| c.parent == Some(id))))
            .unwrap_or_default();
        window(t!("Clone Channel")).open(&mut open).show_fill(ctx, |ui| {
            ui.label(tf!("Makes a copy of \"{src}\" with all its settings, password and channel groups (e.g. channel admins), right below the original."; src = src));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(t!("New name:"));
                let r = ui.add(egui::TextEdit::singleline(&mut name).desired_width(240.0));
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !name.trim().is_empty() {
                    app.send(C2S::CloneChannel { source: id, name: name.trim().to_string(), with_children: children });
                    close = true;
                }
            });
            if has_kids {
                ui.checkbox(&mut children, t!("Also clone all sub-channels"));
            }
            ui.label(RichText::new(t!("Chat history and files are not copied.")).small().weak());
            let (ok, cancel) = ok_cancel(ui, "📋 Clone");
            if ok && !name.trim().is_empty() {
                app.send(C2S::CloneChannel { source: id, name: name.trim().to_string(), with_children: children });
                close = true;
            }
            if cancel {
                close = true;
            }
        });
        if open && !close {
            app.dlg.clone_channel = Some((id, name, children));
        }
    }
    crate::avatar_editor::show(app, ctx);
    // Direct messages that arrived while you were offline.
    if let Some(list) = app.dlg.offline.take() {
        let mut open = true;
        let mut close = false;
        let mut opened: Option<(String, String)> = None;
        let total: usize = list.iter().map(|x| x.count).sum();
        egui::Window::new(t!("📬 Messages while you were away"))
            .id(egui::Id::unique("offline_messages"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show_centered(ctx, |ui| {
            ui.set_min_width(ui.available_width().min(380.0));
            ui.label(RichText::new(tf!("You got {total} direct message{} while you were offline:", if total == 1 || voxa_proto::i18n::current() != "en" { "" } else { "s" }; total = total)).strong());
            ui.add_space(4.0);
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                for x in &list {
                    ui.horizontal(|ui| {
                        crate::ui::avatar_small(ui, 30.0, &x.name, &x.uid);
                        ui.vertical(|ui| {
                            ui.label(RichText::new(format!("{} · {} message{}", x.name, x.count, if x.count == 1 { "" } else { "s" })).strong());
                            ui.label(RichText::new(crate::share_picker::ellipsize(&x.last.replace('\n', " "), 70)).small().weak());
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button(t!("💬 Open")).clicked() {
                                opened = Some((x.uid.clone(), x.name.clone()));
                            }
                        });
                    });
                    ui.separator();
                }
            });
            close = ui.button(t!("Close")).clicked();
        });
        let keep = open && !close && opened.is_none();
        if let Some((uid, name)) = opened {
            crate::ui::apply(app, crate::ui::Action::OpenDm(uid, name));
        }
        if keep {
            app.dlg.offline = Some(list);
        }
    }
    // A web admin page asking to be signed in with an identity of this Voxa.
    if let Some((w, mut identity)) = app.dlg.web_login.take() {
        let mut open = true;
        let (mut go, mut cancel) = (false, false);
        let known: Vec<String> = app.settings.known_servers.iter().filter(|(_, fp)| !w.fingerprint.is_empty() && fp.eq_ignore_ascii_case(&w.fingerprint)).map(|(a, _)| a.clone()).collect();
        egui::Window::new(t!("Sign in to the web admin page?"))
            .id(egui::Id::unique("voxa_web_login"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show_centered(ctx, |ui| {
                ui.set_max_width(ui.available_width().min(420.0));
                ui.label(t!("A web page wants to sign in with your Voxa identity:"));
                ui.label(RichText::new(&w.origin).strong().monospace().size(15.0));
                if !w.server_name.is_empty() {
                    ui.label(tf!("Server: {}", w.server_name));
                }
                if known.is_empty() {
                    ui.label(RichText::new(t!("Voxa has not connected to this server before.")).color(Color32::from_rgb(0xE0, 0x9B, 0x30)));
                } else {
                    ui.label(RichText::new(tf!("✔ The server you connect to as {}", known.join(", "))).color(crate::ui::GREEN));
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(t!("Identity:"));
                    let label = app.settings.identities.get(identity).map(|i| i.name.clone()).unwrap_or_default();
                    egui::ComboBox::from_id_salt("web_login_identity").selected_text(label).show_ui(ui, |ui| {
                        for (i, id) in app.settings.identities.iter().enumerate() {
                            ui.selectable_value(&mut identity, i, &id.name);
                        }
                    });
                });
                ui.label(RichText::new(t!("Only continue if you opened this page yourself. It gets the rights this identity has on that server. Your identity key stays in Voxa: only a proof for this address is sent.")).small().weak());
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    go = ui.add(egui::Button::new(RichText::new(t!("Sign in")).color(Color32::WHITE)).fill(crate::ui::accent())).clicked();
                    cancel = ui.button(t!("Cancel")).clicked();
                });
            });
        if go {
            match app.settings.identities.get(identity).and_then(|i| i.keypair()).and_then(|kp| w.hand_back_url(&kp)) {
                Some(url) => crate::markdown::open_link(&url),
                None => app.dlg.error = Some(t!("This identity could not sign in.").into()),
            }
        } else if open && !cancel {
            app.dlg.web_login = Some((w, identity));
        }
    }
    // Received pokes.
    if !app.dlg.pokes.is_empty() {
        let (from, msg) = app.dlg.pokes[0].clone();
        let mut open = true;
        let mut ok = false;
        window(t!("You were poked")).id(egui::Id::unique("poked")).open(&mut open).show_fill(ctx, |ui| {
            ui.label(RichText::new(tf!("{from} poked you:"; from = from)).strong());
            ui.label(&msg);
            ok = ui.button(t!("OK")).clicked();
        });
        if !open || ok {
            app.dlg.pokes.remove(0);
        }
    }
    // Fingerprint mismatch.
    if let Some((req, expected, got)) = app.dlg.fingerprint.take() {
        let mut open = true;
        let mut close = false;
        window(t!("Server identity changed!")).open(&mut open).show_fill(ctx, |ui| {
            ui.label(RichText::new(t!("⚠ The identity of this server has changed.")).color(Color32::from_rgb(0xE0, 0x9B, 0x30)).strong());
            ui.label(t!("This can happen after a server reinstall, but it could also mean someone is intercepting your connection."));
            ui.label(tf!("Server: {}", req.address));
            ui.label(tf!("Known fingerprint: {expected}"; expected = expected));
            ui.label(tf!("New fingerprint:   {got}"; got = got));
            ui.horizontal(|ui| {
                if ui.button(t!("Trust new identity and connect")).clicked() {
                    // A different server at the same address must not get the old device tokens.
                    let prefix = format!("{}|", req.address);
                    app.settings.account_tokens.retain(|key, _| !key.starts_with(&prefix));
                    app.settings.known_servers.insert(req.address.clone(), got.clone());
                    app.settings.save();
                    app.actions.push(Action::Connect(req.clone()));
                    close = true;
                }
                if ui.button(t!("Cancel")).clicked() {
                    close = true;
                }
            });
        });
        if open && !close {
            app.dlg.fingerprint = Some((req, expected, got));
        }
    }
    // voxa:// link: any web page can open one, so connecting needs a click.
    if let Some(link) = app.dlg.link_prompt.take() {
        let mut open = true;
        let mut go = false;
        let mut cancel = false;
        let address = crate::config::normalize_address(&link);
        let known = app.settings.known_servers.contains_key(&address);
        egui::Window::new(t!("Join server?"))
            .id(egui::Id::unique("voxa_link_prompt"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show_centered(ctx, |ui| {
            ui.set_max_width(ui.available_width().min(380.0));
            ui.label(t!("A link wants to connect you to this server:"));
            ui.label(RichText::new(&address).strong().monospace());
            if !known {
                ui.label(RichText::new(t!("You have not connected to this server before.")).color(Color32::from_rgb(0xE0, 0x9B, 0x30)));
            }
            if let Some(s) = &app.sess {
                ui.label(tf!("You will be disconnected from {}.", s.req.address));
            }
            ui.label(RichText::new(t!("Only continue if you trust where this link came from. The server will see your nickname and IP address.")).weak());
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                go = ui.button(t!("Connect")).clicked();
                cancel = ui.button(t!("Cancel")).clicked();
            });
        });
        if go {
            app.connect_link(&link);
        } else if open && !cancel {
            app.dlg.link_prompt = Some(link);
        }
    }
    // Connection info.
    if app.dlg.conn_info {
        let mut open = true;
        if let Some(s) = &app.sess {
            let v = &app.voice_shared;
            window(t!("Connection Info")).open(&mut open).show_fill(ctx, |ui| {
                egui::Grid::new("ci").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
                    form_row(ui, t!("Server:"), |ui| {
                        ui.label(s.req.address.as_str());
                    });
                    form_row(ui, t!("Resolved address:"), |ui| {
                        ui.label(s.server_addr.map(|a| a.to_string()).unwrap_or_default());
                    });
                    form_row(ui, t!("Control ping:"), |ui| {
                        ui.label(format!("{} ms", s.tcp_ping));
                    });
                    form_row(ui, t!("Voice ping:"), |ui| {
                        ui.label(format!("{} ms", v.ping_ms.load(Ordering::Relaxed)));
                    });
                    form_row(ui, t!("Voice packets sent:"), |ui| {
                        ui.label(v.packets_out.load(Ordering::Relaxed).to_string());
                    });
                    form_row(ui, t!("Voice packets received:"), |ui| {
                        ui.label(v.packets_in.load(Ordering::Relaxed).to_string());
                    });
                    form_row(ui, t!("Voice packets lost:"), |ui| {
                        ui.label(v.packets_lost.load(Ordering::Relaxed).to_string());
                    });
                    form_row(ui, t!("Voice bitrate:"), |ui| {
                        ui.label(format!("{} kbit/s (Opus)", v.bitrate.load(Ordering::Relaxed) / 1000));
                    });
                    form_row(ui, t!("Encryption:"), |ui| {
                        ui.label(t!("Noise XX (X25519, ChaCha20-Poly1305) / per-session voice keys"));
                    });
                    form_row(ui, t!("Connected for:"), |ui| {
                        ui.label(crate::ui::fmt_duration(s.connected_at.elapsed().as_secs()));
                    });
                });
            });
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
        app.dlg.conn_info = open && app.sess.is_some();
    }
    // About.
    let mut show_notes = false;
    if app.dlg.about {
        let mut open = true;
        window(t!("About Voxa")).open(&mut open).show_fill(ctx, |ui| {
            ui.heading(tf!("Voxa {}", APP_VERSION));
            ui.label(t!("Non-commercial voice chat, text chat and screen sharing."));
            ui.label(t!("No license keys, no accounts, no registration."));
            ui.add_space(6.0);
            ui.label(t!("• Encrypted voice (Opus over ChaCha20-Poly1305)"));
            ui.label(t!("• Channel and server chat stored encrypted on the server"));
            ui.label(t!("• Screen / application sharing relayed by the server"));
            ui.add_space(6.0);
            ui.label(RichText::new("Voxa Non-Commercial License 1.0").weak());
            // Opened by Voxa itself, like links in chat: eframe is built without its own
            // link opener, so egui's hyperlinks would do nothing.
            for (label, url) in SOURCE_LINKS {
                if ui.link(label).on_hover_text(url).clicked() {
                    crate::markdown::open_link(url);
                }
            }
            if let Some(gpu) = crate::gpu::adapter_info() {
                ui.label(RichText::new(tf!("Graphics: {gpu}"; gpu = gpu)).weak());
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button(t!("⬆ Check for updates")).clicked() {
                    app.dlg.update = true;
                    app.updater.check();
                }
                if ui.button(t!("🎉 What's new")).clicked() {
                    show_notes = true;
                }
            });
        });
        app.dlg.about = open;
    }
    if show_notes {
        app.show_whats_new();
    }
    if let Some(wn) = &app.whats_new {
        if !crate::updater::whats_new_window(ctx, wn, "Voxa", |ui, t| crate::markdown::render(ui, t, 14.0, "whats_new")) {
            app.whats_new = None;
        }
    }
    // Updates.
    if app.dlg.update {
        let mut open = true;
        window(t!("Voxa Updates")).open(&mut open).show_fill(ctx, |ui| {
            ui.set_min_width(ui.available_width().min(380.0));
            crate::updater::ui(&mut app.updater, ui, "Voxa");
        });
        app.dlg.update = open;
    }
    // Errors.
    if let Some(e) = app.dlg.error.take() {
        let mut open = true;
        let mut ok = false;
        window(t!("Voxa")).id(egui::Id::unique("errorbox")).open(&mut open).show_fill(ctx, |ui| {
            ui.label(&e);
            ok = ui.button(t!("OK")).clicked();
        });
        if open && !ok {
            app.dlg.error = Some(e);
        }
    }
}

/// Under a device choice: which device a default means right now (looked up once per choice).
fn device_now(ui: &mut Ui, cache: &mut HashMap<(bool, Option<String>), Option<String>>, input: bool, setting: &Option<String>) {
    let is_default = setting.is_none() || setting.as_deref() == Some(crate::audio::WINDOWS_DEFAULT);
    let now = cache.entry((input, setting.clone())).or_insert_with(|| crate::audio::resolved_device_name(input, setting)).clone();
    if is_default {
        form_row(ui, "", |ui| {
            ui.label(RichText::new(tf!("Now: {}", now.unwrap_or_else(|| "no device found".into()))).small().weak());
        });
    }
}

/// The language list: the system's language first, then each language with its flag and own name.
fn language_picker(ui: &mut Ui, choice: &mut Option<String>) {
    let sys_code = crate::i18n::chosen(None);
    let sys_lang = voxa_proto::i18n::lang(&sys_code).unwrap_or(&voxa_proto::i18n::LANGS[0]);
    let sys_name = if sys_lang.rtl { crate::i18n::shape(sys_lang.name) } else { sys_lang.name.to_string() };
    let sys_label = format!("{} ({sys_name})", t!("System language"));
    let (sel_code, sel_text) = match choice.as_deref().and_then(voxa_proto::i18n::lang) {
        Some(l) => (l.code, if l.rtl { crate::i18n::shape(l.name) } else { l.name.to_string() }),
        None => (sys_lang.code, sys_label.clone()),
    };
    let r = egui::ComboBox::from_id_salt("language")
        .selected_text((crate::i18n::flag_atom(sel_code), sel_text))
        .height(420.0)
        .show_ui(ui, |ui| {
            ui.selectable_value(choice, None, (crate::i18n::flag_atom(sys_lang.code), sys_label));
            for l in voxa_proto::i18n::LANGS {
                let name = if l.rtl { crate::i18n::shape(l.name) } else { l.name.to_string() };
                ui.selectable_value(choice, Some(l.code.to_string()), (crate::i18n::flag_atom(l.code), name))
                    .on_hover_text(l.english);
            }
        });
    // Screenshot hook: keep the language dropdown open when requested.
    if std::env::var_os("VOXA_DEBUG_LANG_OPEN").is_some() {
        let pid = r.response.id.with("popup");
        if !egui::Popup::is_id_open(ui.ctx(), pid) {
            egui::Popup::open_id(ui.ctx(), pid);
        }
    }
}
/// Options ▸ Application: General / Themes.
fn app_tabs(ui: &mut Ui, tab: &mut u8) {
    ui.horizontal(|ui| {
        for (i, t) in [t!("General"), t!("Themes"), t!("Transfers & games")].iter().enumerate() {
            if ui.selectable_label(*tab == i as u8, *t).clicked() {
                *tab = i as u8;
            }
        }
    });
    ui.add_space(6.0);
}

fn transfer_options(ui: &mut Ui, l: &mut voxa_proto::transfers::TransferLimits) {
    ui.label(RichText::new(t!("File transfers")).strong());
    for (label, rate) in [(t!("Upload speed"), &mut l.upload_kib), (t!("Download speed"), &mut l.download_kib)] {
        ui.horizontal_wrapped(|ui| {
            let mut enabled = *rate != 0;
            if ui.checkbox(&mut enabled, label).changed() {
                *rate = if enabled { 1024 } else { 0 };
            }
            if enabled {
                ui.add(egui::DragValue::new(rate).range(1..=1_000_000).suffix(" KiB/s"));
            } else {
                ui.weak(t!("Unlimited"));
            }
        });
    }
    for (label, slots) in [(t!("Concurrent uploads"), &mut l.uploads), (t!("Concurrent downloads"), &mut l.downloads)] {
        ui.horizontal_wrapped(|ui| {
            ui.label(label);
            ui.add(egui::DragValue::new(slots).range(0..=1024));
            if *slots == 0 {
                ui.weak(t!("Unlimited"));
            }
        });
    }
}

fn camera_options(ui: &mut Ui, s: &mut CameraSettings) {
    ui.horizontal_wrapped(|ui| {
        ui.label(t!("Camera rotation"));
        for (turns, label) in ["0°", "90°", "180°", "270°"].iter().enumerate() {
            ui.selectable_value(&mut s.rotation, turns as u8, *label);
        }
    });
    if let Some((_, paths)) = crate::files::take(|k| *k == crate::files::PickKind::CameraBackdrop) {
        if let Some(p) = paths.into_iter().next() {
            s.background = CameraBackground::Picture(p);
        }
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(t!("Camera background"));
        ui.selectable_value(&mut s.background, CameraBackground::Off, t!("Off"));
        ui.selectable_value(&mut s.background, CameraBackground::Blur, t!("Blur"));
        ui.selectable_value(&mut s.background, CameraBackground::Studio, t!("Solid"));
        if ui.selectable_label(matches!(s.background, CameraBackground::Picture(_)), "Choose picture…").clicked() {
            if let Some(p) =
                crate::files::pick(crate::files::PickKind::CameraBackdrop, "Camera background", &["png", "jpg", "jpeg", "webp"], false, false)
                    .and_then(|v| v.into_iter().next())
            {
                s.background = CameraBackground::Picture(p);
            }
        }
    });
    if s.background != CameraBackground::Off {
        ui.weak("When starting the camera, step out of frame for three seconds to capture the empty background. Keep the camera still.");
    }
    ui.weak("Camera changes apply the next time you start sharing or recording.");
}

fn set_icon_picture(d: &mut ServerDlg, p: &std::path::Path) {
    let result = crate::camera::load_picture(p).and_then(|img| {
        let img = img.to_rgba8();
        let side = img.width().min(img.height());
        crate::avatars::encode(&img, [(img.width() - side) / 2, (img.height() - side) / 2, side, side])
            .ok_or_else(|| "Could not encode the server icon".to_string())
    });
    match result {
        Ok(b) => {
            d.icon_change = Some(Some(b));
            d.icon_error = Some("Icon ready. Press OK to save.".into());
        }
        Err(e) => d.icon_error = Some(e),
    }
}

fn game_options(ui: &mut Ui, d: &mut OptionsDlg) {
    ui.separator();
    ui.checkbox(&mut d.game_detection, t!("Game activity")).on_hover_text("Show the game I’m playing to other people on this server.");
    if !d.game_detection {
        return;
    }
    #[cfg(target_os = "android")]
    if ui.button("Grant Android Usage access…").clicked() {
        crate::mobile::usage_settings();
    }
    if ui.button("Refresh application list").clicked() {
        #[cfg(target_os = "android")]
        {
            d.game_apps = crate::mobile::game_choices();
        }
        #[cfg(not(target_os = "android"))]
        {
            d.game_apps = capture_apps();
        }
    }
    egui::ComboBox::from_id_salt("add-game").selected_text(t!("Add a game")).show_ui(ui, |ui| {
        if d.game_apps.is_empty() {
            ui.weak("Refresh the list to choose an application.");
        }
        for (exe, _) in &d.game_apps {
            if ui.button(exe).clicked() {
                d.games.entry(exe.to_lowercase()).or_insert_with(|| exe.trim_end_matches(".exe").to_owned());
                ui.close();
            }
        }
    });
    #[cfg(windows)]
    if ui.button("Choose game executable…").clicked() {
        if let Some(path) = rfd::FileDialog::new().add_filter("Game", &["exe"]).pick_file() {
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                d.games.insert(name.to_lowercase(), name.trim_end_matches(".exe").to_owned());
            }
        }
    }
    let mut remove = None;
    for (exe, name) in &mut d.games {
        ui.horizontal_wrapped(|ui| {
            ui.label(exe);
            ui.add(egui::TextEdit::singleline(name).char_limit(60));
            if ui.button("✖").clicked() {
                remove = Some(exe.clone());
            }
        });
    }
    if let Some(k) = remove {
        d.games.remove(&k);
    }
}

/// Options ▸ Themes ▸ Your picture: any picture of yours behind see-through panels.
fn background_picker(ui: &mut Ui, d: &mut OptionsDlg) {
    use crate::config::ThemeKind;
    // Android: the picture chosen in Voxa's file browser.
    if let Some((_, files)) = crate::files::take(|k| *k == crate::files::PickKind::Background) {
        use_background(d, files.first());
    }
    ui.label(RichText::new(t!("Your picture")).strong());
    ui.label(RichText::new(t!("Any picture of yours behind see-through panels. It is copied into Voxa's folder and stays on this device.")).small().weak());
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        theme_tile(ui, &mut d.theme, ThemeKind::OwnPicture, d.background.as_deref());
        ui.vertical(|ui| {
            if ui.button(t!("🖼 Choose picture…")).clicked() {
                if let Some(files) = crate::files::pick(crate::files::PickKind::Background, "Background picture", crate::chat_images::IMAGE_EXTENSIONS, false, false) {
                    use_background(d, files.first());
                }
            }
            if d.background.is_some() && ui.button(t!("Remove picture")).clicked() {
                d.background = None;
            }
            ui.add(egui::Slider::new(&mut d.background_dim, 0.0..=0.8).text("Darken").custom_formatter(|v, _| format!("{:.0}%", v * 100.0)))
                .on_hover_text(t!("Darkens the picture so text stays easy to read"));
            if let Some(e) = &d.background_error {
                ui.label(RichText::new(e).small().color(Color32::from_rgb(0xED, 0x42, 0x45)));
            }
        });
    });
}

/// Takes a chosen picture for the "Your picture" theme (and picks the theme).
fn use_background(d: &mut OptionsDlg, file: Option<&std::path::PathBuf>) {
    let Some(file) = file else { return };
    match import_background(file) {
        Ok(path) => {
            d.background = Some(path);
            d.background_error = None;
            d.theme = crate::config::ThemeKind::OwnPicture;
        }
        Err(e) => d.background_error = Some(e),
    }
}

/// Copies a picture into Voxa's folder (so it still shows if the original moves), after
/// checking it is a picture of a sensible size. Returns the copy's path.
fn import_background(src: &std::path::Path) -> Result<String, String> {
    let len = std::fs::metadata(src).map_err(|e| e.to_string())?.len();
    if len > crate::ui::BACKGROUND_MAX_BYTES {
        return Err(t!("That picture is larger than 40 MB.").into());
    }
    let (w, h) = image::image_dimensions(src).map_err(|_| "That file is not a picture Voxa can show.".to_string())?;
    if w < 16 || h < 16 || w > 16_000 || h > 16_000 {
        return Err(t!("That picture is too small or too large.").into());
    }
    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .filter(|e| crate::chat_images::IMAGE_EXTENSIONS.contains(&e.as_str()))
        .unwrap_or_else(|| "png".into());
    let dir = crate::config::config_dir().join("backgrounds");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let dest = dir.join(format!("background-{stamp}.{ext}"));
    std::fs::copy(src, &dest).map_err(|e| e.to_string())?;
    Ok(dest.to_string_lossy().into_owned())
}

/// Deletes the copies of pictures that are no longer the background.
fn forget_old_backgrounds(keep: Option<&str>) {
    let dir = crate::config::config_dir().join("backgrounds");
    let Ok(entries) = std::fs::read_dir(&dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if keep != Some(p.to_string_lossy().as_ref()) && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("background-")) {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// A clickable miniature of a theme: rail, sidebar and chat with a message bubble, the
/// accent colour and the theme's name.
fn theme_tile(ui: &mut Ui, current: &mut crate::config::ThemeKind, kind: crate::config::ThemeKind, picture: Option<&str>) {
    use egui::{pos2, vec2, Rect};
    let p = crate::ui::palette(kind);
    let (rect, resp) = ui.allocate_exact_size(vec2(112.0, 86.0), egui::Sense::click());
    let painter = ui.painter_at(rect);
    let pic = Rect::from_min_size(rect.min, vec2(rect.width(), 62.0));
    let base = if p.gradient.is_some() { Color32::BLACK } else { p.main };
    painter.rect_filled(pic, 6, base);
    if let Some(tex) = picture.and_then(|path| crate::ui::background_texture(ui.ctx(), path)) {
        crate::ui::paint_picture(&painter, pic.shrink(1.0), &tex, 0.2);
    } else if let Some(g) = p.gradient {
        crate::ui::paint_gradient(&painter, pic.shrink(1.0), g);
    }
    let rail = Rect::from_min_max(pic.min, pos2(pic.min.x + 14.0, pic.max.y));
    let side = Rect::from_min_max(pos2(rail.max.x, pic.min.y), pos2(pic.min.x + 44.0, pic.max.y));
    let chat = Rect::from_min_max(pos2(side.max.x, pic.min.y), pic.max);
    painter.rect_filled(rail, egui::CornerRadius { nw: 6, sw: 6, ne: 0, se: 0 }, p.rail);
    painter.rect_filled(side, 0, p.side);
    painter.rect_filled(chat, egui::CornerRadius { nw: 0, sw: 0, ne: 6, se: 6 }, p.main);
    painter.circle_filled(pos2(rail.center().x, pic.min.y + 10.0), 4.0, p.accent);
    for i in 0..3 {
        let y = pic.min.y + 10.0 + i as f32 * 9.0;
        painter.rect_filled(Rect::from_min_size(pos2(side.min.x + 4.0, y - 2.0), vec2(22.0 - i as f32 * 4.0, 4.0)), 2, p.dim.gamma_multiply(0.7));
    }
    painter.rect_filled(Rect::from_min_size(pos2(chat.min.x + 6.0, chat.min.y + 8.0), vec2(40.0, 14.0)), 4, p.card);
    painter.rect_filled(Rect::from_min_size(pos2(chat.min.x + 9.0, chat.min.y + 13.0), vec2(30.0, 4.0)), 2, p.text);
    painter.rect_filled(Rect::from_min_size(pos2(chat.max.x - 30.0, chat.max.y - 16.0), vec2(24.0, 10.0)), 4, p.accent);
    let on = *current == kind;
    let stroke = if on {
        egui::Stroke::new(2.5, ui.visuals().selection.bg_fill)
    } else if resp.hovered() {
        egui::Stroke::new(1.5, ui.visuals().widgets.hovered.fg_stroke.color)
    } else {
        egui::Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color)
    };
    painter.rect_stroke(pic, 6, stroke, egui::StrokeKind::Inside);
    let label = format!("{}{}", if on { "✔ " } else { "" }, kind.name());
    painter.text(pos2(rect.center().x, pic.max.y + 12.0), egui::Align2::CENTER_CENTER, label, egui::FontId::proportional(13.0), ui.visuals().text_color());
    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        *current = kind;
    }
}

/// Record a short test with the capture settings shown (not yet applied) and play it
/// back. Nothing is transmitted while recording.
fn mic_test_ui(ui: &mut Ui, d: &mut OptionsDlg, shared: &crate::audio::VoiceShared) {
    use std::sync::atomic::Ordering;
    let OptionsDlg { mic_test: t, mic_test_error: err, audio, .. } = d;
    t.poll();
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            if t.recording() {
                if ui.button(format!("⏹ Stop recording ({:.1} s)", t.seconds())).clicked() {
                    t.stop();
                }
                let frac = ((t.level_db() + 70.0) / 70.0).clamp(0.0, 1.0);
                ui.add(egui::ProgressBar::new(frac).desired_width(140.0).text(format!("{:.0} dB", t.level_db())));
                ui.ctx().request_repaint();
            } else {
                let label = if t.has_clip() { t!("⏺ Record again") } else { t!("⏺ Record a test") };
                if ui.button(label).on_hover_text(tf!("Records up to {} seconds so you can hear how you sound", crate::audio::MIC_TEST_SECONDS as u32)).clicked() {
                    *err = t.start(audio).err();
                }
                if t.has_clip() {
                    if t.playing() {
                        if ui.button(format!("⏹ Stop ({:.1} / {:.1} s)", t.played(), t.seconds())).clicked() {
                            t.stop_playing();
                        }
                        ui.ctx().request_repaint();
                    } else if ui.button(format!("▶ Play back ({:.1} s)", t.seconds())).clicked() {
                        *err = t.play(audio).err();
                    }
                }
            }
        });
        if let Some(e) = err.as_ref() {
            ui.label(RichText::new(e).small().color(Color32::from_rgb(0xED, 0x42, 0x45)));
        } else if t.recording() {
            ui.label(RichText::new(t!("Recording... you are not transmitting meanwhile.")).small().weak());
        }
    });
    shared.testing.store(t.recording(), Ordering::Relaxed);
}
