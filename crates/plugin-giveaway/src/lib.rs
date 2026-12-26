//! Giveaways: a message with a button to enter, and winners drawn when the time is up.
//!
//! `/giveaway start` posts the message; the button enters and leaves; the end draws the winners.
//! Entries are a set in the store (a row each, no lock), so the cost does not grow with the entrants.

#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

use closure_core::action::{Action, MentionPolicy, Outcome};
use closure_core::error::ModuleError;
use closure_core::event::{ChannelId, MessageId};
use closure_core::module::EventContext;
use closure_core::storage::{Expect, StorageError};
use closure_sdk::ui::{self, CustomId};
use closure_sdk::{
    Args, Command, CommandArgs, CommandCx, ComponentCx, CoreError, EmbedBuilder, InteractionReply,
    JobCx, Level, ModuleBuilder, PermissionSpec, SdkModule, UserError,
};
use serde::{Deserialize, Serialize};
use twilight_model::channel::message::component::ButtonStyle;
use twilight_model::channel::message::{Component, Embed};

#[cfg(test)]
const EN: &str = include_str!("../locales/en.ftl");
#[cfg(test)]
const JA: &str = include_str!("../locales/ja.ftl");
const END: &str = "end";
const MIN_SECONDS: i64 = 60;
/// The longest a giveaway may run: 30 days, as `giveaway-bad-duration` says.
const MAX_SECONDS: i64 = 30 * 86_400;
/// How long the end of a giveaway belongs to whoever carries it out, before another may take over.
const FINISH_LEASE: i64 = 60;
/// The most winners of one giveaway. Its winners are kept in one stored value of 32 KiB: a winner
/// id takes at most 22 bytes of JSON, and the rest of the value (a prize of 200 characters at
/// most) under 2 KiB.
const MAX_WINNERS: i64 = (32 * 1024 - 2 * 1024) / 22;
/// How many winners one message names: Discord takes 100 mentions and 2000 characters.
const NAMES_PER_MESSAGE: usize = 50;
const COLOR: u32 = 0x00F5_B301;

/// What the module keeps of a giveaway, under the id of its message.
#[derive(Debug, Serialize, Deserialize)]
struct Giveaway {
    channel: u64,
    prize: String,
    winners: u32,
    /// Unix seconds.
    ends: i64,
    host: u64,
    #[serde(default)]
    ended: bool,
    /// The result was told on the message; an end that stopped before that is finished by the
    /// next run of the job.
    #[serde(default)]
    announced: bool,
    /// Who was drawn, kept when the draw is made, so a telling that failed is tried again for the
    /// same winners and not for a new draw.
    #[serde(default)]
    drawn: Option<Vec<u64>>,
    /// The messages of the winners sent so far, when there are several: a telling that failed
    /// goes on from the first one that was not sent, and nobody is told twice.
    #[serde(default)]
    sent_messages: usize,
    /// Until when somebody is drawing and telling the winners (Unix seconds).
    #[serde(default)]
    finishing_until: i64,
}

#[derive(Debug, Serialize, Deserialize)]
struct EndJob {
    message: u64,
}

fn giveaway_key(message: MessageId) -> String {
    format!("g:{message}")
}

fn entries_of(message: MessageId) -> String {
    format!("e-{message}")
}

fn stored(error: &closure_sdk::StorageError) -> ModuleError {
    ModuleError::other(error.to_string())
}

fn failed(error: &impl ToString) -> UserError {
    UserError::from(ModuleError::other(error.to_string()))
}

/// A time such as `30m`, `2h`, `1d` or `1h30m`, in seconds; none when it is not one or is outside
/// what a giveaway may last.
fn span(text: &str) -> Option<i64> {
    let mut total = 0_i64;
    let mut digits = String::new();
    let mut any = false;
    for c in text.trim().chars() {
        if c.is_ascii_digit() {
            digits.push(c);
            continue;
        }
        let number: i64 = digits.parse().ok()?;
        digits.clear();
        let unit = match c.to_ascii_lowercase() {
            'm' => 60,
            'h' => 3600,
            'd' => 86_400,
            _ => return None,
        };
        total = total.checked_add(number.checked_mul(unit)?)?;
        any = true;
    }
    (digits.is_empty() && any && (MIN_SECONDS..=MAX_SECONDS).contains(&total)).then_some(total)
}

