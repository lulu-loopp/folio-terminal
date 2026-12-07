//! **The grant card: Allow · Deny · Always allow** (V6a; 0.5.0 T-05-CARD; C5,
//! `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md` §5, "the note" below).
//!
//! Folio's own question, in today's card family: the update card's chassis
//! ([`crate::update_card::Paint`], [`crate::update_card::Verbs`], laid out by
//! `restore::update_card_layout`), with three answers of its own and a fourth verb that is only
//! the `×` and `Escape` — *put away*. What a card asks, its queue and its one-use answers are the
//! domain's ([`bt_workbench::grant`]); the *Always allow* it records is `grants.json`'s owner's
//! ([`crate::grant_records::GrantStore`]). This module joins them, and holds the one seam the tool
//! face calls ([`GrantDesk::ask_grant`]): a request in, one answer out, exactly once.
//!
//! **The card's rules** — the owner's packet for 0.5.0, Q2, *assumed* until he rules (recorded in
//! the note's §5 as "assumed (packet Q2), 2026-12-04"):
//!
//! - **No default answer** ([`GrantVerb`]'s [`Verbs::recommended`] is `None`): no verb is drawn in
//!   the accent, the ring is not lit when the card rises, and `Enter` presses nothing until a key
//!   has lit it — so a return key already on its way, typed into a terminal, answers nothing.
//! - **`Escape` and the `×` put it away** ([`GrantVerb::PutAway`]): the request keeps waiting and
//!   the asker hears nothing; it is never a Deny. While every question an agent asked is put away,
//!   its pane says the agent is waiting and offers *Show*, which brings the oldest back in its
//!   place ([`GrantDesk::reopen_grant`]); that strip has no `×` and takes no `Escape`.
//! - **Always allow only while it can be kept**: when `grants.json` is refused the strip does not
//!   offer it and a press already on its way records nothing ([`GrantStore::keeps_grants`]).
//! - **Every question is answered once, even at the end**: a window that closes answers its
//!   agents' questions *no longer asked* as it lets go, and the process's end answers every one
//!   still waiting ([`GrantDesk::end_every_grant_ask`]).
//! - **The card takes no focus**: nothing here moves a window's focus or its keyboard. Raising a
//!   card is [`GrantDesk::ask_grant`], which touches no window at all.
//! - **Arrival order, one card at a time** ([`GrantDesk::grant_strip_of`]): each pane shows its
//!   own agent's oldest question, with *n more* when more of its questions wait behind it.
//! - **Gone with its asker** ([`GrantDesk::settle_gone`]): a session that ended, a child that was
//!   replaced, a run that ended — each card reads *No longer asked*, its asker hears so, and no
//!   *Always allow* can be recorded on it.
//!
//! The card has two parts: **Folio's statement** of who asks for what (the heading, and for a write
//! the record it runs), and **the agent's reason**, marked as the agent's words. A `card_ask` is the
//! agent's own question and is never one of these.
//!
//! **Where it stands** (the coordinator's ruling, 2026-12-04: option A; B open under D-8): a
//! **strip** in the window — the house's notice band, at the top of the asking agent's own pane
//! ([`GrantStrip`], drawn and pressed by `runtime::attention`). Pointer only: the strip never holds
//! the keyboard, so `Enter` goes on reaching the shell and answers nothing, and `Escape` reaches
//! it only through the notice band's own rung (puts it away). The tool face's wire (ticket 17),
//! the door's admission and revoke's reach (ticket 22) are theirs.

use std::collections::HashMap;

use bt_workbench::grant::{
    Answered, AskId, AskShows, GrantAsks, GrantChoice, GrantRequest, NotAnswered, Operation,
    OperationClass, Requester,
};
use bt_workbench::session::SessionId;

use crate::grant_records::GrantStore;
use crate::i18n::Text;
use crate::notice::NoticeVerb;
use crate::update_card::{Paint, Verbs};

/// **A button on the grant card**, and the one verb no button carries.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GrantVerb {
    /// This operation, once.
    Allow,
    Deny,
    /// This operation, and every later one keyed as it is, until revoked.
    AlwaysAllow,
    /// The `×` and `Escape`: the card is put away and the request keeps waiting. Never drawn.
    PutAway,
}

