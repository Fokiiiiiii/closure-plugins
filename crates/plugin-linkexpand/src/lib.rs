//! Answers a link to a message of the server, or to a post on X, with a preview of it.
//!
//! A link to a message of the same server is answered with a quote, only when its author may read that channel.
//! A link to a post on X is answered with its text and pictures, through the `FxTwitter` service.
//! A link to a Reddit or Instagram post is answered through the embed fixer the operator names for it.
//! A link written as `<https://...>` is left alone.

#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

pub mod links;
mod model;
mod opengraph;
mod pixiv;
mod provider;
mod thread;
mod x;

use std::collections::BTreeMap;
use std::sync::Arc;

use anyhow::{Result, bail};
use closure_core::action::{Action, FileUpload, MAX_FILES, MAX_UPLOAD_BYTES, Outcome, Reason};
use closure_core::error::ModuleError;
use closure_core::event::{ChannelId, Event, EventKind, MessageId, MessageInfo, RoleId};
use closure_core::module::EventContext;
use closure_core::subscription::Flow;
use closure_sdk::ui::{self, CustomId};
use closure_sdk::{
    Args, ComponentCx, CoreError, Intents, InteractionReply, ModuleBuilder, SdkModule,
    Subscription, UserError,
};
use plugin_kit::net::Http;
use plugin_kit::translator::{ApiKey, Translator};
use plugin_kit::{Quoted, quote_embed};
use serde::Deserialize;
use serde_json::json;
use twilight_model::channel::message::component::ButtonStyle;
use twilight_model::channel::message::embed::{EmbedField, EmbedImage};
use twilight_model::channel::message::{Component, Embed};
use twilight_model::channel::{Channel, Message};
use twilight_model::guild::Permissions;
use twilight_util::permission_calculator::PermissionCalculator;

use crate::links::{MessageLink, PostLink};
use crate::model::Post;
use crate::pixiv::PixivProvider;
use crate::provider::Provider;
use crate::thread::{Labels, Thread, pieces};
use crate::x::XProvider;

pub use plugin_kit::net::{Budget, Fetcher, Get};

/// The operator's settings for this module, from the `linkexpand` section of the file.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct LinkexpandSettings {
    /// The host of the embed fixer for each site, by the site's key: `reddit` and `instagram`.
    pub proxies: BTreeMap<String, String>,
}

#[cfg(test)]
const EN: &str = include_str!("../locales/en.ftl");
#[cfg(test)]
const JA: &str = include_str!("../locales/ja.ftl");
/// The most characters of the text of one post.
const QUOTE_CHARS: usize = 1200;
/// The text that all the embeds of an answer may hold together: Discord allows 6000 characters in
/// all, with the names, titles and footers among them.
const TEXT_BUDGET: usize = 4400;
/// The most embeds in a message, Discord's limit.
const MAX_EMBEDS: usize = 10;
/// How far up a conversation is followed, and how many quotes inside quotes.
const MAX_ANCESTORS: usize = 8;
const MAX_QUOTES: usize = 5;

/// The characters of text for each of `posts`; a translation under a post takes half of them.
fn text_limit(posts: usize, shared: bool) -> usize {
    let each = (TEXT_BUDGET / posts.max(1)).clamp(120, QUOTE_CHARS);
    if shared { each / 2 } else { each }
}
const VIEW: Permissions = Permissions::VIEW_CHANNEL.union(Permissions::READ_MESSAGE_HISTORY);

/// How the posts of a thread are laid out in Discord.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Layout {
    /// One message with an embed for each post.
    #[default]
    Embeds,
    /// A message for each post, each answering the one before it.
    Chain,
}

#[allow(
    clippy::struct_excessive_bools,
    reason = "the settings, one switch each"
)]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct Config {
    message_links: bool,
    x_links: bool,
    replied_post: bool,
    quoted_post: bool,
    translate_button: bool,
    pixiv_links: bool,
    reddit_links: bool,
    instagram_links: bool,
    /// Hide the preview Discord made of the link, which the answer repeats.
    hide_original: bool,
    /// Add the post in the language of the server under it, when it is in another one.
    auto_translate: bool,
    layout: Layout,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            message_links: true,
            x_links: true,
            replied_post: true,
            quoted_post: true,
            translate_button: true,
            pixiv_links: true,
            reddit_links: true,
            instagram_links: true,
            hide_original: true,
            auto_translate: false,
            layout: Layout::Embeds,
        }
    }
}

fn avatar(user: &twilight_model::user::User) -> Option<String> {
    user.avatar
        .map(|hash| format!("https://cdn.discordapp.com/avatars/{}/{hash}.png", user.id))
}

fn quoted(message: &Message, guild: u64, place: &str) -> Quoted {
    Quoted {
        author: message
            .author
            .global_name
            .clone()
            .unwrap_or_else(|| message.author.name.clone()),
        avatar: avatar(&message.author),
        content: message.content.clone(),
        timestamp: Some(message.timestamp.as_secs()),
        image: message
            .attachments
            .iter()
            .find(|a| {
                // A picture marked as a spoiler would be shown uncovered in an embed.
                !a.filename.starts_with("SPOILER_")
                    && a.content_type
                        .as_deref()
                        .is_some_and(|k| k.starts_with("image/"))
            })
            .map(|a| a.url.clone()),
        jump: format!(
            "https://discord.com/channels/{guild}/{}/{}",
            message.channel_id, message.id
        ),
        place: format!("#{place}"),
    }
}

