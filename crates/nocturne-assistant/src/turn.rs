//! Running one turn: the model, the tools, the events and what is kept.
//!
//! `ai.send` returns as soon as the user's message is stored; the turn itself
//! runs in the background and reports through `ai.event`. Whatever happens —
//! the model refusing, a tool failing, the user cancelling, the step budget
//! running out, the process being closed — the stored history is left in a
//! state the next turn can continue from: every tool call has a result, and
//! the readable history says what happened.

use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use futures::future::BoxFuture;
use nocturne_ai::agent::{Agent, AgentConfig, AgentEvent, ToolCall, ToolHost, ToolOutput, TurnEnd};
use nocturne_ai::{CancellationToken, Message, StreamEvent, ToolSpec, Usage};
use nocturne_app::error::{AppError, AppResult};
use nocturne_app::util::{new_id, now_ms};
use nocturne_app::{App, AppBuilder};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{Semaphore, oneshot};

use crate::chats::{self, Chat};
use crate::prompt::{self, Context};
use crate::providers;
use crate::redact::ChatRedactor;
use crate::settings::{Caps, Settings, small_context};
use crate::shape;
use crate::tools::{self, Answer, Asker, Tool, ToolCtx};
use crate::view::{
    AiEvent, EventSink, Link, Stop, TokenUsage, ToolStatus, UiBlock, UiMessage, UiRole,
    summarise_input,
};

/// What one running turn can be told.
struct Running {
    turn_id: String,
    cancel: CancellationToken,
}

/// What a tool call has asked the person, in the words of its
/// `approval_needed` event.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Question {
    pub call_id: String,
    pub name: String,
    pub title: String,
    pub detail: String,
}

/// A question, the turn that asks it, and the way back for its answer.
struct Asked {
    turn_id: String,
    question: Question,
    answer: oneshot::Sender<bool>,
}

#[derive(Default)]
pub struct TurnState {
    running: Mutex<HashMap<String, Running>>,
    /// The questions waiting for `ai.approve`, by chat, in the order they
    /// were asked. The event that asks one reaches the screens listening at
    /// that moment and no other, so the words are kept for as long as the
    /// turn waits: `ai.chats.get` has them for a page that was reloaded, or
    /// opened since.
    questions: Mutex<HashMap<String, Vec<Asked>>>,
    slots: Mutex<Option<Arc<Semaphore>>>,
}

impl TurnState {
    /// What a turn is waiting to be told. The turn is named because a chat
    /// is read one part after another while its turns go on: what the next
    /// one asks is no answer about this one.
    pub fn questions(&self, chat_id: &str, turn_id: &str) -> Vec<Question> {
        let questions = self.questions.lock();
        questions
            .get(chat_id)
            .into_iter()
            .flatten()
            .filter(|asked| asked.turn_id == turn_id)
            .map(|asked| asked.question.clone())
            .collect()
    }

    /// Takes a question off the list, answered or not.
    fn take_question(&self, chat_id: &str, call_id: &str) -> Option<oneshot::Sender<bool>> {
        let mut questions = self.questions.lock();
        let asked = questions.get_mut(chat_id)?;
        let at = asked
            .iter()
            .position(|one| one.question.call_id == call_id)?;
        let taken = asked.remove(at);
        if asked.is_empty() {
            questions.remove(chat_id);
        }
        Some(taken.answer)
    }

    /// Turns that may run at once, fixed on first use from the settings.
    fn slots(&self, settings: &Settings) -> Arc<Semaphore> {
        let mut slots = self.slots.lock();
        slots
            .get_or_insert_with(|| {
                Arc::new(Semaphore::new(
                    settings.max_concurrent_turns.clamp(1, 16) as usize
                ))
            })
            .clone()
    }
}

// ------------------------------------------------------------- the host

/// What a tool call produced, for the event stream and the stored message.
#[derive(Clone)]
struct CallOutcome {
    status: ToolStatus,
    summary: String,
    link: Option<Link>,
}