impl Verbs for GrantVerb {
    fn text(self) -> &'static str {
        match self {
            Self::Allow => Text::GrantCardAllow,
            Self::Deny => Text::GrantCardDeny,
            Self::AlwaysAllow => Text::GrantCardAlwaysAllow,
            // Never drawn; the update card's *Later*, as the copy-back card's *Not now* is.
            Self::PutAway => Text::UpdateCardLater,
        }
        .text()
    }

    /// **None**: the card has no default answer (packet Q2), so nothing is drawn in the accent and
    /// `Enter` answers nothing until a key has lit the ring.
    fn recommended(_verbs: &[Self]) -> Option<Self> {
        None
    }

    /// Put away: the request keeps waiting (packet Q2) — not a Deny.
    fn put_away() -> Self {
        Self::PutAway
    }
}

impl GrantVerb {
    /// The answer a verb gives, `None` for putting the card away.
    const fn choice(self) -> Option<GrantChoice> {
        match self {
            Self::Allow => Some(GrantChoice::Allow),
            Self::Deny => Some(GrantChoice::Deny),
            Self::AlwaysAllow => Some(GrantChoice::AlwaysAllow),
            Self::PutAway => None,
        }
    }

    /// The verb drawn for an answer the card offers.
    const fn of(choice: GrantChoice) -> Self {
        match choice {
            GrantChoice::Allow => Self::Allow,
            GrantChoice::Deny => Self::Deny,
            GrantChoice::AlwaysAllow => Self::AlwaysAllow,
        }
    }
}

/// **What the card says**: Folio's statement as the heading; under it, for a write, the record it
/// runs, then the agent's reason as the agent's words; and the answers the card offers, Allow
/// first. A card no longer asked says so under its statement and offers nothing but its `×`.
#[must_use]
pub(crate) fn grant_paint(request: &GrantRequest, shows: AskShows) -> Paint<GrantVerb> {
    let agent = agent_named(request.requester());
    let resource = request.resource().label();
    let statement = match request.operation().class() {
        OperationClass::Read => Text::GrantCardAsksRead,
        OperationClass::Operate => Text::GrantCardAsksOperate,
        OperationClass::Write => Text::GrantCardAsksWrite,
    }
    .text()
    .replace("{agent}", &agent)
    .replace("{resource}", resource);
    let (detail, verbs) = match shows {
        AskShows::NoLongerAsked => (
            Some(Text::GrantCardNoLongerAsked.text().to_owned()),
            Vec::new(),
        ),
        AskShows::Asking => {
            let record = match request.operation() {
                Operation::Write(record) => Some(record_line(record)),
                Operation::Read | Operation::Operate => None,
            };
            let reason = request.reason().map(|reason| {
                Text::GrantCardReason
                    .text()
                    .replace("{agent}", &agent)
                    .replace("{reason}", reason)
            });
            let parts: Vec<String> = record.into_iter().chain(reason).collect();
            (
                (!parts.is_empty()).then(|| parts.join(" ")),
                request
                    .grant_choices()
                    .into_iter()
                    .map(GrantVerb::of)
                    .collect(),
            )
        }
    };
    Paint {
        heading: Some(statement),
        bar: None,
        detail,
        folder: None,
        verbs,
    }
}

/// **What one pane's grant strip says** (option A, 2026-12-04): the question it shows, as one
/// line, the verbs it offers, and the record its `⌄` opens.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct GrantStrip {
    /// The ask the strip shows, which its verbs answer.
    pub(crate) id: AskId,
    /// Folio's statement; for a write, the record collapsed to one line; *No longer asked* when
    /// its asker went; and *n more* when more of the same agent's questions wait behind it.
    pub(crate) sentence: String,
    /// `⌄` — offered by the row when there is a record or a reason to open, or an answer the row
    /// had no room for — then the answers in the card's order; nothing on a strip no longer
    /// asked, which offers only its `×`; *Show* on the strip that only says the agent waits.
    pub(crate) verbs: Vec<NoticeVerb>,
    /// What the `⌄` opens: the write's target and each argument by name, then the agent's reason
    /// as the agent's words.
    pub(crate) record: Vec<String>,
    /// **Every question the agent asked was put away**: the strip only says the agent is waiting,
    /// offers *Show* — the person's way back to the oldest of them — and wears no `×`, because
    /// there is nothing left to put away (the fix round of 2026-12-04).
    pub(crate) put_away: bool,
    /// **A proposal's picture** (0.5.0 T-05-BROWSER-TOOLS): a `browser_propose` card's record
    /// names its own call and the digest of the picture it froze, and the record panel draws that
    /// call's picture, the element outlined; the panel is open the moment the strip rises, and the
    /// card's *Allow* is offered only while the picture is drawn.
    pub(crate) picture: Option<ProposalShown>,
}