/// Whether a member with `roles` can read `channel` of the guild of `ctx`.
async fn can_read(
    ctx: &EventContext,
    member: closure_core::event::UserId,
    roles: &[RoleId],
    channel: &Channel,
) -> Result<bool> {
    let Outcome::Roles(all) = ctx
        .api
        .execute(Action::ListRoles {
            guild_id: ctx.guild_id,
        })
        .await?
    else {
        bail!("the roles of the server are not known");
    };
    let everyone = all
        .iter()
        .find(|role| role.id.cast() == ctx.guild_id)
        .map_or(Permissions::empty(), |role| role.permissions);
    let held: Vec<(RoleId, Permissions)> = all
        .iter()
        .filter(|role| roles.contains(&role.id))
        .map(|role| (role.id, role.permissions))
        .collect();
    let mut calculator = PermissionCalculator::new(ctx.guild_id, member, everyone, &held);
    if let Some(owner) = ctx.api.guild_owner().await? {
        calculator = calculator.owner_id(owner);
    }
    let overwrites = channel.permission_overwrites.as_deref().unwrap_or(&[]);
    Ok(calculator
        .in_channel(channel.kind, overwrites)
        .contains(VIEW))
}

/// The quote of the message `link` leads to, when the author of the link may read it.
async fn quote_of(ctx: &EventContext, source: &MessageInfo, link: &MessageLink) -> Result<Embed> {
    let channel_id = ChannelId::new(link.channel);
    let Outcome::Channel(channel) = ctx.api.execute(Action::GetChannel { channel_id }).await?
    else {
        bail!("the channel is not known");
    };
    // A thread takes its permissions from its parent, which is not looked at here.
    if channel.kind.is_thread() {
        bail!("a thread");
    }
    if !can_read(ctx, source.author.id, &source.author_roles, &channel).await? {
        bail!("the author cannot read that channel");
    }
    // What the bot posts is read by everybody who reads where it is posted: a message of a channel
    // that not everybody may read, or that is for adults only, is quoted only in that same channel.
    if channel_id != source.channel_id
        && (channel.nsfw == Some(true)
            || !can_read(ctx, closure_core::event::UserId::new(1), &[], &channel).await?)
    {
        bail!("the channel is not one everybody may read");
    }
    let target = ctx
        .api
        .get_message(
            channel_id,
            closure_core::event::MessageId::new(link.message),
        )
        .await?;
    let place = channel.name.as_deref().unwrap_or("channel");
    Ok(quote_embed(
        &quoted(&target, ctx.guild_id.get(), place),
        QUOTE_CHARS,
        &ctx.t_in(
            ctx.locale,
            "linkexpand-source",
            &closure_core::locale::Args::new(),
        ),
    ))
}

/// Whether the channel `channel_id` is for adults; one that cannot be read is not.
async fn is_adult(ctx: &EventContext, channel_id: ChannelId) -> bool {
    matches!(
        ctx.api.execute(Action::GetChannel { channel_id }).await,
        Ok(Outcome::Channel(channel)) if channel.nsfw == Some(true)
    )
}

/// `post` with the posts it answers, up to the first of the conversation, and the posts it quotes,
/// one inside the other. What cannot be had (a post that is gone, or private) ends the chain.
async fn walk(
    fetch: &dyn Get,
    provider: &dyn Provider,
    post: Post,
    replied: bool,
    quoted: bool,
) -> Thread {
    let mut thread = Thread::new(post);
    let mut seen: Vec<u64> = vec![thread.post.id];
    if replied {
        let mut next = thread.post.reply_to;
        while let Some(id) = next {
            if seen.contains(&id) || thread.ancestors.len() >= MAX_ANCESTORS {
                break;
            }
            let Ok(parent) = fetch_post(fetch, provider, &by_id(id)).await else {
                break;
            };
            seen.push(id);
            next = parent.reply_to;
            thread.ancestors.insert(0, parent);
        }
    }
    if quoted {
        let mut from = thread.post.clone();
        while thread.quotes.len() < MAX_QUOTES {
            let Some(id) = from.quote.as_deref().map(|quote| quote.id) else {
                break;
            };
            if seen.contains(&id) {
                break;
            }
            seen.push(id);
            // The post whole, so that it has its counts; what the one before it holds will do.
            let whole = match fetch_post(fetch, provider, &by_id(id)).await {
                Ok(whole) => whole,
                Err(_) => match from.quote.as_deref() {
                    Some(inside) => inside.clone(),
                    None => break,
                },
            };
            thread.quotes.push(whole.clone());
            from = whole;
        }
    }
    thread
}

async fn fetch_post(fetch: &dyn Get, provider: &dyn Provider, link: &PostLink) -> Result<Post> {
    let bytes = fetch_from(fetch, provider, &provider.api_url(link)).await?;
    let mut post = provider.parse(&bytes)?;
    if let Some(url) = provider.post_url(link) {
        post.author.profile.clone_from(&url);
        post.url = url;
    }
    if let Some(url) = provider.pages_url(link.id) {
        let pages = fetch_from(fetch, provider, &url).await?;
        post.images = provider.parse_pages(&pages)?;
    }
    Ok(vetted(post, provider))
}