/// The question a tool call puts to the person, and the wait for
/// `ai.approve`. One mechanism for both reasons to ask: the user wanting to
/// approve every device read (`confirm_reads`), and a tool that writes a
/// record, which asks whatever the settings say.
struct Approvals {
    app: App,
    chat_id: String,
    turn_id: String,
    sink: Arc<EventSink>,
    /// Where a question is handed to the turn's collector, which publishes
    /// it after the events the agent had already sent — so a screen sees a
    /// call start before it sees the question about it.
    questions: tokio::sync::mpsc::UnboundedSender<AiEvent>,
    redactor: Arc<ChatRedactor>,
    timeout: std::time::Duration,
    cancel: CancellationToken,
}

impl Approvals {
    /// Publish `approval_needed` and wait for the answer, the timeout or the
    /// end of the turn. `None` is the turn having been stopped.
    async fn wait(&self, call_id: &str, tool: &Tool, detail: String) -> Option<Answer> {
        let (tx, rx) = oneshot::channel();
        let state = self.app.state::<TurnState>();
        let question = Question {
            call_id: call_id.to_string(),
            name: tool.name.to_string(),
            title: tool.title.to_string(),
            detail: self.redactor.scrub_values(&detail),
        };
        let event = AiEvent::ApprovalNeeded {
            call_id: question.call_id.clone(),
            name: question.name.clone(),
            title: question.title.clone(),
            detail: question.detail.clone(),
        };
        // On the list before it is published: whoever has heard it finds it.
        state
            .questions
            .lock()
            .entry(self.chat_id.clone())
            .or_default()
            .push(Asked {
                turn_id: self.turn_id.clone(),
                question,
                answer: tx,
            });
        // If the collector has gone, say it directly: a question that is
        // waited for must never go unpublished.
        if let Err(unsent) = self.questions.send(event) {
            self.sink.send(unsent.0);
        }
        let answer = tokio::select! {
            // A dropped sender is nobody saying yes.
            answer = rx => Some(if answer.unwrap_or(false) { Answer::Yes } else { Answer::No }),
            () = tokio::time::sleep(self.timeout) => Some(Answer::Nobody),
            () = self.cancel.cancelled() => None,
        };
        state.take_question(&self.chat_id, call_id);
        answer
    }
}

impl Asker for Approvals {
    fn ask<'a>(
        &'a self,
        call_id: &'a str,
        tool: &'static Tool,
        detail: String,
    ) -> BoxFuture<'a, AppResult<Answer>> {
        Box::pin(async move {
            self.wait(call_id, tool, detail).await.ok_or_else(|| {
                AppError::new(
                    "cancelled",
                    "The user stopped this turn before answering, so nothing was written.",
                )
            })
        })
    }
}

struct Host {
    app: App,
    chat_id: String,
    tools: Vec<&'static Tool>,
    specs: Vec<ToolSpec>,
    settings: Settings,
    caps: Caps,
    redactor: Arc<ChatRedactor>,
    cancel: CancellationToken,
    approvals: Arc<Approvals>,
    /// Tool calls made so far; `max_steps` is a budget of calls.
    used: Mutex<u32>,
    outcomes: Mutex<HashMap<String, CallOutcome>>,
}

impl Host {
    fn outcome(&self, call_id: &str, outcome: CallOutcome) {
        self.outcomes
            .lock()
            .insert(call_id.to_string(), outcome.clone());
    }

    /// Ask the user before touching a device, when they asked to be asked.
    async fn approved(&self, tool: &'static Tool, call: &ToolCall) -> Result<(), ToolOutput> {
        // A tool that writes a record asks for itself, once it knows exactly
        // what it would write; asking here as well would be the same
        // question twice.
        if !self.settings.confirm_reads || !tool.touches_device || tool.asks_first() {
            return Ok(());
        }
        let answer = self
            .approvals
            .wait(&call.id, tool, summarise_input(&call.input))
            .await;
        match answer {
            Some(Answer::Yes) => Ok(()),
            Some(Answer::Nobody) => {
                self.outcome(
                    &call.id,
                    CallOutcome {
                        status: ToolStatus::Denied,
                        summary: "nobody answered".into(),
                        link: None,
                    },
                );
                Err(ToolOutput::error(
                    "Nobody answered the request to run this, so it was not run. Tell the user what you wanted to do and why, and ask them to approve it.",
                ))
            }
            Some(Answer::No) => {
                self.outcome(
                    &call.id,
                    CallOutcome {
                        status: ToolStatus::Denied,
                        summary: "denied by the user".into(),
                        link: None,
                    },
                );
                Err(ToolOutput::error(
                    "The user did not allow this. Do not try it again in another form; ask them what they would like you to do instead.",
                ))
            }
            None => Err(ToolOutput::error(
                "The user stopped this turn before approving it.",
            )),
        }
    }
}

