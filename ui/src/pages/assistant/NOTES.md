# Assistant screen and dock — working notes

Owned paths: `ui/src/pages/assistant/`, `ui/src/app/AssistantDock/`,
`ui/tests/assistant.spec.ts`, `ui/tests/assistant.shots.ts`, and the nullable
corrections in `ui/src/api/types/ai.ts`.

## Shape

```
index.tsx        the screen at /assistant: tabs (Conversation · Models · Usage)
Dock.tsx         what the shell's dock frame renders — the same Conversation
Conversation.tsx the body both of them share: transcript, approvals, composer
chat.ts          useCurrentChat (one selected chat for both), followChat (when a
                 chat is read) and useLiveChat, its hook               (property tested)
stream.ts        what was heard of a running turn, beside what was read  (unit tested)
markup.ts        the little formatting a model's prose needs              (unit tested)
context.ts       what the screen offers the model, as removable chips     (unit tested)
useChats.ts      the chat list, and getting hold of a chat to talk in      (unit tested)
Transcript.tsx   turns, thinking, notices, usage
ToolStep.tsx     one tool call, opened: what ran, what came back, what it may reach
links.ts         where a step's link goes, or that it goes nowhere       (unit tested)
ApprovalCard.tsx the inline Allow / Deny for `approval_needed`           (unit tested)
request.ts       an approval's detail as the lines the engine wrote     (unit tested)
Shown.tsx        text others wrote, with what does not show written out
SettingsTab.tsx  the `isp_access` switch (ISP edition only)
ledger.ts        when it is offered, and what it means                   (unit tested)
Text.tsx         prose, lists and real code blocks
ChatList.tsx     the history rail: find, switch, rename, delete
Providers.tsx    the models this installation can use
ProviderDrawer.tsx  add/edit one, list its models, test it
SecretField.tsx  the write-only API key: Set / Not set, Replace, Clear
Usage.tsx        what the conversations cost, from ai.usage
```

Backend: all 19 `ai.*` methods, the `ai.event` stream, and the two extra
topics the crate added (`ai.chats.changed`, `ai.providers.changed`).

Tests: `ui/tests/assistant.spec.ts` (30, against a real `nocturne-server` —
the free edition, and the ISP edition for the ledger switch — and a real
OpenAI-compatible endpoint served by the test process) and
`ui/tests/assistant.shots.ts` (`pnpm shots`, 21 PNGs a theme into
`tests/shots/assistant/`). Both accept `NOCTURNE_UI_DIST` to skip building the
interface, the way `NOCTURNE_SERVER_BIN` skips cargo.

## Decisions

* **A conversation without a key.** The spec's tests drive the crate with the
  scripted provider; a screen cannot. So the Playwright suite starts a small
  HTTP server of its own that speaks the OpenAI streaming shape, and saves a
  provider of kind `openai` pointing at it. The engine then really streams,
  really calls its tools against the real inventory, really stores the history
  and really publishes `ai.event` — with no network and no key. The same
  server answers the `report_ok` probe that `ai.providers.test` sends, so the
  "can this model use tools" path is exercised both ways.
* **The backend's own sentence for "no model".** `ai.status` says
  `configured: false` but does not carry the sentence that names the three
  ways in. It is `ai.chats.create` that refuses, with `unavailable` and that
  sentence — and an empty installation needs a chat created anyway. So the
  bootstrap's one `ai.chats.create` is both: it opens the first conversation,
  or it hands back the words to show. No probe, no invented copy.
* **The composer explains itself.** With no model the field still takes a
  message; sending shows the backend's sentence and **keeps the text**
  (`DockComposer.onSubmit` returning `false` means "not sent, hold it").
* **A tool result is framed as data.** The step's result sits in its own
  region, `role="group"`, labelled *Data the assistant read — not its own
  words*, with the device marker when the tool opens a session. The backend
  wraps the same text in `<nocturne:data source="…">` before the model sees
  it; this is the screen's half of that distinction. The step also names the
  RPC methods that tool may reach at all (`ai.tools`), which is what makes an
  answer auditable rather than merely plausible.