/// **Which proposal's picture a card shows** (0.5.0 T-05-BROWSER-TOOLS; the rework of Codex's
/// review, P1-4): the call the record is for — as the record writes it — and the digest of the
/// picture it froze. A picture is found by both, never by its pixels.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ProposalShown {
    pub(crate) operation: String,
    pub(crate) digest: String,
}

/// **The record a window has open under a grant strip** (the fix round of 2026-12-04): whose card
/// it is, the page shown, and the record's lines as last wrapped — with the width and the type
/// size they were wrapped at, so a record is wrapped again only when the pane or the scale moves.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct GrantRecordView {
    pub(crate) id: AskId,
    pub(crate) page: usize,
    pub(crate) wrapped: Option<WrappedRecord>,
}

/// A record's lines and what they were wrapped at: the width and the type size, as their bits.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WrappedRecord {
    pub(crate) at: (u32, u32),
    pub(crate) lines: Vec<String>,
}

impl GrantRecordView {
    /// A record just opened on card `id`, at its first page.
    #[must_use]
    pub(crate) fn opened(id: AskId) -> Self {
        Self {
            id,
            page: 0,
            wrapped: None,
        }
    }
}

/// **The strip for one ask**, with `behind` more of the same agent's questions waiting.
#[must_use]
pub(crate) fn grant_strip(
    id: AskId,
    request: &GrantRequest,
    shows: AskShows,
    behind: usize,
) -> GrantStrip {
    let paint = grant_paint(request, shows);
    let mut sentence = paint.heading.unwrap_or_default();
    let mut record = Vec::new();
    let mut verbs = Vec::new();
    match shows {
        AskShows::NoLongerAsked => {
            sentence.push_str(" · ");
            sentence.push_str(Text::GrantCardNoLongerAsked.text());
        }
        AskShows::Asking => {
            if let Operation::Write(written) = request.operation() {
                sentence.push_str(" · ");
                sentence.push_str(&record_line(written));
                record.push(written.target().to_owned());
                record.extend(
                    written
                        .effect()
                        .iter()
                        .map(|(name, value)| format!("{name}: {value}")),
                );
            }
            if let Some(reason) = request.reason() {
                record.push(
                    Text::GrantCardReason
                        .text()
                        .replace("{agent}", &agent_named(request.requester()))
                        .replace("{reason}", reason),
                );
            }
            // Always on the list: the row offers it while it has something to open — the record,
            // or an answer a narrow row had no room for (`notice::NoticeDrops::ByRank`).
            verbs.push(NoticeVerb::GrantRecord);
            verbs.extend(paint.verbs.into_iter().map(NoticeVerb::Grant));
        }
    }
    if behind > 0 {
        sentence.push_str(" · ");
        sentence.push_str(
            &Text::GrantStripMore
                .text()
                .replace("{n}", &behind.to_string()),
        );
    }
    let picture = match (shows, request.operation()) {
        (AskShows::Asking, Operation::Write(written)) if written.tool() == "browser_propose" => {
            written
                .revisions()
                .iter()
                .find(|(name, _)| name == "picture")
                .map(|(_, digest)| ProposalShown {
                    operation: written.operation().to_owned(),
                    digest: digest.clone(),
                })
        }
        _ => None,
    };
    GrantStrip {
        id,
        sentence,
        verbs,
        record,
        put_away: false,
        picture,
    }
}

/// **The strip a pane wears while every question its agent asked is put away** (the fix round of
/// 2026-12-04): `{agent} is waiting for your answer`, with *n more* past the first of the `count`,
/// and one verb, *Show*, which brings the oldest of them back in its place. `id` is that oldest.
#[must_use]
pub(crate) fn grant_reminder_strip(id: AskId, request: &GrantRequest, count: usize) -> GrantStrip {
    let mut sentence = Text::GrantStripWaiting
        .text()
        .replace("{agent}", &agent_named(request.requester()));
    if count > 1 {
        sentence.push_str(" · ");
        sentence.push_str(
            &Text::GrantStripMore
                .text()
                .replace("{n}", &(count - 1).to_string()),
        );
    }
    GrantStrip {
        id,
        sentence,
        verbs: vec![NoticeVerb::GrantReopen],
        record: Vec::new(),
        put_away: true,
        picture: None,
    }
}