#[async_trait]
impl ToolHost for Host {
    fn tools(&self) -> Vec<ToolSpec> {
        self.specs.clone()
    }

    async fn call(&self, call: &ToolCall, _cancel: &CancellationToken) -> ToolOutput {
        let Some(tool) = self
            .tools
            .iter()
            .copied()
            .find(|tool| tool.name == call.name)
        else {
            return ToolOutput::error(format!("There is no tool called `{}`.", call.name));
        };

        // The step budget counts tool calls, which is what costs time on the
        // network; the model is told to wrap up rather than cut off mid-word.
        {
            let mut used = self.used.lock();
            *used += 1;
            if *used > self.settings.max_steps {
                self.outcome(
                    &call.id,
                    CallOutcome {
                        status: ToolStatus::Error,
                        summary: "step budget used up".into(),
                        link: None,
                    },
                );
                return ToolOutput::error(format!(
                    "This turn has used its budget of {} tool calls, so nothing else was run. \
                     Answer now with what you already know, and say what you did not get to.",
                    self.settings.max_steps
                ));
            }
        }

        if let Err(refusal) = self.approved(tool, call).await {
            return refusal;
        }

        let ctx = ToolCtx::new(
            self.app.clone(),
            tool,
            &self.chat_id,
            &call.id,
            self.redactor.clone(),
            self.caps,
            self.cancel.clone(),
            self.approvals.clone(),
        );
        let outcome = (tool.run)(&ctx, call.input.clone()).await;
        match outcome {
            Ok(ok) => {
                let link = ok.link.or_else(|| ctx.take_link()).filter(Link::plausible);
                self.outcome(
                    &call.id,
                    CallOutcome {
                        // A no from the person is a result the model reads,
                        // and the card says what it was.
                        status: if ok.declined {
                            ToolStatus::Denied
                        } else {
                            ToolStatus::Ok
                        },
                        summary: shape::one_line(&self.redactor.scrub_values(&ok.summary), 120),
                        link: link.clone(),
                    },
                );
                // Belt and braces: the gate redacted every RPC result as it
                // arrived; this catches a value a handler quoted in wording
                // of its own.
                ToolOutput::ok(self.redactor.scrub_values(&ok.content))
            }
            Err(err) => {
                let message = self.redactor.scrub_values(&err.message);
                self.outcome(
                    &call.id,
                    CallOutcome {
                        status: ToolStatus::Error,
                        summary: shape::one_line(&message, 120),
                        link: ctx.take_link().filter(Link::plausible),
                    },
                );
                // A tool that fails is an error result for the model to read
                // and work around, not a failed turn.
                ToolOutput::error(match err.code {
                    "forbidden" => format!(
                        "Refused: {message}\nTell the user exactly this, and what they would have to do themselves."
                    ),
                    "cancelled" => message,
                    _ => format!("That did not work: {message}"),
                })
            }
        }
    }
}

// ------------------------------------------------------------- the runner

#[derive(Deserialize)]
struct SendParams {
    chat_id: String,
    text: String,
    #[serde(default)]
    context: Option<Context>,
}