/// A link that names a post by its id, as X and Pixiv do.
fn by_id(id: u64) -> PostLink {
    PostLink {
        user: String::new(),
        id,
        path: String::new(),
    }
}

/// The body of `url`, sent with the headers the site needs for it.
async fn fetch_from(fetch: &dyn Get, provider: &dyn Provider, url: &str) -> Result<Vec<u8>> {
    let headers = provider.request_headers(url);
    let pairs: Vec<(&str, &str)> = headers
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    fetch.get_with_headers(url, &pairs).await
}

/// The post with only the files that the site's hosts allow, in it and in the post it quotes.
fn vetted(mut post: Post, provider: &dyn Provider) -> Post {
    post.images.retain(|url| provider.is_media(url));
    post.media_referer = post
        .images
        .first()
        .and_then(|url| provider.media_referer(url));
    post.video = post.video.filter(|url| provider.is_media(url));
    post.quote = post.quote.map(|quote| Box::new(vetted(*quote, provider)));
    post
}

fn labels(ctx: &EventContext) -> Labels {
    let say = |key: &str| ctx.t_in(ctx.locale, key, &Args::new());
    Labels {
        replied_to: say("linkexpand-replied-to"),
        quoted: say("linkexpand-quoted"),
        reposted_by: say("linkexpand-reposted-by"),
    }
}

/// One message of the answer: an embed, and what is attached to it.
struct Unit {
    embed: Embed,
    photos: Vec<String>,
    video: Option<String>,
    /// Whether this is what the writer linked, and not the post it answers or quotes.
    main: bool,
    /// The `Referer` the pictures need, see [`Post::media_referer`].
    referer: Option<&'static str>,
}

/// The most messages one answer is made of. The button that takes the answer away names the others
/// in its `custom_id`, which has room for three ids besides its own.
const MAX_UNITS: usize = 4;
/// The most bytes of files in one message: the limit that closure-core checks before a post.
const MAX_FILES_BYTES: usize = MAX_UPLOAD_BYTES;
/// The most bytes of pictures taken before they are sent: two messages' worth.
const MAX_FETCHED_BYTES: usize = 2 * MAX_FILES_BYTES;

fn extension_of(url: &str) -> &str {
    let name = url.split('?').next().unwrap_or(url);
    match name.rsplit('.').next() {
        Some(ext @ ("jpg" | "jpeg" | "png" | "gif" | "webp" | "mp4")) => ext,
        _ => "jpg",
    }
}

/// The pictures of a unit read at once.
const PICTURES_AT_ONCE: usize = 4;

/// The pictures of a unit as files, and the address of its video, which is posted as a link.
/// `fetched` is the bytes of pictures taken for the answer so far, and no more than
/// `MAX_FETCHED_BYTES` are taken in all. The pictures are read a few at a time, in order.
async fn attachments(
    fetch: &dyn Get,
    unit: &Unit,
    fetched: &mut usize,
) -> (Vec<FileUpload>, Option<String>) {
    // A picture larger than a message takes is left out anyway, so none is read past that.
    let each = MAX_FILES_BYTES.min(MAX_FETCHED_BYTES.saturating_sub(*fetched));
    let mut files = Vec::new();
    for (group, urls) in unit.photos.chunks(PICTURES_AT_ONCE).enumerate() {
        let reads = urls
            .iter()
            .map(|url| fetch.get_media(url, each, unit.referer));
        let results = futures_util::future::join_all(reads).await;
        for (offset, (url, result)) in urls.iter().zip(results).enumerate() {
            match result {
                Ok(data) if data.len() <= MAX_FETCHED_BYTES.saturating_sub(*fetched) => {
                    *fetched += data.len();
                    files.push(FileUpload {
                        filename: format!(
                            "photo-{}.{}",
                            group * PICTURES_AT_ONCE + offset + 1,
                            extension_of(url)
                        ),
                        data,
                    });
                }
                Ok(_) => {
                    tracing::warn!("a picture is past the bytes an answer takes; not attached");
                }
                Err(error) => tracing::warn!(%error, "a picture is not attached"),
            }
        }
    }
    // A video is not downloaded: its address at the video servers of X is the link, and Discord
    // plays that.
    let player = unit.video.clone();
    (files, player)
}

/// The files in messages of their own: ten at most in each, and `MAX_FILES_BYTES` of them
/// together. A file larger than a message takes is left out, with a warning.
fn messages_of(files: Vec<FileUpload>) -> Vec<Vec<FileUpload>> {
    let mut messages: Vec<Vec<FileUpload>> = Vec::new();
    let mut bytes = 0;
    for file in files {
        let size = file.data.len();
        if size > MAX_FILES_BYTES {
            tracing::warn!(filename = %file.filename, "a picture is larger than a message takes");
            continue;
        }
        match messages.last_mut() {
            Some(message) if message.len() < MAX_FILES && bytes + size <= MAX_FILES_BYTES => {
                message.push(file);
            }
            _ => {
                messages.push(vec![file]);
                bytes = 0;
            }
        }
        bytes += size;
    }
    messages
}

/// How long a delete button can take an answer away: the list of its messages is kept this long.
const ANSWER_TTL: std::time::Duration = std::time::Duration::from_hours(7 * 24);
/// The data of a delete button whose answer is in storage; the data of older buttons is ids, never this.
const ANSWER_DATA: char = 'a';

fn answer_key(request: u64) -> String {
    format!("answer:{request}")
}