* **A read never decides what becomes of an event.** The history has a turn
  once it has ended, and the events are all there is of it until then, so
  neither can stand in for the other. `stream.ts` used to ignore an event
  whose number the last read already covered: a read that overtook the socket
  swallowed the question the turn was waiting on, and so did every number a
  restarted engine used again (it stores its count only when a turn ends).
  Now everything heard of the running turn is kept, by number, and thrown away
  when the history holds that turn's message, so the full answer lands exactly
  once. What is kept is as long as what is on the screen, however long nothing
  is read.
* **What is missing is drawn as missing.** A jump in `seq` asks for a read,
  and the hole stays marked until the turn ends: "The port is" and "down" are
  not joined over a lost "not". A turn that was already running when this
  window attached says so instead; both are replaced in full when it ends.
* **A question is asked by two ways.** By its event, and by `approvals` in
  `ai.chats.get`, which has what the running turn is waiting on. Up to the
  number a read was answered at, that list decides which are open; after it,
  the events do. So a reload, a look at another screen, a dock opened again,
  a dropped socket and `events.lagged` all bring the card back, and a
  question answered in another window goes. A message this window sent is
  asked about as well when nothing is heard after it: `ai.send` has a
  connection of its own, and its answer is the only sign of the turn when the
  socket has died and nobody has noticed.
* **One read at a time, unless the connection is a new one.** To a window that
  cannot keep up, `events.lagged` comes at nearly every event. Each used to
  begin the read anew, and only the newest read counts: the window was shown
  nothing for as long as it went on, and asked for the whole chat dozens of
  times. Now what was being read is shown and one more read follows it. That
  first one was asked before the hole, so it does not close it. After a socket
  that was gone it is the other way about: the read in flight went out over
  the connection that died and may not be answered for minutes, so it is given
  up.
* **Any order, not the likely one.** `chat.test.ts` plays the engine, which
  writes and publishes in the order the real one does, and draws the order of
  events, reads, losses and restarts at random from fixed seeds
  (`VITE_SEEDS=20` looks twenty times as far). A socket can be dead there
  without a word, and tool calls are made side by side or refused before they
  begin. It holds at every moment that nothing is shown twice, that the
  running turn is on the screen exactly as far as it has arrived, with a mark
  where some of it is missing, and that a question stays for as long as it
  waits and goes when its end arrives; and at the end, that the screen says
  what the engine does. A change to when the engine stores what belongs in
  there too.
* **The composer is never remounted when the chat changes.** It used to be
  keyed on the chat id; the list refreshing underneath a half-typed message
  threw the message away (and made the end-to-end suite flaky in a way that
  took a trace of every RPC to see). Per-chat state is cleared by hand instead.
* **Creating a chat is single-flight**, for the dock and the screen together,
  and `ensureChat` waits for a create in flight. Pressing Enter right after
  *New chat* must not drop the message in the old conversation, and the first
  message of a session must not open two.
* **From *New chat* on, the next message is for the new one.** `starting` says
  so until the engine has made it. An answer still being written in the old
  one used to hold the composer back: Enter did nothing, the chat changed, and
  the question stood in the field unsent.
* **The running answer and the stored one are one element.** The stored copy
  takes the other's place the moment the turn ends, under the same key and
  with the same parts in the same places. As two elements, a step or a thought
  somebody had just opened closed itself then, and the focus was gone. A
  thought goes by being the second thought, not the fourth block: the engine
  leaves out of what it stores a text of nothing but line breaks.
* **What was typed is not lost.** The field is emptied when Enter is pressed,
  and gets the words back when the chat could not be made or `ai.send`
  refused, above whatever was typed since.
* **A deleted conversation is left.** For the newest one there is, and when it
  was the only one, for a new one. It used to stay open in that case, and
  every message written in it was refused.
* **One chat for the dock and the screen** (`useCurrentChat`), not persisted:
  coming back opens the most recent conversation, which is what the chat list
  already means.
* Context comes from the route and from `pages/terminal/assistant.ts`, which
  the Terminal screen already fills on *Explain this*. Reading another page's
  store is not where this belongs; when the shell grows the shared "Ask the
  assistant" button, that store moves to `app/` and only one import changes.

## What the backend made awkward

* **A tool result is a 120-character summary and nothing else.** The step can
  say *what* ran and *what came back in one line*, but an engineer auditing an
  answer wants the rows. The full result exists (it is what went to the
  model, redacted); a method that returned it for a `call_id` would make the
  transcript genuinely auditable. Related: there is no timing on a tool call,
  so the spec's "Ran `show ip route` on CORE-SW1 · 0.8 s" cannot be drawn —
  the step shows no duration rather than inventing one.