fn mentions(users: &[u64]) -> String {
    users
        .iter()
        .map(|id| format!("<@{id}>"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The winners as the message of the giveaway shows them: the first ones, and how many more.
fn shown(winners: &[u64]) -> String {
    if winners.len() <= NAMES_PER_MESSAGE {
        return mentions(winners);
    }
    format!(
        "{} (+{})",
        mentions(&winners[..NAMES_PER_MESSAGE]),
        winners.len() - NAMES_PER_MESSAGE
    )
}

fn embed_of(title: &str, text: String) -> Result<Embed, ModuleError> {
    EmbedBuilder::new()
        .title(format!("🎉 {title}"))
        .description(text)
        .color(closure_sdk::Color::Rgb(COLOR))
        .build()
        .map_err(|error| ModuleError::other(error.to_string()))
}

fn enter_button(ctx: &EventContext) -> Component {
    ui::row(vec![ui::button(
        ButtonStyle::Success,
        ctx.t_in(ctx.locale, "giveaway-enter", &Args::new()),
        CustomId::new("join").encode(&ctx.module),
    )])
}

/// How a giveaway ended, or why it could not.
#[derive(Debug, PartialEq, Eq)]
enum Finish {
    Drawn,
    NoEntries,
    Unknown,
    /// Ending one that is over already, or drawing again one that still runs.
    WrongState,
    /// Somebody else is drawing and telling the winners at this moment.
    Busy,
}

/// Ends the giveaway on `message` and draws its winners, or draws again when `redraw`.
#[allow(
    clippy::too_many_lines,
    reason = "one flow: claim the end, draw, edit the message, tell the winners"
)]
async fn finish(
    ctx: &EventContext,
    message: MessageId,
    redraw: bool,
) -> Result<Finish, ModuleError> {
    let key = giveaway_key(message);
    let Some(entry) = ctx.store().entry(&key).await.map_err(|e| stored(&e))? else {
        return Ok(Finish::Unknown);
    };
    let mut giveaway: Giveaway = serde_json::from_value(entry.value)
        .map_err(|error| ModuleError::other(error.to_string()))?;
    let proceed = if redraw {
        giveaway.ended
    } else {
        !giveaway.ended || !giveaway.announced
    };
    if !proceed {
        return Ok(Finish::WrongState);
    }
    let mut revision = entry.revision;
    if !redraw {
        // One at a time draws and tells: a second end while the first is at it would tell the
        // winners twice. The end that did not come to its end is taken up when its time is over.
        if giveaway.finishing_until > ctx.now() {
            return Ok(Finish::Busy);
        }
        giveaway.ended = true;
        giveaway.finishing_until = ctx.now() + FINISH_LEASE;
        revision = match save(ctx, &key, &giveaway, revision).await? {
            Some(revision) => revision,
            None => return Ok(Finish::Busy),
        };
    }
    let entries = entries_of(message);
    if redraw {
        // Who won before does not win again. The winners of the first draw are normally out of
        // the entries already; those of a giveaway from before that was so are taken out here.
        for winner in giveaway.drawn.iter().flatten() {
            leave(ctx, &entries, *winner).await?;
        }
    }
    let winners = if let (Some(drawn), false) = (&giveaway.drawn, redraw) {
        drawn.clone()
    } else {
        let winners = ctx
            .store()
            .set_sample(&entries, giveaway.winners as usize)
            .await
            .map_err(|e| stored(&e))?;
        if !redraw {
            giveaway.drawn = Some(winners.clone());
            revision = match save(ctx, &key, &giveaway, revision).await? {
                Some(revision) => revision,
                None => return Ok(Finish::Busy),
            };
        }
        winners
    };
    let channel = ChannelId::new(giveaway.channel);
    let host = format!("<@{}>", giveaway.host);
    if !redraw {
        let text = if winners.is_empty() {
            ctx.t_in(
                ctx.locale,
                "giveaway-ended-nobody",
                &Args::new().with("host", host),
            )
        } else {
            ctx.t_in(
                ctx.locale,
                "giveaway-ended-winners",
                &Args::new()
                    .with("winners", shown(&winners))
                    .with("host", host),
            )
        };
        // The message may be gone: the draw still counts.
        let edited = ctx
            .api
            .execute(Action::PostMessage {
                channel_id: channel,
                message_id: Some(message),
                reply_to: None,
                content: None,
                embeds: vec![embed_of(&giveaway.prize, text)?],
                components: Vec::new(),
                files: Vec::new(),
                silent: false,
            })
            .await;
        if let Err(error) = edited {
            tracing::debug!(?error, "the message of a giveaway was not edited");
        }
    }
    if winners.is_empty() {
        mark_announced(ctx, &key, &mut giveaway, revision, redraw).await?;
        return Ok(Finish::NoEntries);
    }
    let words = if redraw {
        "giveaway-redrawn"
    } else {
        "giveaway-won"
    };
    // As many messages as the winners need, the first with the words. An end that failed to tell
    // them goes on from where it stopped.
    let sent = if redraw { 0 } else { giveaway.sent_messages };
    for (at, names) in winners.chunks(NAMES_PER_MESSAGE).enumerate().skip(sent) {
        let text = if at == 0 {
            ctx.t_in(
                ctx.locale,
                words,
                &Args::new()
                    .with("winners", mentions(names))
                    .with("prize", giveaway.prize.clone()),
            )
        } else {
            mentions(names)
        };
        let told = ctx
            .api
            .execute(Action::SendMessage {
                channel_id: channel,
                content: Some(text),
                embeds: Vec::new(),
                reply_to: (at == 0).then_some(message),
                mentions: MentionPolicy::Users(
                    names
                        .iter()
                        .map(|id| closure_core::event::UserId::new(*id))
                        .collect(),
                ),
                silent: false,
            })
            .await;
        if let Err(error) = told {
            tracing::debug!(?error, "the winners of a giveaway were not announced");
            // Done once they were told: a telling that failed is tried again, for the same
            // winners, from this message on.
            if !redraw {
                giveaway.sent_messages = at;
                giveaway.finishing_until = 0;
                save(ctx, &key, &giveaway, revision).await?;
            }
            return Err(ModuleError::other(
                "the winners of a giveaway were not told",
            ));
        }
        for winner in names {
            // They were told already: failing here would only tell them again.
            if let Err(error) = leave(ctx, &entries, *winner).await {
                tracing::warn!(
                    ?error,
                    "a winner of a giveaway could not be taken out of it"
                );
            }
        }
    }
    mark_announced(ctx, &key, &mut giveaway, revision, redraw).await?;
    Ok(Finish::Drawn)
}

async fn mark_announced(
    ctx: &EventContext,
    key: &str,
    giveaway: &mut Giveaway,
    revision: i64,
    redraw: bool,
) -> Result<(), ModuleError> {
    if redraw {
        return Ok(());
    }
    giveaway.announced = true;
    giveaway.finishing_until = 0;
    save(ctx, key, giveaway, revision).await.map(drop)
}

/// Saves a giveaway over the revision it was read at: the new revision, or `None` when somebody
/// else changed it since.
async fn save(
    ctx: &EventContext,
    key: &str,
    giveaway: &Giveaway,
    revision: i64,
) -> Result<Option<i64>, ModuleError> {
    match ctx
        .store()
        .replace(key, giveaway, Expect::Revision(revision), None)
        .await
    {
        Ok(revision) => Ok(Some(revision)),
        Err(StorageError::Conflict) => Ok(None),
        Err(error) => Err(stored(&error)),
    }
}

/// Takes a winner out of the entries, so that a new draw does not pick them again.
async fn leave(ctx: &EventContext, entries: &str, winner: u64) -> Result<(), ModuleError> {
    ctx.store()
        .set_remove(entries, winner)
        .await
        .map(drop)
        .map_err(|e| stored(&e))
}

#[derive(CommandArgs)]
struct Start {
    /// What is given away.
    #[arg(max_length = 200)]
    prize: String,
    /// How long it runs: 30m, 2h or 1d.
    #[arg(max_length = 20)]
    duration: String,
    /// How many winners; 1 when left out.
    winners: Option<i64>,
    /// Where it is posted; this channel when left out.
    channel: Option<ChannelId>,
}

#[derive(CommandArgs)]
struct OfMessage {
    /// The id of the message of the giveaway.
    #[arg(max_length = 20)]
    message: String,
}

async fn start(cx: CommandCx, args: Start) -> Result<(), UserError> {
    let Some(seconds) = span(&args.duration) else {
        return cx
            .reply_private_t("giveaway-bad-duration", &Args::new())
            .await;
    };
    let winners = args.winners.unwrap_or(1);
    let Some(winners) = u32::try_from(winners)
        .ok()
        .filter(|n| (1..=MAX_WINNERS.unsigned_abs()).contains(&u64::from(*n)))
    else {
        return cx
            .reply_private_t(
                "giveaway-bad-winners",
                &Args::new().with("max", MAX_WINNERS.to_string()),
            )
            .await;
    };
    let ctx = cx.ctx();
    let channel = args.channel.unwrap_or(cx.invocation().channel_id);
    let giveaway = Giveaway {
        channel: channel.get(),
        prize: args.prize,
        winners,
        ends: cx.now() + seconds,
        host: cx.user().id.get(),
        ended: false,
        announced: false,
        drawn: None,
        sent_messages: 0,
        finishing_until: 0,
    };
    let text = ctx.t_in(
        ctx.locale,
        "giveaway-open",
        &Args::new()
            .with("ends", format!("<t:{}:R>", giveaway.ends))
            .with("winners", u64::from(winners))
            .with("host", format!("<@{}>", giveaway.host)),
    );
    let posted = ctx
        .api
        .execute(Action::PostMessage {
            channel_id: channel,
            message_id: None,
            reply_to: None,
            content: None,
            embeds: vec![embed_of(&giveaway.prize, text).map_err(|e| failed(&e))?],
            components: vec![enter_button(ctx)],
            files: Vec::new(),
            silent: false,
        })
        .await
        .map_err(|e| failed(&e))?;
    let Outcome::Message(message) = posted else {
        return Err(UserError::message("giveaway-failed"));
    };
    let id = message.id;
    if let Err(error) = keep(&cx, id, &giveaway).await {
        // Without its record and its end this is a button that leads nowhere: take it back.
        let _ = ctx.store().delete(&giveaway_key(id)).await;
        let text = cx.t("giveaway-failed", &Args::new());
        let taken_back = ctx
            .api
            .execute(Action::PostMessage {
                channel_id: channel,
                message_id: Some(id),
                reply_to: None,
                content: None,
                embeds: vec![embed_of(&giveaway.prize, text).map_err(|e| failed(&e))?],
                components: Vec::new(),
                files: Vec::new(),
                silent: false,
            })
            .await;
        if let Err(error) = taken_back {
            tracing::warn!(?error, "a giveaway that did not start still has its button");
        }
        return Err(error);
    }
    let link = format!(
        "https://discord.com/channels/{}/{}/{id}",
        cx.guild_id(),
        channel
    );
    cx.reply_private_t("giveaway-started", &Args::new().with("link", link))
        .await
}

/// Records a giveaway that was posted, and schedules its end.
async fn keep(cx: &CommandCx, id: MessageId, giveaway: &Giveaway) -> Result<(), UserError> {
    cx.ctx()
        .store()
        .set(&giveaway_key(id), giveaway)
        .await
        .map_err(|e| failed(&e))?;
    cx.scheduler()
        .job(END, &EndJob { message: id.get() })
        .map_err(|e| failed(&e))?
        .key(&format!("end-{id}"))
        .at(giveaway.ends)
        .await
        .map_err(|e| failed(&e))
}

async fn end_job(cx: JobCx) -> Result<(), ModuleError> {
    let job: EndJob = cx.payload()?;
    match finish(cx.ctx(), MessageId::new(job.message), false).await? {
        // Tried again later, in case the one who is at it does not finish.
        Finish::Busy => Err(ModuleError::other(
            "the giveaway is being ended by somebody else",
        )),
        _ => Ok(()),
    }
}

fn message_of(args: &OfMessage) -> Option<MessageId> {
    args.message
        .trim()
        .parse::<u64>()
        .ok()
        .filter(|id| *id > 0)
        .map(MessageId::new)
}

async fn end_now(cx: CommandCx, args: OfMessage) -> Result<(), UserError> {
    let Some(message) = message_of(&args) else {
        return cx.reply_private_t("giveaway-not-found", &Args::new()).await;
    };
    let outcome = finish(cx.ctx(), message, false)
        .await
        .map_err(|e| failed(&e))?;
    let key = match outcome {
        Finish::Drawn | Finish::NoEntries => "giveaway-ended",
        Finish::Unknown => "giveaway-not-found",
        Finish::WrongState | Finish::Busy => "giveaway-over",
    };
    cx.reply_private_t(key, &Args::new()).await
}

async fn reroll(cx: CommandCx, args: OfMessage) -> Result<(), UserError> {
    let Some(message) = message_of(&args) else {
        return cx.reply_private_t("giveaway-not-found", &Args::new()).await;
    };
    let outcome = finish(cx.ctx(), message, true)
        .await
        .map_err(|e| failed(&e))?;
    let key = match outcome {
        Finish::Drawn => "giveaway-ended",
        Finish::NoEntries => "giveaway-no-entries",
        Finish::Unknown => "giveaway-not-found",
        Finish::WrongState | Finish::Busy => "giveaway-not-over",
    };
    cx.reply_private_t(key, &Args::new()).await
}

async fn say_privately(cx: &ComponentCx, text: String) -> Result<(), UserError> {
    cx.reply_with(InteractionReply {
        content: Some(text),
        embeds: Vec::new(),
        ephemeral: true,
        components: Vec::new(),
    })
    .await
}

/// Pressing the button enters, and pressing it again leaves.
async fn join(cx: ComponentCx) -> Result<(), UserError> {
    let message = cx.click().message_id;
    let Some(giveaway) = cx
        .store()
        .get::<Giveaway>(&giveaway_key(message))
        .await
        .map_err(|e| failed(&e))?
    else {
        return say_privately(&cx, cx.t("giveaway-not-found", &Args::new())).await;
    };
    // The end is a job, which may run late: an entry after the time is too late all the same.
    if giveaway.ended || cx.now() >= giveaway.ends {
        return say_privately(&cx, cx.t("giveaway-over", &Args::new())).await;
    }
    let name = entries_of(message);
    let user = cx.user().id.get();
    if cx
        .store()
        .set_remove(&name, user)
        .await
        .map_err(|e| failed(&e))?
    {
        return say_privately(&cx, cx.t("giveaway-left", &Args::new())).await;
    }
    cx.store()
        .set_add(&name, user)
        .await
        .map_err(|e| failed(&e))?;
    // The set is the only record of entries; a separate counter could drift from it.
    let count = cx.store().set_count(&name).await.map_err(|e| failed(&e))?;
    say_privately(
        &cx,
        cx.t("giveaway-joined", &Args::new().with("count", count)),
    )
    .await
}

/// # Errors
/// The module declaration is refused by the SDK.
pub fn builder() -> Result<ModuleBuilder, CoreError> {
    Ok(
        ModuleBuilder::new("giveaway", "Giveaway", env!("CARGO_PKG_VERSION"))?
            .capability(closure_sdk::Capability::Storage)
            .capability(closure_sdk::Capability::SendMessages)
            .capability(closure_sdk::Capability::RespondToInteractions)
            .permission(PermissionSpec::new(
                "giveaway.manage",
                Level::MODERATOR,
                "permission-giveaway-manage",
            )?)
            .group(
                "giveaway",
                [
                    Command::<Start>::new("start")
                        .requires("giveaway.manage")
                        .handler(start),
                    Command::<OfMessage>::new("end")
                        .requires("giveaway.manage")
                        .handler(end_now),
                    Command::<OfMessage>::new("reroll")
                        .requires("giveaway.manage")
                        .handler(reroll),
                ],
            )
            .component("join", join)
            .job(END, end_job)
            .catalogs(closure_sdk::catalogs!()),
    )
}

/// # Errors
/// The module declaration is refused by the SDK.
pub fn module() -> Result<SdkModule, CoreError> {
    builder()?.build()
}

#[cfg(test)]
mod tests;
