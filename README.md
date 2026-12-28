# Voxa (client)

Voxa is free, source-available voice chat with persistent encrypted text chat, video calls,
screen sharing and channel calendars. It is written in Rust for **Windows and Android**
and has a TeamSpeak-6-style interface. There are no license keys, registrations or
fees. Servers can optionally ask for a per-server account (username, password and an
authenticator app) on top of your identity.

This repository is the **client** (Windows and Android). The server lives at
[dylan0760/voxa-server](https://github.com/dylan0760/voxa-server).

Voxa is an independent clean-room implementation. It contains no TeamSpeak code or
assets and does not use the TeamSpeak protocol.

## Download
Get `Voxa-<version>-x64.msi` from the
[latest release](https://github.com/dylan0760/voxa-client/releases/latest) and run it.
The MSI is not code-signed. If Windows SmartScreen warns you, choose
**More info → Run anyway**.

**Android** (8.0 or newer): get `Voxa-<version>.apk` from the same release, open it on
the phone and allow installing it (Android asks once). See [Android](#android).

Servers running Voxa Server 1.10.0 or newer normally require the newest Voxa. If a
server needs a newer version, Voxa tells you and opens the update window.

## Features

### What's new in 1.43
* **[Polls](#polls):** ask the people in a channel something with 📊 next to the message
  box, and watch the votes come in. You can invite people who are not in the channel, or
  not even online: they vote from their Inbox.
* **[Inbox](#inbox):** a new button at the bottom left keeps the messages you have not
  read yet, also those sent while you were away, and your invitations to events and
  polls. It replaces the windows that used to pop up when you connected.
* **GIFs in private messages:** send GIFs and pictures in a direct message like in a
  channel, also to someone who is offline. They get them when they come online.
* **Unread messages are remembered** when you close Voxa, and a chat only counts as read
  once you can see it (not while Voxa is minimized or in the tray).

Install **Voxa Server 1.33.0 or newer** for polls and for GIFs to people who are offline.
Update your apps before updating a server that requires the latest client.

### What's new in 1.42
* **[Event invitations](#event-invitations):** pick people when arranging a channel
  or server event, including people who are offline. They'll get a pop-up message in
  Voxa when they come online. Open the event to reply.
* **Safer sign-in:** Voxa Server 1.32 keeps an active connection when someone else
  presents the same identity. On an **Optional** server, registering is still your
  choice. Once you register, a device you haven't remembered must sign in first.
* **Security update:** upgraded `serde_json` to 1.0.157 to address RUSTSEC-2026-0649,
  RUSTSEC-2026-0650 and RUSTSEC-2026-0659.

Install **Voxa Server 1.32.0 or newer** for invitations and server-side sign-in
protection. Update your apps before updating a server that requires the latest client.

### What's new in 1.41
* **Android: keep Voxa running in the background.** Turn on **Options ▸ Application ▸
  Keep Voxa running in the background** and you stay connected, and can keep talking and
  listening, while another app is on screen or the screen is off. It is off by default.
  * Android shows a **Voxa notification** the whole time you are connected this way. It
    says which channel and server you are in, a tap opens Voxa, and **Disconnect**
    leaves the server without opening it.
  * It runs only while you are connected. It ends when you disconnect, turn the setting
    off or swipe Voxa away from the recent apps.
  * Nobody sees video while Voxa is off screen, so none is received or sent: your
    camera turns off, and other people's cameras and screen shares come back when you
    return. Sharing your own screen keeps working (that is always done from another
    app), and with this setting your microphone keeps working while you do.
  * It uses more battery, and if the phone loses its network Voxa disconnects, as it
    does on screen.
* **Padlock on the voice card:** in a channel, a small 🔒 follows **Voice Connected**.
  Voice is always encrypted in Voxa (see [Security](#security)); point at the padlock
  for the details.
* **Fixed:** the **Original Voxa client source** and **Original Voxa server source**
  links under **About** did nothing. They open in your browser now.
* **Fixed on Android:**
  * Swiping Voxa away from the recent apps while it shared your screen left it hanging.
    It now closes properly, and opens again afterwards.
  * Voxa slowly used more memory the longer it stayed open.
  * **Options ▸ Application** showed the Windows-only tray and start-with-Windows
    settings.
  * The screen sharing notification is in your language, and its status bar icon is
    Voxa's sound bars instead of a white square.
  * Changing the phone's language while Voxa runs no longer makes Android rebuild (and
    hang) it.
* **Security:** updated the Noise handshake and Curve25519 crates (`snow` 0.10.3 and
  `curve25519-dalek` 5.1.0, addressing RUSTSEC-2026-0626 and RUSTSEC-2026-0620).

### What's new in 1.40
* **Private media** (Server 1.31+): open a one-to-one DM and choose **Private screen
  share** or **Private camera**. Only the invited person can accept and
  watch (in Voxa on Windows or Android; the web admin page has no live media), and
  neither person has to change voice channels. These live pictures do not
  redirect your channel microphone. Close the preview to end the private share.
* **Video messages:** in a DM choose **Record video message**. Record up to 15 seconds
  of camera and microphone, stop, then **Send** or **Discard**. The recipient plays
  the clip in Voxa on Windows or Android, including after offline delivery. The web
  admin page only shows that a video message arrived.
  Clips are limited to 8 MiB, encrypted on the server and retained for up to 30 days
  (less if chat retention is shorter).
* **Block DMs:** right-click a person or open their DM, then choose **Block DMs**.
  Unblock in the same place. The server remembers this by identity and checks
  offline DMs, private attachments and live invitations too. It does not hide
  their messages in shared channels or group chats.
* **Game activity is off by default.** Enable it in **Options ▸ Application ▸
  Transfers & games** to show what you're playing beside your name in the channel
  list, in **👥 People** and in the Messages window (1.40.1). While it is on, Voxa
  checks the running programs every five seconds, so a game you start or quit shows
  up within a few seconds; installed games are looked up again every two minutes.
  * **Windows** recognises games installed with Steam, Epic Games, GOG Galaxy,
    Ubisoft Connect, EA, Battle.net, Riot, the Xbox app, Amazon Games and itch.io
    (it reads their libraries for the game's name), games Windows' Game Bar knows,
    and Minecraft: Java Edition. Only programs with a window on screen count, and
    the game in front wins when several are open.
  * For anything else, pick a running application or browse for its executable,
    then edit the name to show. Registered programs count even without a window.
  * **Android** needs **Usage access** and recognises apps that Android lists as
    games, or a package you select.
  * Only the game's name is sent, never your list of programs, paths or window titles.
* **Appearance:** choose **12 hour (AM/PM)** or **24 hour** under **Options ▸
  Application**. Dialogs and menus rise into place when opened. On Server 1.31+
  an administrator can choose a server picture under **Edit Virtual Server**;
  its icon replaces the initials in the server rail. **Use initials** removes it.

### Layout
* **TeamSpeak 6 style:**
  * Server rail on the far left. Drag your saved servers to put them in any order. The
    [Inbox](#inbox) is near its bottom (1.43.0).
  * Channel tree with avatars and speaking rings.
  * "Voice Connected" card and your user panel (mute microphone, mute speakers,
    settings). In a channel the card shows a padlock (1.41.0): voice is always
    encrypted.
  * Chat in the main area.
  * Info panel on the right.
* **Themes:** pick one under **Options ▸ Application ▸ Themes**, where every theme is
  shown as a small preview of the window (the list scrolls; the window can be resized).
  * **Solid:** Dark, Light, 🌸 Sakura (cherry blossom), 🍼 Layette (baby blue),
    🍷 Crimson, 🌌 Midnight (purple), 🍵 Celadon (jade green), 🟡 Mustard (#FFDB58),
    Slate (soft charcoal) and Obsidian (near black).
  * **Two-tone:** one colour blends into another behind see-through panels, in the spirit
    of Discord's gradient themes. Light: Citrus, Candyfloss, Spearmint, Lo-fi and Dune.
    Dark: Raincloud, Afterglow, Blood Moon, Nightshade, Twilight, Synthwave,
    Pink Lemonade, Aurora, Woodland and 🌴 Vice City (1.31.0: a Miami sunset, orange into
    magenta with hot pink).
  * **Your picture** (1.32.0): any picture of yours behind see-through panels, like a
    wallpaper. **Options ▸ Application ▸ Themes ▸ Choose picture…** (PNG, JPEG, GIF, WebP
    or BMP, up to 40 MB). Voxa keeps a copy in its own folder, so it still shows if the
    original moves, and **Darken** keeps text easy to read. The picture stays on your
    device.
  * Older Voxa versions still read your settings: they use Dark or Light instead of a
    theme they don't know.
* **Avatars** (Voxa Server 1.15.0+): click your name ▸ **Change Avatar…**.
  * Keep your initials and pick their **colour**, or use **your own picture**.
  * Or pick one of 60 **icons** (headphones, speakers, microphones, controllers, tools,
    gear, robots, animals and more), drawn in colour on the colour you choose. Handy for
    giving bots and tools their own picture.
  * Pictures are cropped like on Steam: drag the square to move it, drag a corner or
    scroll to resize it, with live round previews at every size Voxa uses.
  * The avatar belongs to the identity, so every server shows it. Another PC using the
    same identity picks it up automatically.
  * Moderators (*Edit client descriptions*) can remove an offensive picture; it can't be
    used on that server again.
* **Windows:** dialogs can be moved and resized.
* **Fits any width** (1.31.0): on a narrow window or a big UI scale the side columns get
  narrower so the chat keeps room, the info panel steps aside when there is no space,
  and nothing overlaps: the voice card's buttons move to a row of their own, long
  channel and server names are shortened with "…" (hover for the whole name), and long
  values such as the server fingerprint wrap.
* **Frame rate limit:** set it under **Options ▸ Application** (60 fps by default) to
  save GPU on fast monitors.

### Languages (1.38.0)
* Voxa speaks **41 languages**: English, Chinese (Simplified and Traditional), Hindi,
  Spanish, French, Arabic, Bengali, Portuguese (Brazil and Portugal), Russian, Urdu,
  Indonesian, German, Japanese, Turkish, Korean, Vietnamese, Italian, Thai, Persian,
  Polish, Dutch, Swedish, Norwegian, Danish, Finnish, Czech, Slovak, Hungarian, Romanian,
  Greek, Ukrainian, Bulgarian, Croatian, Serbian, Slovenian, Lithuanian, Latvian,
  Estonian and Catalan.
* It starts in your system's language. Change it in **Options ▸ Application ▸ 🌐
  Language**: each language appears with a small flag icon and its own name (1.38.1).
  The same on Android.
* Translated: everything you see every day (the main window, menus, chat, voice,
  connecting, Options, accounts, GIFs, the calendar) and the server's usual messages.
  Some rarely used admin windows are still English.
* Chinese, Japanese, Korean, Hindi, Bengali, Thai, Vietnamese and Arabic letters come
  from the fonts Windows (or Android) already has, loaded on demand as soon as a script
  appears (so every language name in the list and chat in other scripts renders properly
  without loading unused fonts at startup).
* Arabic, Persian and Urdu: letters are joined and each line reads right to left
  (shaped cleanly via HarfBuzz, 1.38.1), while the window layout stays left-to-right.
* Names, messages and anything people type are never translated.

### Voice
* **Codecs**, chosen per channel:

  | Codec | Sound | Bitrate |
  |---|---|---|
  | **Opus Voice** | Mono, tuned for speech | 8–96 kbit/s |
  | **Opus Music** | Stereo, full band (Voxa Server 1.10.0+) | 32–192 kbit/s |
  | **Lossless** | 16-bit 48 kHz stereo, bit exact, compressed like FLAC (Voxa Server 1.11.0+) | about 0.8–1.5 Mbit/s per listener |

* **Transmission:** voice activation, push-to-talk (any key or mouse button) or
  continuous.
* **Capture from** (**Options ▸ Capture**):
  * your **microphone**;
  * **system sound**: everything your PC plays except Voxa itself, so nobody hears the
    voice chat echoed;
  * **one application**, for example your music player.

  To play music to a channel, use Opus Music or Lossless with Continuous Transmission.
* **Microphone test:** **Options ▸ Capture ▸ Record a test** records up to 15 seconds
  and plays it back. It works without a server, and nothing is transmitted meanwhile.
* **Muted warning:** talking while your microphone is muted plays a warning sound and
  shows a red notice, like TeamSpeak. Turn it off under **Options ▸ Playback**.
* **Devices** (**Options ▸ Capture / Playback**): by default Voxa uses Windows' **default
  communication devices**, like other voice apps; "Now:" shows which device that is. Pick
  **Default device (Windows)** or a specific device instead if you like. Voxa asks Windows
  not to turn other sounds down while it uses a communication device.
* **SteelSeries Sonar:** Sonar makes *Sonar - Chat* the communication device, so Voxa plays
  through Sonar's **Chat** channel and Sonar's Chat slider sets Voxa's volume separately
  from the game. Options ▸ Playback shows whether that is the case, with a **Use Sonar
  Chat and Sonar Microphone** button when it isn't.
* **Volume:** per-user volume, local mute and notification sounds.
* **Audio ducking (1.39.0):** right-click the person playing music in the channel tree
  or People list and check **Audio ducking**. While you speak into your transmitting
  microphone or another unmarked person speaks, that user's voice and screen-share
  audio fade to **20% of their usual volume**. For example, a user set to 50% plays at
  10% during speech, then fades back to 50%. Short pauses between words don't reset it.
  * Choose the percentage in **Options ▸ Playback ▸ Volume while ducked** (0–100%).
    You can mark several music users; they won't trigger ducking for each other.
    The choices are saved on your device by identity for this server.
* **Saves upload bandwidth:** when nobody else in your channel can hear you (you're alone,
  or the others are on the web page or have muted their speakers), Voxa sends no voice
  at all. Your speaking ring still lights up, and sending starts the moment someone who
  can listen joins.
* **Join / leave sounds:** a rising pair of notes when someone joins your channel, a
  falling pair when someone leaves (turn sounds off under **Options ▸ Playback**).
* **Auto away** (Voxa Server 1.16.0+): after 10 minutes without keyboard, mouse or
  talking you are set *Away (idle)*, and back online as soon as you return. The server
  admin chooses the time (up to 30 minutes, or off); turn it off for yourself under
  **Options ▸ Application**.

### On the server, in no channel (Voxa Server 1.17.0+)
* **Like Discord:** you can be connected to a server without being in a channel. You
  show up as online, use the server chat and direct messages, and double-click a channel
  to join it.
  * Turn off **Options ▸ Application ▸ Join a channel when connecting** to always connect
    this way (a bookmark's default channel is still joined).
  * **🚪 Leave the channel** and stay on the server: the 🚪 button on the "Voice
    Connected" card at the bottom left, your channel's right-click menu, its info panel,
    or the menu under your name.
  * Outside a channel nothing is transmitted, and there is no channel chat, files or
    screen sharing.
* **People:** everyone who is online is listed under **👥 People** with where they are
  ("in Lobby" or "on the server") and their status. The channel tree only shows people in
  channels, so a busy server doesn't push the channels out of view.

### Status
Click your name at the bottom left to set your status. Voxa remembers it for next time.

| Status | Others see | What it does |
|---|---|---|
| 🟢 **Online** | Online (the default) | |
| 🌙 **Away** | Away, with an optional message | Also set automatically when you are idle (auto away) |
| ⛔ **Do not disturb** | A ⛔ next to your name | No notification sounds, and pokes are only logged |
| 👻 **Invisible** | Offline, while you are not in a channel | You can still chat and get direct messages. Joining a channel makes you visible there |

* Invisible needs Voxa Server 1.17.0; Away works on every server.
* Server administrators (*Edit virtual server*) still see invisible people, so they can
  moderate.

### Chat
* **Persistent encrypted history:** channel chat is stored encrypted on the server, so
  the history follows you to any PC (like Discord). Direct messages and group chats are
  also supported.
* **The 🖧 Server tab** shows what happens on the server: who connects and leaves, where
  you are, the welcome message. Nobody can write there (Voxa Server 1.19.0 refuses it):
  chat in a channel, or with direct and group messages.
  * On Voxa Server 1.20.0+ the events are only for people with the **See server events**
    permission (Server Admins by default). Everyone else sees the server's **welcome
    message** there instead.
* **Rich text** (Discord-style Markdown):
  * `**bold**`, `*italic*`, `__underline__`, `~~strikethrough~~` and `` `inline code` ``;
  * `> quotes`, `# headings`, and `- bullet` or `1. numbered` lists;
  * clickable links, including `[text](https://…)`;
  * ```` ```lang ```` **code blocks** with syntax highlighting and a Copy button.

  Shift+Enter starts a new line and Enter sends.
* **Emotes:** full-colour emoji.
  * Use the 😀 picker (search, categories, recently used).
  * Or type `:shortcode:`, e.g. `:fire:` `:+1:` `:joy:`. Suggestions appear as you type,
    and Tab inserts the first one.
  * Emoji-only messages are shown jumbo-sized.
* **Images** (Voxa Server 1.5.0+): send pictures with the 🖼 button, **Ctrl+V**
  (screenshots, copied pictures) or by dragging files in from Explorer.
  * Images are stored encrypted with the chat history.
  * Click one to view it full size and save it.
  * Up to 10 MB each; bigger photos are scaled down automatically.
* **GIFs** (1.35.0): animated GIFs play in the chat (and in the full-size view), on
  every server.
  * **The GIF button** next to 🙂 opens a picker, like WhatsApp's:
    * **🔍 Search** (Voxa Server 1.27.0+ with GIF search set up by its admin): trending
      GIFs, or type to search. Click one to post it. The server does the searching and
      posts the GIF, so your searches and address never reach the GIF service.
    * **📚 Server** (Voxa Server 1.28.0+, Voxa 1.36.0): the server's own GIF library,
      with categories you can click and a search box. Click a GIF to post it. People with
      **Manage server GIFs** (admins by default) also get **⬆ Add GIFs…** (many files
      at once, with an optional category), **📚 Add to server GIFs** on any GIF in the
      chat (click it to open the full-size view) and, on right-click, **🗑 Remove from
      the server**. Admins can also drop `.gif` files straight into the server's `gifs`
      folder (see the server's README).
    * **🌐 GIPHY** (1.36.1) opens giphy.com to find GIFs. **Import from a link:** paste
      a GIF's link into the box on the ⭐ Favourites tab (everyone) or the 📚 Server tab
      (people with *Manage server GIFs*, with an optional name people search for) and
      press Add. It works with GIPHY pages (`giphy.com/gifs/…`, `/stickers/…`), GIPHY's
      own GIF addresses (`media.giphy.com/media/…/giphy.gif`), Tenor and KLIPY pages and
      any `.gif` address. Your device downloads the GIF (up to 10 MB).
    * 1.37.0 (Voxa Server 1.29.0+): a GIF added to the server from a link keeps the
      **tags** of its page (for GIPHY, also when you paste its `media.giphy.com`
      address), so people find it by them. With no name typed, it gets its title on the
      page (e.g. "Will Smith Mib").
    * **⭐ Favourites:** click any GIF in the chat ▸ **⭐ Add to GIF favourites**, or
      right-click one in the picker. Kept on this device, for every server.
    * **🕘 Recent:** the GIFs you sent lately.
  * **Pasting GIFs:** **Ctrl+V** a GIF file copied in Explorer, or a GIF copied from a
    web page ("Copy image"). Voxa sends the moving GIF, not the still picture the
    clipboard also holds.
  * **GIF links:** a message that is only a GIF link (a `.gif` address, or a GIPHY,
    Tenor or KLIPY page) posts the GIF itself. Your device downloads it and posts it like
    a picture, so it keeps working if the site removes it, and nobody else's device
    contacts the site.
  * All of this works the same in direct messages and group chats. Someone who is offline
    gets the GIF when they come online (1.43.0, Voxa Server 1.33.0+).
  * At most 10 MB per GIF. Long GIFs show their first 400 frames.
* **Video links: YouTube, TikTok and X / Twitter** (1.35.0 for TikTok and X) get a
  preview card. Press ▶ to play the video inside Voxa, on the stage above the chat.
  * TikTok and X posts play in those sites' own embed players (TikTok's preview no
    longer includes a picture, so its card is a short bar with the @name). Short links
    (vm.tiktok.com) work too.
  * On Android, ▶ opens the TikTok, X or YouTube app (or the browser).
  * The player uses the Microsoft Edge WebView2 runtime that comes with Windows 10/11,
    via Microsoft's small redistributable `WebView2Loader.dll`.
  * Previews contact YouTube, TikTok or X from your device, like opening the link would.
    Turn them off under **Options ▸ Application ▸ Chat**.
* **Pinned messages** (Voxa Server 1.8.0+): pin messages with 📌 (hover or right-click).
  A **📌 Pinned** bar at the top of the chat lists them. Needs the **Pin messages**
  permission.
* **Messages window** (like Steam's friends and chat window): a window of its own that
  you can move to another screen.
  * **Left:** a search box, your **chats** (direct and group, with unread counts), **➕ New
    group chat**, then everyone on the server: **online** (with their status and channel)
    and **offline** (with when they were last seen). Click someone to chat; right-click
    for **Send message**, **Invite to group chat** and **New group chat with them**.
  * **Right:** the selected chat with its own message box, emoji, images (button, Ctrl+V
    or drag and drop) and 🗑.
  * Open it from the tray (**People on this server**), with **⧉ Open in its own window**
    in the 👥 People panel, **💬 Messages** above the chat, or by clicking or
    double-clicking someone.
  * **New messages, like Windows does it:** when the window is closed or minimized, it
    waits **minimized in the taskbar, flashing**, and a sound plays; it never jumps in
    front of your game. When the window is open on screen, the message just appears (no
    sound). Nothing pops up or plays while you're *Do not disturb*. Works while Voxa sits
    in the tray too.
  * Closing the window or a chat keeps everything; it all comes back next time.
  * Prefer tabs in the main window? Turn off **Options ▸ Application ▸ Open direct
    messages in their own window**.
* **Group chats** (Voxa Server 1.19.0+), like Steam's: chat with several people at once.
  * **➕ New group chat** in the Messages window: give it a name (or leave it empty for the
    names of the people), tick the people (online or offline) and start it.
  * In the chat's header: the people in it, **➕ Add people**, **✏ Rename**, **🚪 Leave**
    and 🗑 (deletes your copy of the history from this PC).
  * Any member can add people, rename it or leave; up to 50 people per group chat.
  * Like direct messages, the history is kept only on the members' PCs (encrypted). The
    server only keeps a message for members who are offline, until they connect.
  * Pictures can be sent too; only the chat's members can open them.
* **Direct messages** are kept **only on your PC**, never on the server, encrypted for
  your Windows account.
  * Delete single messages or a whole conversation (🗑 in its header). That removes your
    copy only; the other person keeps theirs.
  * Closing a conversation keeps its history; open it again from the People list.
* **👥 People** (top right, Voxa Server 1.13.0+): everyone who has been on the server.
  * Online people first, with their channel; then offline people with when they were
    last seen. 💬 marks people you have a saved conversation with.
  * Click anywhere on someone's row to message them (1.33.1: the whole row, not just
    the name, and it lights up under the mouse).
* **Offline messages** (Voxa Server 1.13.0+): message someone who is offline and the
  server delivers it when they come online.
  * The server keeps it encrypted until then and deletes it after delivery.
  * Undelivered messages are dropped after 30 days, and at most 100 can wait per person.
  * **Pictures and GIFs** can be left as well (1.43.0, Voxa Server 1.33.0+). The server's
    room for them is limited; if it is full, Voxa tells you.
  * When you come online, they wait in your [Inbox](#inbox).
* **Edit your messages** (Voxa Server 1.15.0+, *Edit own chat messages*): hover one of
  your channel or server chat messages ▸ ✏, right-click ▸ **Edit Message**, or press
  **Up** in an empty message box.
  * Enter saves, Esc cancels. Everyone sees the change at once, marked **(edited)**.
  * You can only edit your own messages, never images.
* **Moderation:**
  * Hover a message for 📋 Copy and 🗑 Delete, or right-click it. Deleted messages
    disappear for everyone and from the stored history.
  * You can always delete your own messages. Deleting other people's needs *Delete
    anyone's chat messages*.
  * *Clear entire chat history* adds a 🗑 button in the chat header that wipes a whole
    channel or server chat.

### Inbox
What is waiting for you on this server, like Discord's (1.43.0). Its button is at the
bottom left, and a red number on it counts what you have not dealt with yet.
* **Messages:** direct messages and group chats with something unread, also what was sent
  while you were away, with who wrote and their latest messages. Click one to open the
  chat; ✔ marks it as read, **✔ Mark all as read** all of them.
* **Invites:** invitations to [events](#event-invitations) and [polls](#polls). You can
  vote in a poll right there. **Dismiss** removes an invitation without answering it.
* **New invitations, and messages from while you were away,** are announced next to the
  button for 10 seconds (on phones at the top), with a sound and a flashing taskbar
  button. No window covers what you are doing any more. While you are on *Do not disturb*
  only the number changes.
* Unread messages are still there after you restart Voxa. How many there are is kept on
  your device only, encrypted like your direct messages.

### Polls
For the chat of a channel (Voxa 1.43+, Server 1.33+), on Windows and Android:
* **Start one:** 📊 next to the message box (on phones ➕ ▸ **Start a poll**). Write a
  question and 2 to 10 answers, and choose:
  * whether people can pick **several answers**;
  * whether it is **anonymous**. Otherwise everyone who can see the poll can also see who
    voted for what (**👥 Who voted**). The poll says which it is before anyone votes;
  * how long it **runs**: from an hour to two weeks (a day unless you change it), or until
    someone ends it.
* **Vote:** click an answer. With several answers, tick them and press **Vote**. You can
  change or remove your vote while the poll runs. The results are there from the start and
  change as people vote.
* **Invite people:** pick up to 32 at a time, online or offline, when you start a poll or
  later with **👤 Invite people**. They find it in their [Inbox](#inbox) and vote there
  without joining the channel. They only get this one poll, nothing else from the channel.
  Only the person who started a poll can invite. The invitation shows for people who may
  see the channel and vote in polls there.
* **End it early:** the person who started it, or a moderator (*Delete anyone's chat
  messages*). Deleting the message deletes the poll. A poll can't be edited.
* **Permissions**, per channel: *Vote in polls* and *Create polls*. Normal members have
  both by default; Guests can see polls but not vote.
* **Good to know:**
  * Each **identity** has one vote. Someone who uses several identities can vote with each
    of them, so don't settle anything serious with a poll everyone can join.
  * Nobody can look up the votes of an anonymous poll in Voxa, not even administrators.
    The server does have to remember which identity chose what (encrypted), so you still
    trust whoever runs it.

### Video calls (Voxa Server 1.21.0+)
* **Your camera in your channel**, like Discord: 📷 in the voice card or above the chat
  turns it on or off. Everyone in the channel sees it; leaving the channel turns it off.
* **Group video like Teams:** as soon as a camera is on, everyone in the call gets a tile
  above the chat: cameras first, the others with their initials, a green frame around
  whoever talks. Click a tile to show it large, click again for everyone. Calls with
  more than 25 people show the first 25 and how many more are there. Drag the edge to
  make the video bigger or smaller.
* **Options ▸ Video:** which camera, picture size (360p, 480p or 720p), frame rate and
  image quality. Phones send upright (portrait) pictures.
  * If the picture is upside down, select **180°** under **Camera rotation**.
    The 90° and 270° options also correct sideways cameras. The orientation affects
    both your preview and what other people receive.
  * Choose **Off** (default), **Blur**, **Solid** or your own background picture.
    With an effect on, leave the camera facing an empty room for the first three
    seconds, then step back in. Voxa compares frames against that reference
    locally; keep the camera still and restart capture to recalibrate after moving
    it. Lighting changes can affect the mask. No cloud service is used.
* **Calls with a group chat or someone you message:** 📞 in the chat's header starts a
  call. Voxa makes a private, password-protected temporary channel for it and posts a
  **Join call** card in the chat; only the people in that chat get the password. The
  channel disappears when everyone has left. Calls need the permission to create
  temporary channels (normal members have it).
* **Call someone from the People list** (1.31.0): 📞 next to anyone online in 👥 People
  (or right-click them, also in the Messages window) opens your conversation with them
  and starts a call the same way. It is a voice call; turn your camera on if you like.
* **Encrypted:** voice and video are encrypted between every member and the server (see
  [Security](#security)). 🔒 in the corner of the video says so.
* Needs the *Share screen / applications and camera* permission in the channel.

### Channel calendar (Voxa Server 1.21.0+)
* **📅 Calendar** next to the channel's chat tab: what is arranged in this channel,
  e.g. a game on Monday at 8 pm for 8 players.
* **Several calendars per channel** (tabs), e.g. *Raids* and *Tournaments*.
* **Upcoming** lists what is coming, day by day; **Month** shows a month grid
  (double-click a day to arrange something on it).
* **An event** has a title, day and time (your local time), length, details and
  optionally a maximum number of people. Open it to answer **Going**, **Maybe** or
  **Can't** and to see who answered. When it is full, nobody else can say they are going.
* **Reminders:** 10 minutes before an event you are going to, Voxa reminds you with a
  sound. New events are announced in the channel chat.
* **Who may do what** is up to the server's permissions, per channel:
  * *See the channel calendar* (everyone by default);
  * *Answer calendar invitations* (normal members by default);
  * *Create and edit calendar events* and *Create, rename and delete calendars* (the
    channel's admins by default).
* Only the people in the channel see its calendar, so a password channel's calendar stays
  inside it.

### Server calendar (Voxa Server 1.23.0+, Voxa 1.31.0)
* **📆 Server calendar** next to the Server tab, and 📆 in the voice card at the bottom
  left (1.32.0): one calendar for the whole server, independent of the channel calendars,
  there whatever channel you are in, or when you are in none. It works like a channel's calendar: several
  calendars (tabs), Upcoming and Month, answers, limits and reminders.
* **Where to meet:** an event can name a channel, e.g. *Game night, Friday 8 pm in
  Racing*. Events show 📍 and the channel; **➡ Join** in the event takes you there.
* **Who may do what** is set by the same four calendar permissions, taken from your
  server groups (and personal permissions) rather than a channel: by default everyone
  sees it, normal members answer, and Server Admins arrange events. Give *Create and edit
  calendar events* to a server group to let its members arrange game nights.

### Event invitations
On Windows and Android (Voxa 1.42+, Server 1.32+), open **Calendar** or **Server
calendar**:

1. Choose **New event** or edit an event, then select **Invite people**. Search by
   name, tick up to 32 people from the server's online and offline lists, and choose
   **Done**. Invitations go out only when you choose **Save & invite**.
2. To invite more people later, open the saved event and choose **Invite people →
   Send**. You need permission to see and organise events there and to send private
   messages. Voxa reports how many invitations were sent or skipped. A DM block in
   either direction also blocks invitations.
3. The invitation arrives in their **[Inbox](#inbox) ▸ Invites** (1.43.0; Voxa 1.42 opens
   a window), immediately or after they next connect and sign in. **Open event** shows the
   current details and the usual **Going / Maybe / Can't** choices. A channel event may
   ask you to **Join** first. Normal channel passwords, permissions and attendance limits
   still apply.

An invitation stays there until you open the event or choose **Dismiss**, which clears
it without responding. Opening an invitation doesn't reserve a place. The server keeps
pending invitations encrypted for up to 30 days, and skips cancelled or finished events.
The web admin page shows a notice; use the app to reply.

### Screen sharing
* **What you can share:** a whole screen or a single application, up to **60 fps**.
  Streams are relayed through the server, never peer-to-peer.
* **Capture:** screens use the Windows desktop duplication API, straight from the
  graphics card. If that is unavailable, for example during a UAC prompt or over Remote
  Desktop, Voxa falls back to GDI automatically.
* **The picker:** it has **Applications** and **Screens** tabs with live previews.
  Double-click one to go live.
* **Opens automatically:** when someone in your channel starts sharing, it opens above
  the chat.
  * With several streams there is a **tab per person**, plus **Side by side**.
  * Only the stream you look at is received, so hidden ones use no bandwidth and play
    no sound.
  * Close a stream with ✖ and it stays closed until it ends.
  * Turn automatic opening off in **Options ▸ Video**.
* **Sound** (Voxa Server 1.6.0+, Windows 10 2004+):
  * A shared screen sends everything your PC plays except Voxa.
  * A shared application sends only its own sound.
  * Viewers get a mute button and a volume slider per stream.
* **Your own stream** shows on the stage as a preview of what viewers see, with a
  **🔒 Encrypted** badge (like video calls, screen sharing picture and sound are
  encrypted in transit).
  Closing your own preview now stops transmission. Closing another person's
  channel stream unsubscribes only you.
* **Full screen:** 🖵 or double-click a stream to fill the whole monitor; Esc leaves.

### Channels
* **Drag & drop:** drag channels to reorder them.
  * Drop on the top or bottom edge of a channel to place it above or below.
  * Drop on the middle to make it a sub-channel.
  * Drag users onto a channel to move them.
* **Separators** (Voxa Server 1.12.0+): **Create Channel ▸ Kind: Separator**, like
  TeamSpeak's spacers.
  * A heading on the left, centre or right, or a line (`────`, `════`, `- - -`, …).
  * Nobody can join them.
  * They use TeamSpeak's tags (`[cspacer]Games`, `[*spacer]─`).
* **Clone Channel:** right-click a channel to copy it with its settings, password,
  channel groups and, if you like, its sub-channels.
* **Join power:** channels can require a minimum group *join power* (TeamSpeak style).
  Channels you can't enter show ⛔.
* **Hidden channels** (Voxa Server 1.25.1+, Voxa 1.33.1): **Edit Channel → Hidden
  from** lists the server groups. Tick the groups that should not see the channel: for
  them the channel, its sub-channels, the people in it, its chat, pictures, files and
  calendar don't exist (asking for it by number gets "Channel not found"; fully from
  Voxa Server 1.26.1). Administrators always see every channel, and the default channel
  can't be hidden. Groups also have a new **See channels**
  permission: without it, a group only sees the channel it is in. Every group has it
  after the update, so nothing changes until you change it.

### Files
* **File browser** per channel:
  * Select: click, Ctrl+click, Shift+click, Select all, Ctrl+A.
  * Delete many items at once (Delete key).
  * **Upload Folder…** uploads whole folders with sub-folders. You can also drag files
    and folders in from Explorer.
  * Download several files, or whole folders, into a folder.
* **Transfers:**
  * They show progress, with **Cancel** and **Retry**.
  * By default three uploads and three downloads can run at once. In **Options ▸
    Application ▸ Transfers & games**, choose separate upload/download speeds
    (KiB/s) and simultaneous transfer counts. Leave a speed unchecked for
    **Unlimited**. Zero slots means no configured limit; up to eight uploads and
    64 downloads can run per native connection. Files in the same direction share
    one rate. Voice, chat and live media do not use these file-transfer budgets.
  * Stalled transfers are detected, and the file connection reconnects by itself.
* **Limits:** admins set the max file size and per-channel storage under **Edit Virtual
  Server ▸ File transfers**. Server 1.31 also supports aggregate upload/download
  rates and slots across all clients. A personal setting cannot override a server cap.

### Administration
* **View as** (Voxa Server 1.30.0+): see the server as members of other groups see it.
  Server menu (or your own name) ▸ **👁 View as…**, tick groups such as Guest and press
  **View as these groups**. The server then really treats you as them: their
  permissions, the channels they see (hidden channels disappear), their talk and join
  power, and the default channel group. A yellow bar shows "Viewing as …" with
  **✖ Stop**; disconnecting ends it too. Nobody else notices.
  * Only for people who may manage groups, and only groups that give no more than you
    have (you cannot use it to get more permissions).
* Permissions (server and channel groups), privilege keys, bans, kick, move, poke, talk
  power and channel commander.
* **Bans** (Voxa Server 1.16.0+): ban by **unique ID**, **IP address** and / or
  **hardware**, any combination you tick.
  * A hardware ban stops new identities from the same PC (its network adapters' MAC
    addresses and the Windows machine ID; one match is enough).
  * Privacy: Voxa never sends the MAC addresses or machine ID. It sends each server
    scrambled tokens (hashes mixed with that server's verified fingerprint), which mean
    nothing to other servers and cannot be turned back into the addresses.
* **Personal permissions:** right-click a user ▸ **Permissions…** to grant individual
  permissions on top of their groups (needs *Manage groups*).
* **Remove someone from the server** (Voxa Server 1.23.0+): right-click someone offline
  in 👥 People (or the Messages window) ▸ **Remove from server…**. The server forgets
  their groups, personal permissions, channel groups, picture and waiting messages; their
  chat messages stay, and they start fresh if they come back (ban them to keep them out).
  Needs *Create, edit and delete groups*, and only works on people without permissions
  you lack.
* **Permission search** (1.30.0): type in the 🔍 box above a permission list (groups and
  personal permissions) to show only the matching permissions, e.g. `calendar` or
  `chat delete`; the words can be in any order. The Groups dialog opens on the first group.
* **Traffic statistics** in the server info panel (admins only).
* **Web admin page** (Voxa Server 1.14.0+): manage the server from a browser with the
  same layout and themes (see the server's README).
  * **Sign in with Voxa** (Voxa Server 1.15.0+): the page asks Voxa, Voxa asks you
    which identity to use, and the browser is signed in. Your key never leaves Voxa;
    the proof only works on that page's web address, so a look-alike site gets nothing.
  * Or paste an identity exported from Voxa.

### Accounts & security (Voxa Server 1.25.1+, Voxa 1.33.1)
Your identity key proves who you are. A server can add a **username and password** on
top of it, so a copied identity key alone is no longer enough there.
* **Per server:** each server has its own accounts. Your username and password on one
  server mean nothing on another.
* **The server decides** (**Edit Virtual Server → Accounts & security**):
  * **Off:** as before, the identity key alone.
  * **Optional:** anyone may join without creating an account. If you've chosen to
    create one, Voxa asks for your username, password and any MFA code on a new device.
  * **Required for staff:** everyone whose groups give more than the default server
    group (moderators, admins…) must sign in.
  * **Required for everyone.**
  * **Staff must also use an authenticator app (MFA).**
  * When registration is required, newcomers get **Guest** permissions until they
    complete setup. The server refuses a setting that would lock out the admin
    making it, so make your own account (and add MFA) first.
* **Already connected?** Server 1.32 allows one app connection and one web admin
  connection per identity. A second app or second web session is refused. To switch
  devices, disconnect the first one. A failed or cancelled login can't kick you off.
* With accounts enabled, an existing account signs in **before joining** on Server
  1.32. Waiting for a password doesn't put you online or collect your messages.
  The prompt expires after five minutes. Cancel it to end just that attempt.
* **🔐 Account & Security…** is in the server menu and in your own menu at the bottom
  left. When the server asks you to sign in, the page opens by itself as you connect.
  * **Make an account:** a username (3–32 letters, digits, `.`, `-`, `_`), a password of
    at least 10 characters.
  * **Remember this device:** it signs in by itself for 30 days (the token is encrypted
    like your identities), signing in before Voxa asks the server for anything else.
    An expired token brings back the sign-in form. Changing or resetting your password,
    or turning MFA on, invalidates remembered sign-ins.
  * **Authenticator app (MFA):** scan the QR code with Microsoft or Google
    Authenticator, Aegis, 2FAS, or Yubico Authenticator with a YubiKey, then type the
    6-digit code. You get **10 recovery codes**, shown once. Each works once, instead of
    the app or to reset your password.
  * **Forgot your password?** Use a recovery code, or ask a server administrator to reset
    it: they give you a temporary password, and after signing in with it you choose a
    new one (until then you only have Guest permissions where accounts are required).
  * Change your password, make new recovery codes or turn MFA off.
    These need a full sign-in (with the app, if you use one).
* **Administrators** (*Edit virtual server*): right-click someone (or someone offline in
  👥 People) ▸ **Reset Account Password…** makes a temporary password for their account,
  shown to you once, optionally also turning off their authenticator app (a lost phone or
  key). Their remembered devices are signed out. Not for people with permissions you lack,
  and not yourself.
* **Passkeys and tap-to-sign-in YubiKeys (FIDO2)** are planned for a later version.

### Everyday conveniences
* Identities (export/import), bookmarks, and trust-on-first-use server fingerprint
  pinning.
* **Global hotkeys** under **Options ▸ Hotkeys**. They work in the background and from
  the tray: push-to-talk, mute microphone or speakers, push-to-mute, away, channel
  commander, start or stop screen sharing, bring Voxa to the front.
  * Use any key or mouse button (with Ctrl / Alt / Shift), or a **game controller**
    button: Xbox controllers (every button, the D-pad, LT / RT), PlayStation
    controllers, flight sticks, throttles, wheels and other game controllers (buttons
    and the hat switch).
  * Each action can have **several bindings**: **+ Add** another, ✖ removes one. Any of
    them triggers the action.
* **`voxa://host:port` links:** Voxa asks before connecting, because any web page can
  open such a link.
* **System tray:** closing the window (✕) keeps Voxa running in the notification area.
  Toggle it in **Options ▸ Application ▸ System tray**. Right-click the tray icon for:
  * **People on this server**: opens the Messages window with everyone on the server you
    are connected to (like Steam's friends list), or the 👥 People list with chat tabs;
  * **Messages**: opens the Messages window on your chats;
  * mute microphone / speakers, disconnect and quit.
* **Connect on startup:** tick **Connect when Voxa starts** on a bookmark (**Bookmarks**;
  one bookmark at a time). Voxa connects to it whenever it starts, also with Windows in
  the tray. If the network or the server isn't up yet (right after signing in), it tries
  again every 10 seconds for a minute; a refusal (wrong password, ban, update needed)
  is shown at once.
* **Start with Windows:** **Options ▸ Application ▸ Start Voxa when I sign in to
  Windows** starts Voxa hidden in the system tray when you sign in (a per-user entry
  under `HKCU\…\CurrentVersion\Run`; with the tray turned off, the window opens instead).
* **What's new:** after an update the change log is shown once. Open it any time under
  **About ▸ What's new**, with a list of every older version.
* **Updates:** Voxa checks this repository's GitHub releases at startup and every 12
  hours (**Options ▸ Application ▸ Updates**). Click the green ⬆ button, or **About ▸
  Check for updates**, to install. Voxa closes, upgrades and restarts by itself.

## Android
The same Voxa as on Windows, for phones and tablets (Android 8.0 or newer; arm64, and
x86_64 for Chromebooks).
* **Laid out like Discord's app** (1.31.0): the chat fills the screen.
  * **☰ at the top left** (or swiping right) slides in the servers (🏠 Home, your
    servers, ➕, the [Inbox](#inbox), bookmarks, identities, settings) next to the channel
    list, with the voice card and your own panel at the bottom. A red dot on ☰ means
    something waits in the Inbox (1.43.0).
  * **👥 at the top right** (or swiping left) slides in the info and 👥 People.
  * Tap the dimmed chat or swipe back to close a panel. Joining a channel or opening a
    conversation closes it by itself; tapping someone in the channel list shows who they
    are.
  * **Android's back button:** closes a menu, page or the right panel first; from the
    chat it opens the channels; from there Voxa goes to the background and stays
    connected.
  * Not on a server: the Home screen (bookmarks and recent servers) with the same ☰.
  * Tablets in landscape get the Windows layout.
* **Everything else works like on Windows:** voice, chat, direct and group messages,
  pictures, files, video calls, the calendar, watching screen shares, themes, bookmarks
  and identities. Dialogs open as full-screen pages with finger-sized buttons, ticks and
  lists; Android's back button closes them (and open menus) first.
  * 1.34.0: **Identities**, **Bookmarks** and **Server/Channel Groups** fit a phone held
    upright. Their list is shown above the editor (instead of beside it), the buttons
    wrap onto a second line, and the boxes are as wide as the screen, so **Delete**,
    **Export**, **Set as default**, **Connect** and the rest are no longer cut off in
    portrait. The same happens in a narrow window on Windows.
  * 1.34.0: servers show you as being on **Android** (Voxa 1.33.1 and older reported
    every phone as Windows).
  * 1.33.1: every dialog is a page as wide as the screen that scrolls down. Forms put
    each label above its box (full width), and text wraps instead of running under the
    boxes or off the screen. Small pop-ups (signing in to the web page, the avatar
    editor) are pages too, and so is the Inbox (1.43.0).
  * 1.34.1: these pages and the side panels are solid, never see-through. With the
    two-tone themes and **Your picture** they are black (white on the light two-tone
    themes, whose text is dark), so the background no longer shows through the text.
* **Touch, like Discord** (1.30.0):
  * **tap a channel** to join it (the arrow still opens or closes it);
  * **press and hold** a message, person or channel for its menu (edit, copy text, pin,
    delete, poke, move…), where Windows uses a right-click;
  * **copy and paste:** while you type, a bar above the keyboard offers **Paste**,
    **Copy**, **Cut** and **Select all**, using Android's clipboard (so text moves between
    Voxa and other apps). **Copy text** in a message's menu copies it too. Voxa only reads
    the clipboard when you tap Paste;
  * closing the keyboard ends typing, so the bar never covers the page.
* **Push-to-talk** is a big **Hold to talk** button under the chat while you are in a
  channel (voice activation is the default).
* **Pictures, uploads and your avatar** are chosen in Voxa's own file browser. The first
  time, Voxa asks for **All files access** (Android 11+) or the storage permission.
  Downloads and saved pictures go to `Download/Voxa`.
* **In the background** (1.41.0): by default Android stops an app's microphone, and soon
  its connection, while it is not on screen. Turn on **Options ▸ Application ▸ Keep Voxa
  running in the background** to stay connected and keep talking and listening while
  another app is on screen or the screen is off.
  * While you are connected, Android shows a Voxa notification with the channel and
    server; tap it to open Voxa, or tap **Disconnect** on it.
  * Video waits while Voxa is off screen: your camera turns off, and cameras and
    screen shares of others are not received until you are back.
  * It ends when you disconnect or swipe Voxa away from the recent apps, and it uses
    more battery. Some phones also have their own battery saver that closes apps: if
    Voxa still stops, allow it to run in the background in Android's battery settings.
* **Permissions:** the microphone when Voxa starts, the camera when you first turn it on,
  and notifications on Android 13+ (the background notification needs them to show).
* **voxa:// links** from web pages open Voxa.
* **Updates:** Voxa finds new versions like on Windows (**About ▸ Check for updates**).
  **Download and install** fetches the newest APK from GitHub, checks it against GitHub's
  checksum and hands it to Android's installer, which updates Voxa in place (settings
  stay). The first time, Android asks you to allow Voxa to install apps: turn it on and go
  back. (Voxa 1.31.0 and older could not install updates themselves and opened the
  download in the browser; from 1.32.0 it works in the app.)
* **Screen sharing** (1.40+): Android asks you to approve a MediaProjection capture
  on each share. You can stop from Voxa or Android's sharing controls. Screen
  capture on Android is picture-only. To keep talking while you show another app, turn
  on **Keep Voxa running in the background** (without it Android stops the microphone
  as soon as Voxa leaves the screen).
* **Not on phones:** global hotkeys, the tray and starting with Windows.
* **Your data** (identity, settings, direct messages) is in Voxa's private app storage,
  which other apps can't read. Android backups are turned off for Voxa so your identity
  key never leaves the phone that way.

## Network
The client connects to the server on **TCP and UDP 9987** (or the port in the address).
No inbound ports are needed on the client side.

Lossless channels need about 0.8–1.5 Mbit/s per listener, sent by the server.

## Security
* **Connections:** Noise `XX_25519_ChaChaPoly_BLAKE2s` with mutual authentication.
  * Your identity key defines your unique ID.
  * The server's key is pinned on first connect, and a changed key is reported.
  * The second connection (files, screen share, images) must reach the same server.
* **Voice:** every packet is encrypted and authenticated with ChaCha20-Poly1305, under a
  fresh random 256-bit key per connection that comes over the encrypted connection,
  with replay protection. This is always on, whatever a channel's setting says; the
  padlock beside **Voice Connected** (1.41.0) is there for that reason, and is never
  absent while you are in a channel. The encryption is between you and the server,
  which relays the voice to the others in the channel.
* **Android background service** (1.41.0): other apps cannot start or reach it, Android
  never restarts it by itself, and its notification's buttons can only open Voxa or
  disconnect it.
* **Video and screen sharing** go over the second (Noise-encrypted) connection, so they
  are encrypted too. The server relays them to the people in your channel only.
* **Calls** started from a chat use a private channel with a random 20-character
  password that only that chat's members get.
* **Your identity and saved passwords** are encrypted in `settings.json` with Windows
  data protection for your user account (on Android: kept in Voxa's private app storage).
  If `settings.json` is ever damaged, Voxa keeps a copy (`settings.damaged-<time>.json`,
  next to it) before starting with defaults, so your identities can be recovered.
* **Direct messages** are stored in `%APPDATA%\Voxa\dm`, encrypted with ChaCha20-Poly1305
  under a random key that Windows data protection guards for your account. Each file is
  bound to its server, so it can't be read under another server or by another user. How
  many messages you have not read yet is kept there in the same way (1.43.0).
* **Updates** are only installed from github.com, and only if they match the SHA-256
  checksum GitHub publishes. Windows' own `msiexec` installs them.
* **Invisible means invisible** (Voxa Server 1.17.0+): the server leaves you out of
  everyone else's client list, chat history, avatars and group member lists, and keeps
  your "last seen" time from when you were last visible. Anyone who can't see you gets
  "Client not found" when they try to poke or message your session. A direct message to
  your identity is answered "kept for later" but reaches you right away.
* **Accounts** (Voxa Server 1.25.1+): passwords only travel over the encrypted
  connection, and the server stores them as Argon2 hashes. Ten wrong passwords or codes
  in a row lock the account for 15 minutes. Authenticator codes work once, and the server
  keeps remembered-device tokens only as SHA-256 hashes. See the server's README.
* **Names can't be imitated** (Voxa Server 1.26.0+): your nickname belongs to your
  identity on each server, also while you are offline. Someone else joining with it, or
  with a look-alike ("DyIan", Cyrillic letters, "Dy1an"), gets a numbered name instead,
  and renaming to it is refused. See the server's README.
* **Downloads and chat content:**
  * Folder downloads never write outside the folder you pick.
  * Hostile chat messages, images and streams are size-limited, so they cannot freeze
    or exhaust Voxa.

## Building
Requirements: Rust (rustup) and PowerShell.

```powershell
.\build.ps1        # Windows: dist\Voxa-<version>-x64.msi
.\build-apk.ps1    # Android: dist\Voxa-<version>.apk
```

The Android build needs the Rust targets `aarch64-linux-android` and
`x86_64-linux-android`, the Android NDK (`ANDROID_NDK_HOME`), the SDK with build-tools
and a platform (`ANDROID_HOME`) and Java (for `d8` and `apksigner`). Every version must be
signed with the same key (`VOXA_APK_KEYSTORE` / `VOXA_APK_KEYPASS`), or Android refuses
to update the app. The Android app is `crates/voxa-android`: it builds the client's own
code as the library an Android NativeActivity loads.

The script installs the `stable-x86_64-pc-windows-gnullvm` toolchain if needed and
downloads portable LLVM-MinGW and WiX 3.14 into `%LOCALAPPDATA%\voxa-build-tools`. It
writes the installer to `dist\`. No C compiler or Visual Studio is required.

For development: `cargo run -p voxa-client`. Set `VOXA_CONFIG_DIR` to use a separate
settings folder (for example a second test user).

Tests:
* `cargo test -p voxa-client -p voxa-proto` runs the unit tests.
* End-to-end tests run against a running server, with
  `cargo run --release -p voxa-proto --example <name> -- 127.0.0.1:9987 <server data dir>`:
  * `smoke`, `image_test`, `pin_test` and `security_test`;
  * `feature_test` (codecs and the version requirement);
  * `spacer_test` (separators);
  * `group_test`, `video_test` and `calendar_test` (group chats, video, calendar);
  * `poll_test` (polls and their invitations; Voxa Server 1.33.0+);
  * `gif_test` (GIF search with a stand-in for the GIF service, and a GIF to someone who is
    offline; the settings it needs in `server.toml` are at the top of the file);
  * `names_test` (unique names and the platform shown for a person; Voxa Server 1.26.0+);
  * `game_presence_test` (what someone is playing reaches the others, also people who
    connect later; Voxa Server 1.31.0+, `--hold <seconds>` keeps the player connected);
  * `web_origin_test` (the web page only accepts sign-ins for its own address; Voxa
    Server 1.26.0+, web page on, its address as a third argument);
  * `stream_rate` (frame rate of a screen share).
* Give each end-to-end test a server with a **fresh data folder**: the tests claim its
  one-time admin privilege key, and names stay reserved between runs. `feature_test`
  needs `require_latest_client = true` in `server.toml`; the others are easiest with
  `false`.

## Releasing an update
1. Bump `version` in `Cargo.toml` (for example `1.2.0`) and commit.
2. Push a matching tag: `git tag v1.2.0` then `git push origin v1.2.0`.
3. GitHub Actions builds the MSI and publishes the release. Installed clients offer the
   update automatically.

### Test builds
New work goes to the **`test` branch** first. A test build is published as a GitHub
**pre-release** named `vX.Y.Z (test)` from the `test` branch, with the MSI and the APK.
Pre-releases are not "latest", so installed copies of Voxa (Windows and Android) do not
offer them as updates; install them by hand from the release page. Once tested, merge
`test` into `main` and publish the normal release.

To point a fork's updater at another repository, build with
`$env:VOXA_UPDATE_REPO = "you/your-fork"`.

## Protocol crate
`crates/voxa-proto` (wire protocol, crypto, codecs and updater) is shared with
[voxa-server](https://github.com/dylan0760/voxa-server). Keep both copies identical.
* **Incompatible changes:** bump `PROTOCOL_VERSION`.
* **New message types:** append them at the end, and only send them to peers whose
  version supports them.

## License
The [Voxa Non-Commercial License 1.0](LICENSE) permits free non-commercial use and forks. Credit and link the original [client](https://github.com/dylan0760/voxa-client) and [server](https://github.com/dylan0760/voxa-server), identify changes and keep the same terms. Monetizing Voxa or a fork is not permitted. Earlier releases keep their original licenses; dependencies retain their own licenses.