/// Keeps the ids of the answer's messages under the link's message, for its delete button.
async fn remember_answer(ctx: &EventContext, request: MessageId, sent: &[MessageId]) {
    let ids: Vec<u64> = sent.iter().map(|id| id.get()).collect();
    if let Err(error) = ctx
        .store()
        .set_for(&answer_key(request.get()), &ids, ANSWER_TTL)
        .await
    {
        tracing::warn!(
            ?error,
            "the answer's messages are not kept; its delete button takes only its own message"
        );
    }
}

/// The messages a delete button takes away besides its own. A new button names its answer in
/// storage; when that list has expired, nothing else goes.
async fn answer_messages(cx: &ComponentCx, data: &str, own: MessageId) -> Vec<MessageId> {
    let ids: Vec<u64> = match data.strip_prefix(ANSWER_DATA) {
        Some(request) => {
            let Ok(request) = request.parse::<u64>() else {
                return Vec::new();
            };
            match cx.store().get::<Vec<u64>>(&answer_key(request)).await {
                Ok(stored) => stored.unwrap_or_default(),
                Err(error) => {
                    tracing::warn!(?error, "the answer's messages cannot be read");
                    Vec::new()
                }
            }
        }
        None => data
            .split(',')
            .filter_map(|id| id.parse::<u64>().ok())
            .filter(|id| *id > 0)
            .take(MAX_UNITS - 1)
            .collect(),
    };
    ids.into_iter()
        .filter(|id| *id > 0 && *id != own.get())
        .map(MessageId::new)
        .collect()
}

/// The buttons under the last message of the answer.
fn buttons(
    ctx: &EventContext,
    config: &Config,
    posted_by: closure_core::event::UserId,
    translate: &[u64],
    open: Option<&str>,
    answer: MessageId,
) -> Vec<Component> {
    let say = |key: &str| ctx.t_in(ctx.locale, key, &Args::new());
    let mut row = Vec::new();
    if config.translate_button && !translate.is_empty() {
        // One button for all of the posts, named in base 36 to fit what a button can carry.
        let ids: Vec<String> = translate.iter().map(|id| to_base36(*id)).collect();
        let custom = CustomId::new("translate").data(ids.join(","));
        row.push(ui::button(
            ButtonStyle::Secondary,
            say("linkexpand-translate"),
            custom.encode(&ctx.module),
        ));
    }
    if let Some(link) = open {
        row.push(ui::link_button(say("linkexpand-open"), link));
    }
    // Whoever posted the link can take the whole answer away again; its messages are in storage.
    let delete = CustomId::new("delete")
        .only_for(posted_by)
        .data(format!("{ANSWER_DATA}{answer}"));
    row.push(ui::button(
        ButtonStyle::Danger,
        say("linkexpand-delete"),
        delete.encode(&ctx.module),
    ));
    vec![ui::row(row)]
}

#[allow(
    clippy::too_many_lines,
    reason = "one flow: find the links, expand them, answer"
)]
/// What one message may ask of the network, in calls and in time.
const EVENT_CALLS: usize = 30;
/// The network calls of one message end this long after it came. The rest of the 10 seconds a
/// handler has by default is left to post the answer: an answer is cut short in what it reads,
/// never halfway through being posted, where its first messages would stay without the button that
/// takes them away.
const EVENT_TIME: std::time::Duration = std::time::Duration::from_secs(6);

async fn on_message(
    http: Arc<dyn Http>,
    translator: Arc<Translator>,
    providers: Arc<Vec<Arc<dyn Provider>>>,
    ctx: EventContext,
    event: Event,
) -> Result<Flow, ModuleError> {
    // A message with many links, or a long thread of quotes, gets a part of the network and of the
    // time, not all it asks for: the handler's own limit is not met by waiting on the calls.
    let budget =
        Budget::with_http(&*http, EVENT_CALLS).until(tokio::time::Instant::now() + EVENT_TIME);
    expand(&budget, &translator, &providers, ctx, event).await
}

