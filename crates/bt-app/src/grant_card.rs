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
//!   the asker hears nothing; it is never a Deny.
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
    Answered, AskId, AskShows, Consent, GrantAsks, GrantChoice, GrantRequest, NotAnswered,
    Operation, OperationClass, Requester,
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
    /// `⌄` when there is a record or a reason to open, then the answers in the card's order;
    /// nothing on a strip no longer asked, which offers only its `×`.
    pub(crate) verbs: Vec<NoticeVerb>,
    /// What the `⌄` opens: the write's target and each argument by name, then the agent's reason
    /// as the agent's words.
    pub(crate) record: Vec<String>,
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
            if !record.is_empty() {
                verbs.push(NoticeVerb::GrantRecord);
            }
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
    GrantStrip {
        id,
        sentence,
        verbs,
        record,
    }
}

/// **The agent as the card names it**: its product's name when this build knows the program, the
/// program as its hook named it otherwise, and *An agent* when no program is established.
fn agent_named(requester: &Requester) -> String {
    match requester.program() {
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

/// **What the asker hears**, once per ask.
#[derive(Debug)]
#[allow(
    dead_code,
    reason = "T-05-GRANT-DOOR until 2027-01-31: the grant door (ticket 22) spends the consent where the call runs"
)]
pub(crate) enum GrantReply {
    /// Allow: this operation, once, spent where the call runs.
    Allowed(Consent),
    Denied,
    /// *Always allow*: this operation, and the row handed to `grants.json`'s owner.
    AlwaysAllowed(Consent),
    /// The card went unanswered: its asker withdrew or went.
    NoLongerAsked,
}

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
    #[allow(
        dead_code,
        reason = "T-05-GRANT-DOOR until 2027-01-31: the grant door (ticket 22) asks through this \
                  seam once the tool face (ticket 17) carries a call to it"
    )]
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
    /// no longer asked), with how many more of its questions wait; `None` when it has none to show.
    pub(crate) fn grant_strip_of(&self, session: SessionId) -> Option<GrantStrip> {
        let (id, request, shows) = self.asks.shown_ask_of(session)?;
        Some(grant_strip(
            id,
            request,
            shows,
            self.asks.waiting_behind(session, id),
        ))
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
    #[allow(
        dead_code,
        reason = "T-05-GRANT-DOOR until 2027-01-31: a withdrawal reaches the desk from the tool \
                  face's cancellation, which the grant door carries"
    )]
    pub(crate) fn withdraw_grant_ask(&mut self, id: AskId) -> bool {
        if !self.asks.withdraw_ask(id) {
            return false;
        }
        self.reply(id, GrantReply::NoLongerAsked);
        true
    }

    /// **Every card whose asker is no longer live is taken away unanswered** (packet Q2; Q37):
    /// `live` answers whether a requester's session, child and run are still the running ones (the
    /// session registry's word, [`asker_is_live`]). Each such asker hears
    /// [`GrantReply::NoLongerAsked`]. Answers the asks it ended.
    pub(crate) fn settle_gone(&mut self, live: impl Fn(&Requester) -> bool) -> Vec<AskId> {
        let ended = self.asks.end_asks_unless(live);
        for id in &ended {
            self.reply(*id, GrantReply::NoLongerAsked);
        }
        ended
    }

    /// **A press on the card**, wherever it is shown: `verb` on ask `id`. The asks are settled
    /// against `live` first, so a card whose asker went answers nothing and records nothing. Put
    /// away folds the card (or retires one no longer asked); an answer is taken once, its asker
    /// hears it, and an *Always allow* hands its row to `store` with `granted_at` (seconds since
    /// 1970). Answers whether the card changed.
    pub(crate) fn press_grant_verb(
        &mut self,
        id: AskId,
        verb: GrantVerb,
        live: impl Fn(&Requester) -> bool,
        store: &mut GrantStore,
        granted_at: u64,
    ) -> bool {
        let _ = self.settle_gone(live);
        let Some(choice) = verb.choice() else {
            return self.asks.fold_grant_card(id);
        };
        match self.asks.answer_grant(id, choice) {
            Ok(Answered::Allowed(consent)) => self.reply(id, GrantReply::Allowed(consent)),
            Ok(Answered::Denied) => self.reply(id, GrantReply::Denied),
            Ok(Answered::AlwaysAllowed(consent, record)) => {
                store.record_always(&record, granted_at);
                self.reply(id, GrantReply::AlwaysAllowed(consent));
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