* **`ai.status` does not carry the "no model" sentence** (see above), and the
  sentence it is in says "Settings → AI" while this build puts the models on
  the Assistant screen's Models tab. It is shown verbatim all the same, with
  the three doors directly under it.
* `ProviderEntry.effort`, `.context_window`, `.max_output_tokens`,
  `Chat.pending_turn` and `ModelInfo.context_window` / `.max_output` are
  serialised as `null`, not omitted; `ui/src/api/types/ai.ts` said `?:`. The
  types now say `?: T | null`. That is the only change made to that file.

## The engine's newest tools (third batch)

Files: `SettingsTab.tsx` + `ledger.ts` (the `isp_access` switch), `request.ts`
(an approval's lines), `links.ts` (where a step's link goes), and changes to
`ApprovalCard.tsx`, `ToolStep.tsx`, `index.tsx`; `Shown.tsx` came with the
review. Tests: `ledger.test.ts`, `request.test.ts`, `links.test.ts`,
`ApprovalCard.test.tsx`; twelve more end-to-end cases in
`tests/assistant.spec.ts` (24 in all) and two more shots tests (eleven more
pictures a theme). Both e2e files take `NOCTURNE_ISP_SERVER_BIN` for the ISP edition the
way `NOCTURNE_SERVER_BIN` stands in for the free one, and
`NOCTURNE_WIRE_SHAPES` to append every `ai.event` and a few answers to a file.

* **The ledger switch is a tab of its own, in the ISP edition only.** Nothing
  in the interface showed the `assistant` settings section: the Settings
  screen lists an `assistant` section that needs `ai.providers` (a method
  that does not exist) and has no body. So the switch lives on this screen,
  under *Settings*, offered when `app.methods` has `isp.summary`,
  `settings.get` and `settings.set`. In the free edition the key exists,
  false and inert, and the tab is not there; `?tab=settings` opens the
  conversation.