#[allow(
    clippy::too_many_lines,
    reason = "one flow: the links of a message, the posts, the pieces, the answer"
)]
async fn expand(
    http: &dyn Http,
    translator: &Translator,
    providers: &[Arc<dyn Provider>],
    ctx: EventContext,
    event: Event,
) -> Result<Flow, ModuleError> {
    let Event::MessageCreated(message) = &event else {
        return Ok(Flow::Continue);
    };
    if message.author.bot || message.from_webhook {
        return Ok(Flow::Continue);
    }
    let config: Config = ctx.parse_config()?;
    let mut units: Vec<Unit> = Vec::new();
    let mut open: Option<String> = None;
    // One message holds ten embeds; an answer of messages is as long as its button can name.
    let cap = match config.layout {
        Layout::Chain => MAX_UNITS,
        Layout::Embeds => MAX_EMBEDS,
    };
    if config.message_links {
        for link in links::message_links(&message.content) {
            // Only the server the message is in: another server's messages are not for here.
            if link.guild != ctx.guild_id.get() || units.len() >= cap {
                continue;
            }
            match quote_of(&ctx, message, &link).await {
                Ok(embed) => units.push(Unit {
                    embed,
                    photos: Vec::new(),
                    video: None,
                    main: true,
                    referer: None,
                }),
                Err(error) => tracing::debug!(%error, "a message link is not expanded"),
            }
        }
    }
    let mut adult: Option<bool> = None;
    let mut threads: Vec<Thread> = Vec::new();
    let mut translate: Vec<u64> = Vec::new();
    let mut planned = units.len();
    for provider in providers
        .iter()
        .filter(|provider| provider.enabled(&config))
    {
        for link in provider.detect(&message.content) {
            if planned >= cap {
                break;
            }
            let post = match fetch_post(http, provider.as_ref(), &link).await {
                Ok(post) => post,
                Err(error) => {
                    tracing::debug!(%error, "a post is not expanded");
                    continue;
                }
            };
            let mut thread = walk(
                http,
                provider.as_ref(),
                post,
                config.replied_post,
                config.quoted_post,
            )
            .await;
            // A post marked for adults is left as its link is, outside a channel for adults.
            if thread.any_sensitive() {
                let adults = if let Some(known) = adult {
                    known
                } else {
                    let known = is_adult(&ctx, message.channel_id).await;
                    adult = Some(known);
                    known
                };
                if !adults {
                    continue;
                }
            }
            // What does not fit goes, from the far ends: the post that was linked stays.
            thread.fit(cap - planned);
            planned += thread.size();
            // The button translates what was linked, with what is around it as the click finds it.
            if provider.translatable() && !translate.contains(&thread.post.id) {
                translate.push(thread.post.id);
            }
            threads.push(thread);
        }
    }
    let expanded_post = !threads.is_empty();
    let limit = text_limit(planned, config.auto_translate);
    let words = labels(&ctx);
    for thread in &threads {
        for piece in pieces(thread, &words, limit) {
            if piece.main {
                open.get_or_insert_with(|| piece.link.clone());
            }
            let embed = if config.auto_translate {
                with_translation(http, translator, &ctx, piece.embed, limit).await
            } else {
                piece.embed
            };
            units.push(Unit {
                embed,
                photos: piece.photos,
                video: piece.video,
                main: piece.main,
                referer: piece.referer,
            });
        }
    }
    if units.is_empty() {
        return Ok(Flow::Continue);
    }
    match config.layout {
        Layout::Chain => {
            send_chain(
                &ctx,
                http,
                message,
                &units,
                &config,
                &translate,
                open.as_deref(),
            )
            .await?;
        }
        Layout::Embeds => {
            send_embeds(
                &ctx,
                http,
                message,
                units,
                &config,
                &translate,
                open.as_deref(),
            )
            .await?;
        }
    }
    if expanded_post && config.hide_original {
        // Discord's own preview of the link would repeat the answer; this needs Manage Messages.
        let hidden = ctx
            .api
            .execute(Action::SuppressEmbeds {
                channel_id: message.channel_id,
                message_id: message.id,
            })
            .await;
        if let Err(error) = hidden {
            tracing::debug!(?error, "the preview of the link stays");
        }
    }
    Ok(Flow::Continue)
}

/// The embed of a post with its translation under it, when the post is in another language than
/// the server's; a service that does not answer leaves the embed as it is.
async fn with_translation(
    http: &dyn Http,
    translator: &Translator,
    ctx: &EventContext,
    mut embed: Embed,
    limit: usize,
) -> Embed {
    let to = ctx.locale.tag();
    let Some(text) = embed.description.clone() else {
        return embed;
    };
    let Ok(done) = translator.translate(http, &text, to).await else {
        return embed;
    };
    if done.from.split('-').next() == to.split('-').next() || done.text.trim() == text.trim() {
        return embed;
    }
    let label = ctx.t_in(ctx.locale, "linkexpand-translated", &Args::new());
    embed.fields.push(EmbedField {
        inline: false,
        name: format!("{label} ({} → {to})", done.from),
        value: plugin_kit::truncate(&done.text, limit),
    });
    embed
}

fn to_base36(mut number: u64) -> String {
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    loop {
        out.push(DIGITS[(number % 36) as usize]);
        number /= 36;
        if number == 0 {
            break;
        }
    }
    out.reverse();
    String::from_utf8_lossy(&out).into_owned()
}

/// Translates the posts of the button and the posts around them, each into the language of whoever
/// pressed it.
async fn translate_click(
    http: Arc<dyn Http>,
    translator: Arc<Translator>,
    cx: ComponentCx,
) -> Result<(), UserError> {
    let failed = || UserError::message("linkexpand-translate-failed");
    // shortcut: the button's ids are X's post ids, in base 36; a second site needs a site tag in this data, when it gets a button.
    let ids: Vec<u64> = cx
        .data()
        .split(',')
        .filter_map(|id| u64::from_str_radix(id, 36).ok())
        .filter(|id| *id > 0)
        .take(MAX_UNITS)
        .collect();
    if ids.is_empty() {
        return Err(failed());
    }
    cx.defer(true).await?;
    let to = cx.locale().tag();
    // The same share of the network and of the time as a message gets: a thread of quotes does not
    // use up the handler.
    let budget =
        Budget::with_http(&*http, EVENT_CALLS).until(tokio::time::Instant::now() + EVENT_TIME);
    let work = async {
        let mut posts: Vec<Post> = Vec::new();
        for id in ids {
            let Ok(tweet) = fetch_post(&budget, &XProvider, &by_id(id)).await else {
                continue;
            };
            let thread = walk(&budget, &XProvider, tweet, true, true).await;
            posts.extend(thread.ancestors);
            posts.push(thread.post);
            posts.extend(thread.quotes);
        }
        posts.truncate(MAX_EMBEDS);
        let each = (TEXT_BUDGET / posts.len().max(1)).clamp(120, 1300);
        let mut embeds = Vec::new();
        for tweet in &posts {
            // A post that cannot be translated is left out; the others still are told.
            let Ok(done) = translator.translate(&budget, &tweet.text, to).await else {
                continue;
            };
            let text = format!(
                "**{} (@{})**\n{}",
                tweet.author.name,
                tweet.author.handle,
                plugin_kit::truncate(&done.text, each)
            );
            let embed = closure_sdk::EmbedBuilder::new()
                .description(text)
                .footer(format!("{} → {to}", done.from))
                .build()
                .map_err(|_| failed())?;
            embeds.push(embed);
        }
        Ok::<_, UserError>(embeds)
    };
    // The posts translated by the deadline are told; the ones after it are left out.
    let embeds = work.await?;
    if embeds.is_empty() {
        return Err(failed());
    }
    cx.reply_with(InteractionReply {
        content: None,
        embeds,
        ephemeral: true,
        components: Vec::new(),
    })
    .await
}