async fn send(app: &App, params: SendParams) -> AppResult<Value> {
    let text = params.text.trim().to_string();
    if text.is_empty() {
        return Err(AppError::invalid("there is no message to send"));
    }
    let mut chat = chats::get(app, &params.chat_id)?;
    // The passwords Nocturne knows are hidden from the model by their value,
    // and the stand-ins this chat has handed out are kept in the vault with
    // them. Behind the lock neither can be read: a password on a screen would
    // go out as it stands, and `<secret:1>` would come to mean something else
    // than it does further up in the chat.
    if app.vault().is_locked() {
        return Err(AppError::vault_locked());
    }
    let record = match providers::get(app, &chat.provider_id) {
        Ok(record) if record.enabled => record,
        // The chat's provider was deleted or switched off: fall back to the
        // default rather than leaving the chat unusable.
        _ => providers::default_provider(app)?,
    };
    if record.kind != chat.provider_kind && chat.messages > 0 {
        return Err(AppError::conflict(format!(
            "This chat was started with a different kind of model ({:?}), and the two cannot share a conversation. Start a new chat; Nocturne will carry a summary over.",
            chat.provider_kind
        ))
        .with_details(json!({"needs": "new_chat", "chat_id": chat.id})));
    }

    let state = app.state::<TurnState>();
    if let Some(running) = state.running.lock().get(&chat.id) {
        return Err(AppError::conflict(format!(
            "This chat is still answering (turn {}). Wait for it, or stop it with ai.cancel.",
            running.turn_id
        )));
    }

    let turn_id = new_id();
    let cancel = CancellationToken::new();
    state.running.lock().insert(
        chat.id.clone(),
        Running {
            turn_id: turn_id.clone(),
            cancel: cancel.clone(),
        },
    );

    if chat.title.trim().is_empty() {
        chat.title = chats::title_from(&text);
    }
    chat.pending_turn = Some(turn_id.clone());
    chats::append_ui(
        app,
        &mut chat,
        UiMessage {
            turn_id: turn_id.clone(),
            role: UiRole::User,
            at: now_ms(),
            blocks: vec![UiBlock::Text { text: text.clone() }],
            ..UiMessage::default()
        },
    )?;

    let app_for_turn = app.clone();
    let turn = turn_id.clone();
    app.spawn("ai.turn", async move {
        let chat_id = chat.id.clone();
        let outcome = run_turn(
            &app_for_turn,
            chat,
            turn.clone(),
            text,
            params.context.unwrap_or_default(),
            record,
            cancel,
        )
        .await;
        if let Err(err) = outcome {
            let sink = EventSink::new(app_for_turn.clone(), &chat_id, &turn);
            sink.send(AiEvent::Error {
                code: err.code.to_string(),
                message: err.message.clone(),
            });
            sink.send(AiEvent::Done { stop: Stop::End });
            if let Ok(mut chat) = chats::get(&app_for_turn, &chat_id) {
                chat.pending_turn = None;
                // The next turn begins after this number, however this one
                // ended.
                chat.seq = chats::peek_seq(&app_for_turn, &chat_id);
                let _ = chats::append_ui(
                    &app_for_turn,
                    &mut chat,
                    UiMessage {
                        turn_id: turn.clone(),
                        role: UiRole::Assistant,
                        at: now_ms(),
                        blocks: vec![UiBlock::Notice {
                            text: err.message.clone(),
                        }],
                        ..UiMessage::default()
                    },
                );
            }
        }
        app_for_turn
            .state::<TurnState>()
            .running
            .lock()
            .remove(&chat_id);
    });

    Ok(json!({"turn_id": turn_id}))
}