/// **The agent as the card names it**: its product's name when this build knows the program, the
/// program as its hook named it otherwise, and *An agent* when no program is established.
fn agent_named(requester: &Requester) -> String {
    agent_named_by(requester.program())
}

/// **The agent as a card names it, from the program its hook named** — [`agent_named`]'s answer
/// for a question that is not a grant request (`card_ask`'s strip, [`crate::question_card`]).
pub(crate) fn agent_named_by(program: Option<&bt_workbench::grant::ProgramName>) -> String {
    match program {
        Some(program) => {
            let name: &str = match crate::agent_resume::vendor(program.as_str()) {
                Some(vendor) => vendor.title,
                None => program.as_str(),
            };
            name.to_owned()
        }
        None => Text::GrantCardAnAgent.text().to_owned(),
    }
}

/// **A write's record, as the card shows it**: what it writes to, then every argument that bears
/// on the effect by name — the record itself, which is what runs (C5 finding 3). Each tool's own
/// layout of its record is its ticket's (the connectors', the browser's).
fn record_line(record: &bt_workbench::grant::ExecutionRecord) -> String {
    let mut line = record.target().to_owned();
    for (name, value) in record.effect() {
        line.push_str(&format!(" · {name}: {value}"));
    }
    line
}

/// **What the asker hears**, once per ask: the grant door's own answer type, so the reply the desk
/// hands back is what `ToolFace::grant_answered` takes — Allow and *Always allow* each carry the
/// one consent, spent where the call runs.
pub(crate) use bt_workbench::tool_face::grant_door::GrantAnswer as GrantReply;

/// Where one ask's answer goes.
type ReplyRoad = Box<dyn FnOnce(GrantReply)>;

/// **The grant cards of the process, and where each answer goes** — one object per card, across
/// every window (V5's identity rule): answered in one, gone from every other. Out of `Runtime`; the
/// application holds it.
#[derive(Default)]
pub(crate) struct GrantDesk {
    asks: GrantAsks,
    roads: HashMap<AskId, ReplyRoad>,
}

impl GrantDesk {
    /// **The seam the tool face calls** (tickets 17 and 22): `request` joins the queue behind every
    /// card already waiting, and `reply` is called exactly once — with the person's answer, or with
    /// [`GrantReply::NoLongerAsked`] when the asker withdraws or goes. Nothing here touches a
    /// window, its focus or its keyboard.
    pub(crate) fn ask_grant(
        &mut self,
        request: GrantRequest,
        reply: impl FnOnce(GrantReply) + 'static,
    ) -> AskId {
        let id = self.asks.ask_grant(request);
        self.roads.insert(id, Box::new(reply));
        id
    }

    /// **The strip `session`'s pane wears**: that agent's oldest question not put away (or one
    /// no longer asked), with how many more of its questions wait; while every one of them was put
    /// away, the reminder that brings the oldest back ([`grant_reminder_strip`]); `None` when it
    /// has asked nothing. `keeps` is whether *Always allow* can be kept
    /// ([`GrantStore::keeps_grants`]): when it cannot, the strip does not offer it.
    pub(crate) fn grant_strip_of(&self, session: SessionId, keeps: bool) -> Option<GrantStrip> {
        let Some((id, request, shows)) = self.asks.shown_ask_of(session) else {
            let (id, request, count) = self.asks.folded_of(session)?;
            return Some(grant_reminder_strip(id, request, count));
        };
        let mut strip = grant_strip(id, request, shows, self.asks.waiting_behind(session, id));
        if !keeps {
            strip
                .verbs
                .retain(|verb| *verb != NoticeVerb::Grant(GrantVerb::AlwaysAllow));
        }
        Some(strip)
    }

    /// **The request the card `session`'s pane shows asks**, as the door composed it.
    #[cfg(test)]
    pub(crate) fn shown_request_of(&self, session: SessionId) -> Option<&GrantRequest> {
        self.asks
            .shown_ask_of(session)
            .map(|(_, request, _)| request)
    }

    /// **The oldest question `session` put away, shown again** in its own place in the queue. Its
    /// asker hears nothing. Answers the ask raised.
    pub(crate) fn reopen_grant(&mut self, session: SessionId) -> Option<AskId> {
        self.asks.raise_oldest_folded_of(session)
    }