/// Says why the answer could not be taken away, so the one who pressed knows what to do next.
fn delete_failed(error: &closure_core::error::DiscordError) -> UserError {
    use closure_core::error::DiscordError as Discord;
    UserError::message(match error {
        Discord::NotFound => "linkexpand-delete-gone",
        Discord::Forbidden(_) => "linkexpand-delete-forbidden",
        _ => "linkexpand-delete-failed",
    })
}

/// Takes the answer away, all of its messages; only the one who posted the link gets this far.
async fn delete_click(cx: ComponentCx) -> Result<(), UserError> {
    cx.defer_update().await?;
    let click = cx.click();
    let reason = Reason::new(cx.t("linkexpand-delete-reason", &Args::new()))
        .map_err(|_| UserError::message("linkexpand-translate-failed"))?;
    // The other messages of the answer go first; they may be gone already.
    let data = cx.data();
    for id in answer_messages(&cx, &data, click.message_id).await {
        if let Err(error) = cx
            .api()
            .delete_message(click.channel_id, id, reason.clone())
            .await
        {
            tracing::warn!(?error, "a message of the answer is not deleted");
        }
    }
    cx.api()
        .delete_message(click.channel_id, click.message_id, reason)
        .await
        .map_err(|error| delete_failed(&error))?;
    Ok(())
}

/// The sites whose posts are expanded, as the server has them; Pixiv gets the operator's session.
pub(crate) fn default_providers(
    pixiv_session: Option<ApiKey>,
    proxies: &BTreeMap<String, String>,
) -> Vec<Arc<dyn Provider>> {
    let mut providers: Vec<Arc<dyn Provider>> = vec![
        Arc::new(XProvider),
        Arc::new(PixivProvider::new(pixiv_session)),
    ];
    providers.extend(opengraph::providers(proxies));
    providers
}

/// The module, with the network it reaches the services through.
/// # Errors
/// The module declaration is refused by the SDK.
pub fn builder_with(
    fetch: Arc<dyn Http>,
    translator: Arc<Translator>,
) -> Result<ModuleBuilder, CoreError> {
    builder_with_sites(fetch, translator, default_providers(None, &BTreeMap::new()))
}

/// The module, with the network it reaches the services through and the sites whose posts it expands.
/// # Errors
/// The module declaration is refused by the SDK.
pub(crate) fn builder_with_sites(
    fetch: Arc<dyn Http>,
    translator: Arc<Translator>,
    providers: Vec<Arc<dyn Provider>>,
) -> Result<ModuleBuilder, CoreError> {
    let switch = |key: &str| {
        json!({
            "type": "boolean",
            "description": format!("config-linkexpand-{key}"),
            "x-ui": { "level": "basic" }
        })
    };
    let schema = json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "message_links": switch("message_links"),
            "x_links": switch("x_links"),
            "pixiv_links": switch("pixiv_links"),
            "reddit_links": switch("reddit_links"),
            "instagram_links": switch("instagram_links"),
            "replied_post": switch("replied_post"),
            "quoted_post": switch("quoted_post"),
            "translate_button": switch("translate_button"),
            "hide_original": switch("hide_original"),
            "auto_translate": switch("auto_translate"),
            "layout": {
                "type": "string",
                "enum": ["embeds", "chain"],
                "description": "config-linkexpand-layout",
                "x-ui": { "level": "basic" }
            }
        }
    });
    let providers = Arc::new(providers);
    let for_message = Arc::clone(&fetch);
    let for_message_translator = Arc::clone(&translator);
    Ok(
        ModuleBuilder::new("linkexpand", "Link expansion", env!("CARGO_PKG_VERSION"))?
            .capability(closure_sdk::Capability::SendMessages)
            .capability(closure_sdk::Capability::ReadMessages)
            .capability(closure_sdk::Capability::ReadGuild)
            .capability(closure_sdk::Capability::ManageMessages)
            .capability(closure_sdk::Capability::Storage)
            .capability(closure_sdk::Capability::RespondToInteractions)
            .intents(Intents::GUILD_MESSAGES | Intents::MESSAGE_CONTENT)
            .config(
                schema,
                json!({
                    "message_links": true, "x_links": true, "replied_post": true,
                    "quoted_post": true, "translate_button": true, "hide_original": true,
                    "pixiv_links": true, "reddit_links": true, "instagram_links": true,
                    "auto_translate": false,
                    "layout": "embeds"
                }),
            )
            .on(
                Subscription::new(EventKind::MessageCreated),
                move |ctx, event| {
                    on_message(
                        Arc::clone(&for_message),
                        Arc::clone(&for_message_translator),
                        Arc::clone(&providers),
                        ctx,
                        event,
                    )
                },
            )
            .component("translate", move |cx| {
                translate_click(Arc::clone(&fetch), Arc::clone(&translator), cx)
            })
            .component("delete", delete_click)
            .catalogs(closure_sdk::catalogs!())
            .enabled_by_default(),
    )
}