#[allow(clippy::too_many_lines)]
async fn run_turn(
    app: &App,
    mut chat: Chat,
    turn_id: String,
    text: String,
    context: Context,
    record: providers::ProviderRecord,
    cancel: CancellationToken,
) -> AppResult<()> {
    let settings = Settings::read(app);
    let sink = Arc::new(EventSink::new(app.clone(), &chat.id, &turn_id));
    let redactor = Arc::new(ChatRedactor::open(app, &chat.id));
    // Locked since `send` looked, before or while the passwords were learned.
    // What the redactor then does not know it cannot hide.
    if app.vault().is_locked() {
        return Err(AppError::vault_locked());
    }

    let provider = providers::build(app, &record)?;
    let window = record
        .context_window
        .unwrap_or_else(|| provider.context_window());
    let small = small_context(window);
    let caps = settings.caps_for(window);
    let available = tools::available(app, small);
    // The short descriptions for a model the long ones would crowd out.
    let brief = small || tools::describe_briefly(&available, window);
    let specs: Vec<ToolSpec> = available.iter().map(|tool| tool.spec(brief)).collect();

    // The model's own history. A changed prefix (new version, different tool
    // set) invalidates provider-native blocks, so they are dropped and the
    // turns replay as plain text, which every API accepts.
    let mut history = chats::load_context(app, &chat)?;
    let prefix = prefix_hash(&specs);
    if chat.model != record.model || chat.prefix != prefix {
        for message in &mut history {
            message.raw = None;
        }
        chat.model = record.model.clone();
        chat.prefix = prefix;
    }

    let briefing = prompt::briefing(app, &settings, &available, &context, &redactor);
    history.push(Message::user(prompt::user_message(&briefing, &text)));

    let (questions, mut asked) = tokio::sync::mpsc::unbounded_channel::<AiEvent>();
    let host = Host {
        app: app.clone(),
        chat_id: chat.id.clone(),
        tools: available.clone(),
        specs,
        settings: settings.clone(),
        caps,
        redactor: redactor.clone(),
        cancel: cancel.clone(),
        approvals: Arc::new(Approvals {
            app: app.clone(),
            chat_id: chat.id.clone(),
            turn_id: turn_id.clone(),
            sink: sink.clone(),
            questions,
            redactor: redactor.clone(),
            timeout: std::time::Duration::from_secs(settings.approval_timeout_s.max(5) as u64),
            cancel: cancel.clone(),
        }),
        used: Mutex::new(0),
        outcomes: Mutex::new(HashMap::new()),
    };

    let agent = Agent::new(
        provider.clone(),
        AgentConfig {
            // One model call per batch of tool calls, plus the final answer.
            max_steps: settings.max_steps as usize + 2,
            tool_result_chars: caps.chars.max(1_000) * 3,
            ..AgentConfig::default()
        },
    );

    // Wait for a slot first: queueing behind other chats is not time this
    // turn has spent, so the clock starts afterwards.
    let slots = app.state::<TurnState>().slots(&settings);
    let _slot = tokio::select! {
        slot = slots.acquire_owned() => slot.ok(),
        () = cancel.cancelled() => {
            sink.send(AiEvent::Done { stop: Stop::Cancelled });
            chat.pending_turn = None;
            chat.seq = chats::peek_seq(app, &chat.id);
            chats::save(app, &chat)?;
            return Ok(());
        }
    };

    // The turn's own clock. Cancelling is how a timeout ends a turn, so the
    // history stays consistent: in-flight reads finish on their own.
    let timeout_fired = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let watchdog = {
        let cancel = cancel.clone();
        let fired = timeout_fired.clone();
        let seconds = u64::from(settings.turn_timeout_s.max(1));
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(seconds)).await;
            fired.store(true, std::sync::atomic::Ordering::Relaxed);
            cancel.cancel();
        })
    };

    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<AgentEvent>();
    let collector = Collector::new(sink.clone(), &available);
    let run = {
        let host = &host;
        let history = &mut history;
        let cancel = cancel.clone();
        async move {
            let end = agent.run(prompt::SYSTEM, history, host, &tx, &cancel).await;
            drop(tx);
            end
        }
    };
    let translate = async {
        let mut collector = collector;
        loop {
            tokio::select! {
                // The agent's events first: it announced a call before the
                // tool could ask anything about it, and the stream has to
                // say so in that order.
                biased;
                event = rx.recv() => match event {
                    Some(event) => collector.handle(event, &host.outcomes),
                    None => break,
                },
                Some(question) = asked.recv() => sink.send(question),
            }
        }
        collector
    };
    let (end, collector) = tokio::join!(run, translate);
    watchdog.abort();

    let timed_out = timeout_fired.load(std::sync::atomic::Ordering::Relaxed);
    let (stop, closing) = match &end {
        Ok(TurnEnd::Completed) => (Stop::End, None),
        Ok(TurnEnd::OutputLimit) => (Stop::End, None),
        Ok(TurnEnd::StepLimit) => (
            Stop::MaxSteps,
            Some(format!(
                "Stopped after {} tool calls without finishing.",
                settings.max_steps
            )),
        ),
        Ok(TurnEnd::Refused { explanation, .. }) => (
            Stop::Refused,
            Some(
                explanation
                    .clone()
                    .unwrap_or_else(|| "The model declined to answer this.".into()),
            ),
        ),
        Ok(TurnEnd::Cancelled) if timed_out => (
            Stop::Cancelled,
            Some(format!(
                "This turn ran past its time limit of {} seconds and was stopped. Anything already \
                 sent to a device finished on its own.",
                settings.turn_timeout_s
            )),
        ),
        Ok(TurnEnd::Cancelled) => (Stop::Cancelled, Some("Stopped by the user.".into())),
        // The model endpoint itself failed. The turn ends, the chat stays
        // usable, and the user is told in the endpoint's own words.
        Err(_) => (Stop::End, None),
    };
    let failure = match &end {
        Err(err) => {
            let err = AppError::from(err.clone());
            Some(AppError {
                code: err.code,
                message: redactor.scrub_values(&err.message),
                details: None,
            })
        }
        _ => None,
    };
    let used_steps = *host.used.lock();
    let stop = if used_steps > settings.max_steps && stop == Stop::End {
        Stop::MaxSteps
    } else {
        stop
    };

    let mut blocks = collector.blocks;
    if let Some(err) = &failure {
        sink.send(AiEvent::Error {
            code: err.code.to_string(),
            message: err.message.clone(),
        });
        blocks.push(UiBlock::Notice {
            text: err.message.clone(),
        });
    }
    if let Some(text) = &closing {
        sink.send(AiEvent::Notice { text: text.clone() });
        blocks.push(UiBlock::Notice { text: text.clone() });
    }
    if blocks.is_empty() {
        blocks.push(UiBlock::Notice {
            text: "The model answered with nothing at all.".into(),
        });
    }

    redactor.save(app, &chat.id);
    chats::save_context(app, &mut chat, &history, collector.compacted)?;
    // With the answer and not before it: a process killed in between leaves a
    // turn that was interrupted, which the next start says in the chat. The
    // other way round it would leave no answer and not a word about it.
    chat.pending_turn = None;
    chats::append_ui(
        app,
        &mut chat,
        UiMessage {
            turn_id: turn_id.clone(),
            role: UiRole::Assistant,
            at: now_ms(),
            blocks,
            usage: Some(TokenUsage {
                input_tokens: collector.usage.input_tokens,
                output_tokens: collector.usage.output_tokens,
            }),
            ..UiMessage::default()
        },
    )?;
    if collector.usage != Usage::default() {
        let _ = crate::usage::record(app, &record.id, &record.model, &collector.usage);
    }
    sink.send(AiEvent::Done { stop });
    // Last, so the stored number covers every event of the turn: a UI that
    // comes back after a restart can tell whether it missed anything.
    chat.seq = chats::peek_seq(app, &chat.id);
    chats::save(app, &chat)?;
    Ok(())
}