    /// **The process is going**: every question still waiting ends, and each asker hears
    /// [`GrantReply::NoLongerAsked`] once, in the order they asked — before the transport that
    /// carries the replies is taken down. Answers the asks ended.
    pub(crate) fn end_every_grant_ask(&mut self) -> Vec<AskId> {
        let ended = self.asks.end_every_ask();
        for id in &ended {
            self.reply(*id, GrantReply::NoLongerAsked(*id));
        }
        // An ask no longer asked heard so when it ended; nothing is owed on what is left.
        self.roads.clear();
        ended
    }

    /// How many questions wait for an answer, put away or not.
    #[cfg(test)]
    pub(crate) fn pending_grants(&self) -> usize {
        self.asks.pending_count()
    }

    /// **Every card no longer asked whose pane is gone, retired**: `seen` answers whether a
    /// session still has a pane to show it in (the registry's word). Its asker heard already.
    pub(crate) fn retire_unseen_grants(&mut self, seen: impl Fn(SessionId) -> bool) -> Vec<AskId> {
        self.asks.retire_unseen(seen)
    }

    /// **The asker withdrew its question**: the card reads *No longer asked* and the asker hears
    /// so. Answers whether it was waiting.
    pub(crate) fn withdraw_grant_ask(&mut self, id: AskId) -> bool {
        if !self.asks.withdraw_ask(id) {
            return false;
        }
        self.reply(id, GrantReply::NoLongerAsked(id));
        true
    }

    /// **Every card whose asker is no longer live is taken away unanswered** (packet Q2; Q37):
    /// `live` answers whether a requester's session, child and run are still the running ones (the
    /// session registry's word, [`asker_is_live`]). Each such asker hears
    /// [`GrantReply::NoLongerAsked`]. Answers the asks it ended.
    pub(crate) fn settle_gone(&mut self, live: impl Fn(&Requester) -> bool) -> Vec<AskId> {
        let ended = self.asks.end_asks_unless(live);
        for id in &ended {
            self.reply(*id, GrantReply::NoLongerAsked(*id));
        }
        ended
    }

    /// **A press on the card**, wherever it is shown: `verb` on ask `id`. The asks are settled
    /// against `live` first, so a card whose asker went answers nothing and records nothing. Put
    /// away folds the card (or retires one no longer asked); an answer is taken once and its asker
    /// hears it. An *Always allow* is taken only while `store` keeps grants, and its row rides
    /// with the answer: the face keeps it once the call stands again at the door (its caller, its
    /// root, its consent), never here. Answers whether the card changed.
    pub(crate) fn press_grant_verb(
        &mut self,
        id: AskId,
        verb: GrantVerb,
        live: impl Fn(&Requester) -> bool,
        store: &GrantStore,
    ) -> bool {
        let _ = self.settle_gone(live);
        let Some(choice) = verb.choice() else {
            return self.asks.fold_grant_card(id);
        };
        // A grant that cannot be kept is not offered, so it is not taken either: a press already
        // on its way when `grants.json` stopped reading answers nothing.
        if verb == GrantVerb::AlwaysAllow && !store.keeps_grants() {
            return false;
        }
        match self.asks.answer_grant(id, choice) {
            Ok(Answered::Allowed(consent)) => self.reply(id, GrantReply::Allowed(consent)),
            Ok(Answered::Denied) => self.reply(id, GrantReply::Denied(id)),
            Ok(Answered::AlwaysAllowed(consent, record)) => {
                self.reply(id, GrantReply::AlwaysAllowed(consent, record));
            }
            Err(NotAnswered::NotAsked | NotAnswered::NoLongerAsked | NotAnswered::NotOffered) => {
                return false;
            }
        }
        true
    }

    /// The asker's road, called once and gone.
    fn reply(&mut self, id: AskId, reply: GrantReply) {
        if let Some(road) = self.roads.remove(&id) {
            road(reply);
        }
    }
}

/// **Whether a requester is still the running asker**: its session's current child is the one it
/// names, and that child's open run is the one it names (C1; the session registry).
pub(crate) fn asker_is_live(registry: &crate::SessionRegistry, requester: &Requester) -> bool {
    registry.run(requester.session(), requester.incarnation()) == Some(requester.run())
}

#[cfg(test)]
#[path = "grant_card_tests.rs"]
pub(crate) mod grant_card_tests;