* **Off is nothing, not "counts and money".** `docs/dev/features/isp.md` and
  this batch's brief say the assistant sees counts and money with the switch
  off. The engine does not: with it off, `ai.tools` in the ISP edition lists
  60 tools and none of the ledger's, and the gate refuses all five ledger
  reads, `isp.summary` among them (`tools/mod.rs`, `available` and `rpc`).
  The words say what the engine does; `assistant.md` agrees with them. What
  the ledger wrote in the audit trail is held back from every tool under
  either setting (the engine's `tools/ledger.rs`), and the *never sent* line
  says so, with the reasons typed for a change.
* **Turning it on asks once and names the default model**: names, plans and
  balances go to whichever model a conversation uses, which may be outside
  the building. Turning it off does not ask. The switch shows what the
  engine stored, never what was clicked, and the line under it is read from
  `ai.tools`, so it shows what the engine offers rather than what the switch
  was asked to do (a 16k model is offered none of the ledger's tools even
  with it on, and the line says so). Before `ai.status` has answered, or when
  it could not be read, the line speaks of no model at all. One change at a
  time: the switch is `aria-disabled`, not `disabled`, while a change is on
  its way, because a disabled control drops the keyboard's focus to the
  page. A change is said to be saved only when the engine's answer holds it;
  a refused one is an alert under the switch.
* **An approval's request is quoted, line by line.** The engine keeps an
  alert's title, a prefix's name and a note each on one line, so that none
  can add a line to the question. A narrow frame undid that by wrapping: in
  the dock, half of a hostile title began a line at the frame's edge and
  read like a line of the question. Each line the engine wrote is now its
  own block, numbered in a gutter (CSS counters, so the numbers are not in
  the text and a screen reader is not given them), and a wrapped part hangs
  two columns deeper than its line's own text with no number. The frame has
  its own ground and face; the card's words and buttons stay outside it.
* **A long request scrolls in its frame, and says so.** The frame is capped
  (`min(36vh, 320px)`, which keeps the whole card inside the dock at
  1280×720) and is a keyboard stop only when it scrolls. A cut-off list was
  silent, so a person could allow sixteen ranges having seen ten: the card
  now says "More of the request is below" until the last line has been in
  view, then "That is the whole request."
* **What does not show is written out.** A control character, a line or
  paragraph separator, and a direction mark or override change how a line
  reads without being seen (an override, U+202E, before `gifnoc-gninnur wohs`
  makes it read as `show running-config`). The engine keeps them
  out of what others wrote into a question about a write, but a read's one
  line of arguments and every step's summaries are the model's text and keep
  them: `Shown.tsx` writes each out where it stands as its code point
  (`U+202E`), boxed in the warning colour.
* **One card, one answer.** The engine takes the first answer and has
  forgotten the question by the second, which would come back as a failure
  and read as though the first had not counted. An answer that did not reach
  the engine can be given again. When the card goes, the focus goes back to
  where it came into the card from, not to the top of the page.
* **A step links only where there is somewhere to go.** A step without a
  `link` shows none. A `job` link opens `/ops/jobs?job=<id>` where the build
  has the operations screen and its Jobs tab; elsewhere the job's id is a
  fact of the step, no longer an "Open the job" that could not be followed.
  An alert link says *Open the alerts*: alerts have no page of their own.
  Ids are encoded into routes.
* The new tools (`qos_status`, `top_talkers`, `list_snippets`) needed nothing
  of their own: they are steps like every other. A test drives the end to end
  case with a provider that has a window: with none configured the engine
  assumes 16 000 tokens for an endpoint on this machine and offers only the
  ten core tools, and the newest tools are not among them.

What the backend (or the shell) made awkward this time:

* `DockTranscript` (`app/AssistantDock`, not this slice) follows the end only
  while the reader is within 32px of it, and decided that from the scroll
  event of its own follow, which is reported a frame later. A card grows a
  second time a moment after it appears (by 37px, when `ai.tools` answers and
  the card can say what the tool may reach), and when that landed first the
  follow read as the reader leaving the end: the buttons were left under the
  fold, in the shots of both themes and in two of fifteen runs of the
  longest end-to-end case. It now judges a scroll against the height it
  last measured as well as the live one (the one change made outside this
  slice). The end-to-end case *keeps to the end when more arrives before
  its own scroll has been reported* opens two steps at the end of a
  conversation in consecutive frames, which fails every time without the
  change. The card also measures before its first paint (`useLayoutEffect`)
  so it appears at its final size.
  There was one more order, met once in some thousand cards: one card goes,
  the browser moves the view up into what is left, and the next card is there
  before a frame has reported either. The browser's own scroll then came first
  and passed for the reader's. `DockTranscript` now finds the end again at
  every change of what is in it, before anything else can happen, and when the
  room for it changes (the message field grows as one types). The third card
  only overflowed because of a second mistake: when the chat was slow to be
  read, the window that had sent the message was told that the answer "was
  already being written", which took the room.
  And whoever had scrolled up to read was not told at all that a question
  waited below, until the turn gave up on it: `waiting` now puts a line
  between the transcript and the message field, "The assistant is waiting for
  you", with a button that goes there.
* A step's summary in a narrow step was cut mid-word ("flow collector not
  lister"): a flex container draws no ellipsis for its own text. It is in a
  box of its own now and ends in one.

## What was changed after looking at the screenshots

* Bullet and numbered lists had no markers at all (`base.css` resets
  `list-style`); a model's findings read as an unlabelled block.
* "0 in · 0 out" showed under a turn that had not reported any tokens yet.
* The "this answer was already being written" notice appeared on turns the
  window had in fact seen from the first event: `partial` now comes from
  `chat.pending_turn` at a read that could have missed something, not from
  "this window did not send it".
* Two *New chat* buttons, one in the rail and one in the toolbar; the rail's
  went, since the toolbar's is the screen's one primary action.
* The setup card's prose was 54ch wide while its three doors ran the full
  width of the screen; the whole card is now one 660px column.
* The period picker on Usage was 920px wide.
* The preset grid pushed the configured models off the top of the screen; it
  is collapsible and starts closed once there is a model. The *Add* buttons
  sat at different heights depending on whether a preset had a note.
* The dock's hint line wrapped to three lines at 380px; in the dock it is now
  the model and the provider, and nothing else.
* At 1280 with the dock open the chat rail and the transcript were fighting
  over 680px. A named container query (`assistantpage`) stands the rail down —
  and it had to be the last rule in the file to beat `.rail`'s own `display`.
* `ai.usage` was being refetched for ever: `since` was recomputed on every
  render and it is part of the query key.