/// The module, reaching the network as it is.
/// # Errors
/// The module declaration is refused by the SDK.
pub fn module() -> Result<SdkModule, CoreError> {
    module_with(Arc::new(Translator::free()), None, &BTreeMap::new())
}

/// The module, translating with `translator`, and reading the adult artworks of Pixiv with
/// `pixiv_session` when it is given, and Reddit and Instagram links through the embed fixers in
/// `proxies`.
/// # Errors
/// The module declaration is refused by the SDK.
pub fn module_with(
    translator: Arc<Translator>,
    pixiv_session: Option<ApiKey>,
    proxies: &BTreeMap<String, String>,
) -> Result<SdkModule, CoreError> {
    builder_with_sites(
        Arc::new(Fetcher::new()),
        translator,
        default_providers(pixiv_session, proxies),
    )?
    .build()
}

#[cfg(test)]
mod tests;
/// Posts one message of the answer, as a reply to `reply_to` when there is one, and tells its id.
/// Only the first message of an answer replies, to the message that had the link: the messages of
/// the answer do not reply to one another.
async fn post(
    ctx: &EventContext,
    channel_id: ChannelId,
    reply_to: Option<MessageId>,
    content: Option<String>,
    embeds: Vec<Embed>,
    components: Vec<Component>,
    files: Vec<FileUpload>,
) -> Result<Option<MessageId>, ModuleError> {
    let posted = ctx
        .api
        .execute(Action::PostMessage {
            channel_id,
            message_id: None,
            reply_to,
            content,
            embeds,
            components,
            files,
            // The user's own message already notifies; the answer to it must not ping again.
            silent: true,
        })
        .await?;
    Ok(match posted {
        Outcome::Message(posted) => Some(posted.id),
        _ => None,
    })
}

/// The videos of the answer, as a message of their own that has nothing but their links: Discord
/// makes no player of a link in a message that has embeds, but it does of one that has not.
async fn post_videos(
    ctx: &EventContext,
    message: &MessageInfo,
    reply_to: Option<MessageId>,
    videos: Vec<String>,
    components: Vec<Component>,
) -> Result<Option<MessageId>, ModuleError> {
    post(
        ctx,
        message.channel_id,
        reply_to,
        Some(videos.join("\n")),
        Vec::new(),
        components,
        Vec::new(),
    )
    .await
}

/// The characters an embed counts toward the 6000 of a message.
fn counted(embed: &Embed) -> usize {
    let chars = |text: Option<&String>| text.map_or(0, |text| text.chars().count());
    chars(embed.title.as_ref())
        + chars(embed.description.as_ref())
        + embed.author.as_ref().map_or(0, |a| a.name.chars().count())
        + embed.footer.as_ref().map_or(0, |f| f.text.chars().count())
        + embed
            .fields
            .iter()
            .map(|f| f.name.chars().count() + f.value.chars().count())
            .sum::<usize>()
}

/// Shortens the texts until the embeds fit the 6000 characters a message holds, the longest first,
/// so that a mix of long quotes of the server and of X is shown shortened and not refused whole.
fn fit(embeds: &mut Vec<Embed>) {
    const LIMIT: usize = 5_800;
    while embeds.iter().map(counted).sum::<usize>() > LIMIT {
        let Some(longest) = embeds
            .iter_mut()
            .max_by_key(|embed| embed.description.as_ref().map_or(0, |d| d.chars().count()))
        else {
            return;
        };
        let Some(text) = longest
            .description
            .as_mut()
            .filter(|d| d.chars().count() > 80)
        else {
            // Nothing left to shorten: the last embeds go.
            embeds.pop();
            continue;
        };
        let keep = text.chars().count() * 4 / 5;
        let mut shorter: String = text.chars().take(keep.saturating_sub(1)).collect();
        shorter.push('…');
        *text = shorter;
    }
}

/// Posts the pictures of an answer, a message of their own for each ten, before the message that
/// holds the embeds. The first one that is sent takes the reply, and one that fails is left out.
async fn send_pictures(
    ctx: &EventContext,
    channel_id: ChannelId,
    reply_to: &mut Option<MessageId>,
    sent: &mut Vec<MessageId>,
    messages: Vec<Vec<FileUpload>>,
) {
    for files in messages {
        match post(
            ctx,
            channel_id,
            *reply_to,
            None,
            Vec::new(),
            Vec::new(),
            files,
        )
        .await
        {
            Ok(Some(id)) => {
                sent.push(id);
                *reply_to = None;
            }
            Ok(None) => {}
            Err(error) => tracing::warn!(?error, "pictures of the answer are not attached"),
        }
    }
}