/// A stable fingerprint of the conversation prefix the provider binds to.
fn prefix_hash(specs: &[ToolSpec]) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(prompt::SYSTEM.as_bytes());
    for spec in specs {
        hasher.update(spec.name.as_bytes());
        hasher.update(spec.description.as_bytes());
    }
    hex::encode(&hasher.finalize()[..8])
}

/// Turns the agent's events into `ai.event` and into the message that is kept.
struct Collector {
    sink: Arc<EventSink>,
    titles: HashMap<&'static str, &'static str>,
    blocks: Vec<UiBlock>,
    thinking: String,
    usage: Usage,
    compacted: bool,
}

impl Collector {
    fn new(sink: Arc<EventSink>, tools: &[&'static Tool]) -> Collector {
        Collector {
            sink,
            titles: tools.iter().map(|tool| (tool.name, tool.title)).collect(),
            blocks: Vec::new(),
            thinking: String::new(),
            usage: Usage::default(),
            compacted: false,
        }
    }

    fn flush_thinking(&mut self) {
        let summary = std::mem::take(&mut self.thinking);
        if !summary.trim().is_empty() {
            self.blocks.push(UiBlock::Thinking { summary });
        }
    }

    fn handle(&mut self, event: AgentEvent, outcomes: &Mutex<HashMap<String, CallOutcome>>) {
        match event {
            AgentEvent::Stream { event } => match event {
                StreamEvent::Text { text } => self.sink.send(AiEvent::Text { delta: text }),
                StreamEvent::Thinking { text } => {
                    self.thinking.push_str(&text);
                    self.sink.send(AiEvent::Thinking { delta: text });
                }
                StreamEvent::ToolStart { .. } | StreamEvent::ToolInput { .. } => {}
            },
            AgentEvent::Message { text } => {
                self.flush_thinking();
                if !text.trim().is_empty() {
                    self.blocks.push(UiBlock::Text { text });
                }
            }
            AgentEvent::ToolCall { call } => {
                let title = self
                    .titles
                    .get(call.name.as_str())
                    .copied()
                    .unwrap_or(call.name.as_str())
                    .to_string();
                let input_summary = summarise_input(&call.input);
                self.sink.send(AiEvent::ToolStart {
                    call_id: call.id.clone(),
                    name: call.name.clone(),
                    title: title.clone(),
                    input_summary: input_summary.clone(),
                });
                self.blocks.push(UiBlock::Tool {
                    call_id: call.id,
                    name: call.name,
                    title,
                    status: ToolStatus::Running,
                    input_summary,
                    result_summary: String::new(),
                    link: None,
                });
            }
            AgentEvent::ToolResult { id, output, .. } => {
                let recorded = outcomes.lock().get(&id).cloned();
                let (status, summary, link) = match recorded {
                    Some(outcome) => (outcome.status, outcome.summary, outcome.link),
                    // The agent itself rejected the call (bad arguments, no
                    // such tool): there is no outcome of ours to show.
                    None => (
                        if output.is_error {
                            ToolStatus::Error
                        } else {
                            ToolStatus::Ok
                        },
                        shape::one_line(&output.content, 120),
                        None,
                    ),
                };
                for block in self.blocks.iter_mut().rev() {
                    if let UiBlock::Tool {
                        call_id,
                        status: block_status,
                        result_summary,
                        link: block_link,
                        ..
                    } = block
                        && *call_id == id
                    {
                        *block_status = status;
                        *result_summary = summary.clone();
                        *block_link = link.clone();
                        break;
                    }
                }
                self.sink.send(AiEvent::ToolEnd {
                    call_id: id,
                    status,
                    result_summary: summary,
                    link,
                });
            }
            AgentEvent::Usage { last, .. } => {
                self.usage.add(&last);
                self.sink.send(AiEvent::Usage {
                    input_tokens: last.input_tokens,
                    output_tokens: last.output_tokens,
                });
            }
            AgentEvent::Notice { text } => {
                self.blocks.push(UiBlock::Notice { text: text.clone() });
                self.sink.send(AiEvent::Notice { text });
            }
            AgentEvent::Compacted => {
                self.compacted = true;
                let text = "The earlier part of this conversation was summarised to make room."
                    .to_string();
                self.blocks.push(UiBlock::Notice { text: text.clone() });
                self.sink.send(AiEvent::Notice { text });
            }
        }
    }
}

// ---------------------------------------------------------------- register

#[derive(Deserialize)]
struct ChatParams {
    chat_id: String,
}

#[derive(Deserialize)]
struct ApproveParams {
    chat_id: String,
    call_id: String,
    allow: bool,
}

pub fn register(builder: &mut AppBuilder) {
    let router = &mut builder.router;

    router.add("ai.send", |app: App, params: SendParams| async move {
        send(&app, params).await
    });

    router.add("ai.cancel", |app: App, params: ChatParams| async move {
        let state = app.state::<TurnState>();
        let running = state.running.lock();
        match running.get(&params.chat_id) {
            Some(running) => {
                running.cancel.cancel();
                Ok(json!({"cancelled": true, "turn_id": running.turn_id}))
            }
            None => Ok(json!({"cancelled": false})),
        }
    });

    router.add("ai.approve", |app: App, params: ApproveParams| async move {
        let answer = app
            .state::<TurnState>()
            .take_question(&params.chat_id, &params.call_id);
        match answer {
            Some(tx) => {
                let _ = tx.send(params.allow);
                Ok(json!({"answered": true}))
            }
            None => Err(AppError::not_found(format!(
                "nothing is waiting for approval under `{}` (it may have timed out)",
                params.call_id
            ))),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `ai.chats.get` reads the chat, which names the turn that is running,
    /// and then the questions. A turn can end in between and the next one
    /// ask: a screen that was told both would draw the question under the
    /// wrong answer, and lose it with the next event.
    #[test]
    fn a_turn_is_not_said_to_wait_for_what_the_next_one_asks() {
        let state = TurnState::default();
        let question = Question {
            call_id: "c1".into(),
            name: "run_commands".into(),
            title: "Run commands".into(),
            detail: "show version".into(),
        };
        let (answer, _wait) = oneshot::channel();
        state.questions.lock().insert(
            "chat".into(),
            vec![Asked {
                turn_id: "second".into(),
                question: question.clone(),
                answer,
            }],
        );
        assert_eq!(state.questions("chat", "first"), vec![]);
        assert_eq!(state.questions("chat", "second"), vec![question]);
        assert_eq!(state.questions("another chat", "second"), vec![]);
    }
}