/// A message of an answer with its embeds and buttons. Pictures that take more than one message go
/// before it, so that the message with the embeds is the last of the answer.
async fn post_answer(
    ctx: &EventContext,
    channel_id: ChannelId,
    reply_to: &mut Option<MessageId>,
    sent: &mut Vec<MessageId>,
    files: Vec<FileUpload>,
    embeds: Vec<Embed>,
    components: Vec<Component>,
) -> Result<(), ModuleError> {
    let mut messages = messages_of(files);
    let attached = if messages.len() > 1 {
        send_pictures(ctx, channel_id, reply_to, sent, messages).await;
        Vec::new()
    } else {
        messages.pop().unwrap_or_default()
    };
    if let Some(id) = post(
        ctx, channel_id, *reply_to, None, embeds, components, attached,
    )
    .await?
    {
        sent.push(id);
        *reply_to = None;
    }
    Ok(())
}

/// All of the answer in one message: an embed for each post, and the buttons under it. The videos
/// come first, as a message of their own, and the pictures that take more than one message before
/// it. A post shown for the sake of another has its first picture in its embed, under its text, so
/// that it is clear whose it is.
async fn send_embeds(
    ctx: &EventContext,
    fetch: &dyn Get,
    message: &MessageInfo,
    units: Vec<Unit>,
    config: &Config,
    translate: &[u64],
    open: Option<&str>,
) -> Result<(), ModuleError> {
    let mut files = Vec::new();
    let mut fetched = 0;
    let mut videos: Vec<String> = Vec::new();
    let mut embeds = Vec::new();
    for mut unit in units {
        if unit.main {
            let (more, video) = attachments(fetch, &unit, &mut fetched).await;
            files.extend(more);
            videos.extend(video);
        } else {
            videos.extend(unit.video.clone());
            if let Some(url) = unit
                .photos
                .first()
                .filter(|url| url.starts_with("https://"))
            {
                unit.embed.image = Some(EmbedImage {
                    url: url.clone(),
                    proxy_url: None,
                    height: None,
                    width: None,
                    content_type: None,
                    placeholder: None,
                    placeholder_version: None,
                    flags: None,
                });
            }
        }
        embeds.push(unit.embed);
    }
    let by = message.author.id;
    // The videos come first, as a message of their own; the answer keeps every message it sends.
    let mut sent: Vec<MessageId> = Vec::new();
    // The first message of the answer replies to the link; the others do not reply at all.
    let mut reply_to = Some(message.id);
    if !videos.is_empty()
        && let Some(id) = post_videos(ctx, message, reply_to, videos, Vec::new()).await?
    {
        sent.push(id);
        reply_to = None;
    }
    fit(&mut embeds);
    let components = buttons(ctx, config, by, translate, open, message.id);
    post_answer(
        ctx,
        message.channel_id,
        &mut reply_to,
        &mut sent,
        files,
        embeds,
        components,
    )
    .await?;
    remember_answer(ctx, message.id, &sent).await;
    Ok(())
}

/// At most `room` of the units, in their order: the posts that were linked first, and then those
/// nearest to them, so that what goes is the far end of the thread and never what was linked.
fn within(units: &[Unit], room: usize) -> Vec<&Unit> {
    if units.len() <= room {
        return units.iter().collect();
    }
    let anchor = units
        .iter()
        .position(|unit| unit.main)
        .unwrap_or(units.len() - 1);
    let mut order: Vec<usize> = (0..units.len()).collect();
    order.sort_by_key(|&at| (!units[at].main, at.abs_diff(anchor)));
    order.truncate(room);
    order.sort_unstable();
    order.into_iter().map(|at| &units[at]).collect()
}

/// The answer as the videos in a message of their own, then a message for each post; the buttons
/// are under the last one and take them all away.
async fn send_chain(
    ctx: &EventContext,
    fetch: &dyn Get,
    message: &MessageInfo,
    units: &[Unit],
    config: &Config,
    translate: &[u64],
    open: Option<&str>,
) -> Result<(), ModuleError> {
    let by = message.author.id;
    // The message of the videos is one of the messages the button names.
    let units: Vec<&Unit> = if units.iter().any(|unit| unit.video.is_some()) {
        within(units, MAX_UNITS - 1)
    } else {
        units.iter().collect()
    };
    let videos: Vec<String> = units.iter().filter_map(|unit| unit.video.clone()).collect();
    let mut reply_to = Some(message.id);
    let mut sent: Vec<MessageId> = Vec::new();
    if !videos.is_empty()
        && let Some(id) = post_videos(ctx, message, reply_to, videos, Vec::new()).await?
    {
        reply_to = None;
        sent.push(id);
    }
    let count = units.len();
    for (at, unit) in units.into_iter().enumerate() {
        // A post's pictures are taken when its message is sent, so one post's are held at a time.
        let mut fetched = 0;
        let (files, _) = attachments(fetch, unit, &mut fetched).await;
        let components = if at + 1 == count {
            buttons(ctx, config, by, translate, open, message.id)
        } else {
            Vec::new()
        };
        post_answer(
            ctx,
            message.channel_id,
            &mut reply_to,
            &mut sent,
            files,
            vec![unit.embed.clone()],
            components,
        )
        .await?;
    }
    remember_answer(ctx, message.id, &sent).await;
    Ok(())
}
