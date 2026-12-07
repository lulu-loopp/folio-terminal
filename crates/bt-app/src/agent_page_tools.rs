//! **Folio's own browser tools on an agent's browser pane** (0.5.0 T-05-BROWSER-TOOLS;
//! `docs/plans/design/browser-multi-instance-2026-11-30.md` §5–§6, "BMI" below): the
//! application's side of `browser_navigate`, `browser_read`, `browser_screenshot`, `browser_act`
//! and `browser_propose`, which the tool face routes (`bt_workbench::tool_face::browser_tools`).
//! The engine's side is `bt_platform::page_tools` — one script, run in a world of Folio's own —
//! and the seat's ([`crate::webhost::WebSeat::ask_page_tool`]); nothing here or there uses a
//! debugging endpoint, so a named profile, which has none (Q34), is driven only here.
//!
//! - **Only the caller's own panes**: those whose opener is the caller now — a Blank it opened,
//!   or a named profile it opened through the grant door. A person's pane is reached by no tool,
//!   and one its agent's run let go of is the person's ([`PANE_HANDED_OVER`]).
//! - **The checks at the moment of acting** ([`FolioApp::ask_agent_browser_page`], in this
//!   order, on the window thread, just before the engine is asked): on a named profile its marks
//!   as they stand now — *Ask before acting* or *Social sites* refuse the act; then the site of
//!   the page **as the engine holds it now** — on the person's list of social sites, on any named
//!   profile, the act is refused; then the read: the pane's latest, its document still the page's.
//!   The script then acts, in the same page task, only on **the very node** the read named, in
//!   the document the read read at the address it read it at — or does nothing.
//! - **A proposal** is prepared here: its element scrolled into view and kept by the script under
//!   a token of its own, the page pictured — only while it is on the glass — and the element
//!   asked again, unscrolled, to be where the picture shows it. The record the card shows is
//!   answered only once its picture has been decoded for the card, so no card asks without the
//!   picture; on Allow **the record** is performed on that kept node, never the call.
//! - **A picture only of a page on the glass**: a hidden WebView2 never answers one, so a
//!   screenshot or a proposal of a pane not shown is refused `pane_not_shown` — when it is asked,
//!   when its picture is asked of the engine, and while it waits on one.
//! - **What waits is answered**: a pane that closed, was handed to the person or moved to another
//!   controller answers every ask and navigation still waiting on it at the tools' turn.

use std::collections::HashMap;

use crate::window_seam::prelude::*;
use crate::{FolioApp, LeafId, browser_profiles, webhost};
use bt_platform::{ElementRef, PAGE_TOOL_LIMITS, PageToolAnswer, PageToolRequest, ReadElement};
use bt_workbench::grant::ResourceId;
use bt_workbench::session::BrowserPaneId;
use bt_workbench::tool_face::browser_tools::{
    BrowserAnswer, BrowserPageCall, PageAction, PageElement, PageRead, PaneProfileFacts,
    ProposalRecord,
};
use bt_workbench::tool_face::{BrowserRefused, CallRefusal, OperationId, ToolCaller};
use winit::window::WindowId;

/// What an act is refused with while the page is not the one the read named.
pub(crate) const PAGE_CHANGED: &str =
    "The page changed since your read named the element: read it again.";
/// What a proposal is refused with when the page moved on before the person's answer.
pub(crate) const PROPOSAL_PAGE_CHANGED: &str =
    "The page changed before the answer, so nothing was done: propose again.";
/// What a proposal is refused with when its element moved while its picture was taken.
pub(crate) const PROPOSAL_MOVED: &str =
    "The page moved while its picture was taken, so nothing was proposed: propose again.";
/// What an act or a proposal is refused with when no part of its element is in view — scrolled
/// out, clipped away, or in a frame that is not visible.
pub(crate) const NOT_VISIBLE: &str = "The element is not in view on the page, so nothing was done.";
/// What an act or a proposal is refused with when something else is drawn at its element's centre.
pub(crate) const OBSCURED: &str =
    "Something else is drawn over the element's centre, so nothing was done.";
/// What a shape Folio does not establish in 0.5.0 is refused with (BMI §6, the narrowed contract).
pub(crate) const NOT_SUPPORTED: &str = "Folio's browser tools do not do this: Folio submits only \
     a field a form owns (a submit control is clicked, never submitted by Folio), and an element in \
     a slot or in a rotated, skewed, 3-D or moving frame is not proposed or acted on.";
/// What a navigation asked while another of the pane is on its way is refused with.
pub(crate) const BUSY: &str =
    "Another navigation of this pane is on its way: wait for its answer, then ask again.";
/// What a navigation another — the person's — interrupted on its way is answered.
pub(crate) const INTERRUPTED: &str = "The page was sent somewhere else while this navigation was on its way: read it, then ask again.";
/// What a navigation the engine failed is answered, before the engine's own words.
pub(crate) const NAVIGATION_FAILED: &str = "The browser could not make this navigation: ";
/// What a navigation the engine never began before its browser went is answered.
pub(crate) const UNCORRELATED: &str =
    "The browser went before it began this navigation, so nothing answers it: ask again.";
/// What a proposal fails with when its picture cannot be shown on the card.
pub(crate) const PICTURE_UNSHOWN: &str =
    "The page's picture could not be shown on the card, so nothing was proposed.";
/// What an act on a profile marked *Ask before acting* (or *Social sites*) is refused with.
pub(crate) const ASK_BEFORE_ACTING: &str =
    "This browser profile is marked Ask before acting: use browser_propose.";
/// What an act on a listed social site is refused with.
pub(crate) const SOCIAL_SITE: &str =
    "This page is on a site the person listed as social: use browser_propose.";
/// What a picture of a pane not on the screen is refused with.
pub(crate) const PANE_NOT_SHOWN: &str =
    "The pane is not on the screen, so no picture of it can be taken.";
/// What an address that is not http or https is refused with.
pub(crate) const NOT_AN_ADDRESS: &str = "Only an http or https address can be loaded.";
/// What an element the read did not name is refused with.
pub(crate) const NO_SUCH_ELEMENT: &str = "Your latest read of this pane named no such element.";
/// What a navigation Folio's rules refused is answered.
pub(crate) const NAVIGATION_REFUSED: &str = "Folio's navigation rules refused the address.";
/// What a navigation another one replaced is answered.
pub(crate) const SUPERSEDED: &str = "Another navigation of the pane replaced this one.";
/// What a call on a pane with no page yet is refused with.
pub(crate) const NO_PAGE_YET: &str = "The pane has no page yet.";
/// What a call whose pane closed before its answer is answered.
pub(crate) const PANE_CLOSED: &str = "The pane closed before the page answered.";
/// What a call whose pane was handed to the person before its answer is answered.
pub(crate) const PANE_HANDED_OVER: &str =
    "The pane is the person's now: the agent run that opened it ended.";
/// What a call whose pane moved to another browser before its answer is answered.
pub(crate) const PAGE_ENGINE_CHANGED: &str =
    "The pane's browser was replaced before the page answered.";
/// What a navigation whose page did not arrive is answered.
pub(crate) const PAGE_DID_NOT_LOAD: &str = "The page did not load.";

/// **A proposal's picture**, kept for the card that asks it: the page's viewport as PNG, its
/// digest (the record's `picture`), where the element is on it — as fractions of the viewport
/// (left, top, width, height) — and, once the shrinker has decoded it off the window thread, its
/// pixels at the size the card draws them. Kept under the proposal's own call, never found by its
/// pixels: two proposals can picture the same page.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ProposalPicture {
    pub(crate) png: Vec<u8>,
    pub(crate) digest: String,
    pub(crate) element: [f64; 4],
    pub(crate) decoded: Option<crate::web_thumb::Picture>,
}

/// **The latest read of a pane**: its id, the script's token for what it kept, the address it
/// read, the document it read, and the elements it named.
#[derive(Clone, Debug)]
struct LatestRead {
    read: String,
    token: String,
    address: String,
    document: u64,
    elements: Vec<ReadElement>,
}

/// **What a proposal was prepared from**, until its card is raised.
#[derive(Clone, Debug)]
struct Preparing {
    pane: BrowserPaneId,
    profile: Option<ResourceId>,
    address: String,
    document: u64,
    read: String,
    found: ReadElement,
    action: PageAction,
}

/// **Where a proposal's element was found**: the token the script keeps it under, its role and
/// name, its rectangle and the viewport's size (CSS pixels).
#[derive(Clone, Debug, PartialEq)]
struct Located {
    pin: String,
    role: String,
    name: String,
    rect: [f64; 4],
    viewport: [f64; 2],
}

/// **What an ask of the engine is for.**
#[derive(Clone, Debug)]
enum Step {
    Read {
        outline: bool,
        document: u64,
    },
    Shot {
        address: String,
        title: String,
    },
    Act {
        perform: bool,
    },
    /// A proposal's element, scrolled into view and kept.
    Locate(Preparing),
    /// Its picture.
    Picture {
        preparing: Preparing,
        located: Located,
    },
    /// Its element asked again, unscrolled, with the picture in hand: it must be where it was.
    Verify {
        preparing: Preparing,
        located: Located,
        png: Vec<u8>,
    },
}

impl Step {
    /// Whether the engine is asked a picture for it — a picture only a page on the glass gives.
    const fn is_a_picture(&self) -> bool {
        matches!(self, Self::Shot { .. } | Self::Picture { .. })
    }
}

/// One ask of a seat's engine, waiting: under which controller of the seat it was made.
#[derive(Clone, Debug)]
struct PageAsk {
    ask: u64,
    operation: OperationId,
    pane: BrowserPaneId,
    controller: u64,
    step: Step,
}

/// One navigation an agent asked, waiting on its own end (`WebOutcome::AgentNavigation`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Navigation {
    operation: OperationId,
    pane: BrowserPaneId,
    ask: u64,
    controller: u64,
}

/// **A browser pane as the tools' turn finds it**: whether its opener is an agent still, whether
/// it is on the glass, and the controller it is on.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct PaneNow {
    pub(crate) pane: BrowserPaneId,
    pub(crate) agents: bool,
    pub(crate) shown: bool,
    pub(crate) controller: u64,
}

/// **The browser tools' state** — on the application, for `session_registry`'s reason: a pane
/// moves between windows, and what it was asked goes with it.
#[derive(Debug, Default)]
pub(crate) struct PageTools {
    last_ask: u64,
    reads_made: u64,
    asks: Vec<PageAsk>,
    navigations: Vec<Navigation>,
    reads: HashMap<BrowserPaneId, LatestRead>,
    answers: Vec<(OperationId, BrowserAnswer)>,
    pictures: Vec<(OperationId, ProposalPicture)>,
    /// The records whose pictures the shrinker is decoding: each is answered once its picture is
    /// ready to be shown, and only then.
    /// With each, the controller the proposal was prepared on: the pin it acts on lives in that
    /// controller's page.
    decoding: Vec<(OperationId, ProposalRecord, u64)>,
    /// The agents' browser panes that stood at the last turn, so one that went — or was handed to
    /// the person — is told once.
    standing: Vec<BrowserPaneId>,
    closed: Vec<BrowserPaneId>,
}

impl PageTools {
    fn mint_ask(&mut self) -> u64 {
        self.last_ask += 1;
        self.last_ask
    }

    fn answer(&mut self, operation: OperationId, answer: BrowserAnswer) {
        self.answers.push((operation, answer));
    }

    /// **The refusals waiting to be handed to the face**, each by its word — a test's look at the
    /// turn between the carry that refused a call and the tools turn that answers it.
    #[cfg(test)]
    pub(crate) fn pending_refusals(&self) -> Vec<&'static str> {
        self.answers
            .iter()
            .filter_map(|(_, answer)| match answer {
                BrowserAnswer::Refused(refused) => Some(refused.refusal.word()),
                _ => None,
            })
            .collect()
    }

    /// **How many agent navigations wait on their own end** — a test's look.
    #[cfg(test)]
    pub(crate) fn navigations_waiting(&self) -> usize {
        self.navigations.len()
    }

    /// **A page call the host took and then could not ask** (ticket 24's road: the checks of the
    /// moment run once the face has answered, on the same turn): refused, with nothing done, and
    /// answered to the face on its next turn like any other answer.
    pub(crate) fn refuse(&mut self, operation: OperationId, refused: BrowserRefused) {
        self.answer(operation, BrowserAnswer::Refused(refused));
    }

    /// **Every answer not yet taken**, oldest first: the window's turn hands each to the tool face
    /// (`ToolFace::browser_answered`).
    pub(crate) fn take_answers(&mut self) -> Vec<(OperationId, BrowserAnswer)> {
        std::mem::take(&mut self.answers)
    }

    /// **Every agent's browser pane that closed or was handed to the person since the last turn**,
    /// for the grant door to let go of what held for it and of what opened it
    /// (`ToolFace::browser_pane_closed`).
    pub(crate) fn take_closed_panes(&mut self) -> Vec<BrowserPaneId> {
        std::mem::take(&mut self.closed)
    }

    /// **A proposal's picture kept for `operation`** — a test's own, decoded as given.
    #[cfg(test)]
    pub(crate) fn keep_a_proposal_picture(
        &mut self,
        operation: OperationId,
        picture: ProposalPicture,
    ) {
        self.pictures.push((operation, picture));
    }

    /// The last ask minted: a test's way to the ask a navigation's end is said for.
    #[cfg(test)]
    pub(crate) const fn last_ask(&self) -> u64 {
        self.last_ask
    }

    /// **`pane` was handed to the person** (its agent's run ended): told to the grant door once,
    /// now — not left to the next turn's comparison, which a pane opened and handed over between
    /// two turns would never enter.
    pub(crate) fn handed_over(&mut self, pane: BrowserPaneId) {
        if !self.closed.contains(&pane) {
            self.closed.push(pane);
        }
        self.standing.retain(|standing| *standing != pane);
    }

    /// **The picture a proposal's card shows**, while its call is waiting on the card.
    #[cfg(test)]
    pub(crate) fn proposal_picture(&self, operation: OperationId) -> Option<&ProposalPicture> {
        self.pictures
            .iter()
            .find(|(held, _)| *held == operation)
            .map(|(_, picture)| picture)
    }

    /// **The picture of the proposal a card's record is for** — what the grant strip draws: the
    /// record names its call (`operation`, as the record writes it) and its picture's digest, and
    /// the picture is the one kept under that call, its digest the record's — so a card shows its
    /// own proposal's picture and outline, whatever another proposal's pixels are.
    pub(crate) fn proposal_picture_of(
        &self,
        operation: &str,
        digest: &str,
    ) -> Option<&ProposalPicture> {
        self.pictures
            .iter()
            .find(|(held, picture)| held.to_string() == operation && picture.digest == digest)
            .map(|(_, picture)| picture)
    }

    /// **A proposal's picture decoded** by the shrinker, for the call whose number is `ticket`:
    /// kept beside its bytes for the card, and its record answered — the card can be raised now.
    /// One that would not decode answers [`PICTURE_UNSHOWN`] and goes, and no card is raised.
    ///
    /// `controller_now` is the controller the seat stands on as the picture is handed over — the
    /// same drive that decoded it can have rebuilt the controller (Codex's third review, P2-c):
    /// a record prepared on another one is answered [`PAGE_ENGINE_CHANGED`] (or [`PANE_CLOSED`]
    /// with no seat) and raises no card.
    pub(crate) fn picture_decoded(
        &mut self,
        ticket: u64,
        decoded: Option<crate::web_thumb::Picture>,
        controller_now: Option<u64>,
    ) {
        let Some(at) = self
            .decoding
            .iter()
            .position(|(operation, _, _)| operation.get() == ticket)
        else {
            return;
        };
        let (operation, record, controller) = self.decoding.remove(at);
        if controller_now != Some(controller) {
            self.pictures.retain(|(held, _)| *held != operation);
            let detail = if controller_now.is_none() {
                PANE_CLOSED
            } else {
                PAGE_ENGINE_CHANGED
            };
            self.answer(
                operation,
                BrowserAnswer::Failed {
                    detail: detail.to_owned(),
                },
            );
            return;
        }
        let kept = self
            .pictures
            .iter_mut()
            .find(|(held, _)| *held == operation)
            .map(|(_, picture)| picture);
        match (
            decoded.filter(|picture| picture.width_px > 0 && picture.height_px > 0),
            kept,
        ) {
            (Some(decoded), Some(picture)) => {
                picture.decoded = Some(decoded);
                self.answer(operation, BrowserAnswer::Prepared(record));
            }
            _ => {
                self.pictures.retain(|(held, _)| *held != operation);
                self.answer(
                    operation,
                    BrowserAnswer::Failed {
                        detail: PICTURE_UNSHOWN.to_owned(),
                    },
                );
            }
        }
    }

    /// **The call `operation` withdrawn**: its asks, its navigation and its decoding forgotten,
    /// its picture let go of; an answer that comes for it goes to nobody.
    fn withdraw(&mut self, operation: OperationId) {
        self.asks.retain(|ask| ask.operation != operation);
        self.navigations
            .retain(|navigation| navigation.operation != operation);
        self.pictures.retain(|(held, _)| *held != operation);
        self.decoding.retain(|(held, _, _)| *held != operation);
        self.answers.retain(|(held, _)| *held != operation);
    }

    /// **A proposal's call ended** (answered, performed, refused): its picture is let go of.
    pub(crate) fn forget_picture(&mut self, operation: OperationId) {
        self.pictures.retain(|(held, _)| *held != operation);
    }

    /// **The browser panes as they stand now**: what waits on a pane that closed, was handed to
    /// the person or moved to another controller is answered — its engine will not answer it — and
    /// a picture waited on for a pane gone off the glass is refused `pane_not_shown` (a hidden
    /// WebView2 never answers one); a pane no longer an agent's is told to the grant door once.
    fn settle(&mut self, panes: &[PaneNow]) {
        let now = |pane: BrowserPaneId| panes.iter().find(|now| now.pane == pane);
        let ended = |pane: BrowserPaneId, controller: u64| -> Option<&'static str> {
            match now(pane) {
                None => Some(PANE_CLOSED),
                Some(now) if !now.agents => Some(PANE_HANDED_OVER),
                Some(now) if now.controller != controller => Some(PAGE_ENGINE_CHANGED),
                Some(_) => None,
            }
        };
        let mut settled = Vec::new();
        self.asks.retain(|ask| {
            let answer = if let Some(detail) = ended(ask.pane, ask.controller) {
                BrowserAnswer::Failed {
                    detail: detail.to_owned(),
                }
            } else if ask.step.is_a_picture() && now(ask.pane).is_some_and(|now| !now.shown) {
                BrowserAnswer::Refused(refused(CallRefusal::PaneNotShown, PANE_NOT_SHOWN))
            } else {
                return true;
            };
            settled.push((ask.operation, answer));
            false
        });
        self.navigations.retain(|navigation| {
            let Some(detail) = ended(navigation.pane, navigation.controller) else {
                return true;
            };
            settled.push((
                navigation.operation,
                BrowserAnswer::Failed {
                    detail: detail.to_owned(),
                },
            ));
            false
        });
        let mut dropped = Vec::new();
        self.decoding.retain(|(operation, record, controller)| {
            let Some(detail) = ended(record.pane, *controller) else {
                return true;
            };
            dropped.push(*operation);
            settled.push((
                *operation,
                BrowserAnswer::Failed {
                    detail: detail.to_owned(),
                },
            ));
            false
        });
        self.pictures
            .retain(|(operation, _)| !dropped.contains(operation));
        for (operation, answer) in settled {
            self.answer(operation, answer);
        }
        let agents: Vec<BrowserPaneId> = panes
            .iter()
            .filter(|now| now.agents)
            .map(|now| now.pane)
            .collect();
        self.reads.retain(|pane, _| agents.contains(pane));
        let went: Vec<BrowserPaneId> = self
            .standing
            .iter()
            .copied()
            .filter(|pane| !agents.contains(pane))
            .collect();
        self.closed.extend(went);
        self.standing = agents;
    }
}

/// **The box a viewport of `size` is decoded into for a proposal's card**: the viewport fitted
/// into [`crate::web_thumb::PROPOSAL_PICTURE_BOX`] with its own aspect, never enlarged; `None` for
/// an empty one.
pub(crate) fn proposal_picture_cell(
    (width, height): (u32, u32),
) -> Option<crate::web_thumb::CardCell> {
    if width == 0 || height == 0 {
        return None;
    }
    let (box_width, box_height) = crate::web_thumb::PROPOSAL_PICTURE_BOX;
    let factor = f64::min(
        1.0,
        f64::min(
            f64::from(box_width) / f64::from(width),
            f64::from(box_height) / f64::from(height),
        ),
    );
    let fitted = |side: u32| ((f64::from(side) * factor).round() as u32).max(1);
    Some(crate::web_thumb::CardCell {
        size: (fitted(width), fitted(height)),
        scale: 1.0,
    })
}

fn refused(refusal: CallRefusal, detail: &str) -> BrowserRefused {
    BrowserRefused {
        refusal,
        detail: detail.to_owned(),
    }
}

/// The refusal a script's `why` says: a proposal's — prepared or performed — in its own words.
fn script_refusal(why: &str, proposal: bool) -> BrowserRefused {
    match why {
        "not_visible" => refused(CallRefusal::NotVisible, NOT_VISIBLE),
        "obscured" => refused(CallRefusal::Obscured, OBSCURED),
        "not_supported" => refused(CallRefusal::NotSupported, NOT_SUPPORTED),
        "no_such_element" if !proposal => refused(CallRefusal::NoSuchElement, NO_SUCH_ELEMENT),
        _ if proposal => refused(CallRefusal::PageChanged, PROPOSAL_PAGE_CHANGED),
        _ => refused(CallRefusal::PageChanged, PAGE_CHANGED),
    }
}

/// **The element `action` names, in the pane's latest read** — refused when the read is not the
/// latest or the page moved to another document since, or the read named no such element.
fn named_element<'a>(
    reads: &'a HashMap<BrowserPaneId, LatestRead>,
    pane: BrowserPaneId,
    action: &PageAction,
    document: u64,
) -> Result<(&'a LatestRead, ReadElement), BrowserRefused> {
    let read = reads
        .get(&pane)
        .filter(|read| read.read == action.read && read.document == document)
        .ok_or_else(|| refused(CallRefusal::PageChanged, PAGE_CHANGED))?;
    let found = read
        .elements
        .iter()
        .find(|element| element.element == action.element)
        .cloned()
        .ok_or_else(|| refused(CallRefusal::NoSuchElement, NO_SUCH_ELEMENT))?;
    Ok((read, found))
}

/// The element of `read` the script kept as `found`.
fn read_element(read: &LatestRead, found: &ReadElement) -> ElementRef {
    ElementRef::Read {
        read: read.token.clone(),
        element: found.element.clone(),
        fingerprint: found.fingerprint.clone(),
    }
}

/// The script's request for an act on `at`.
fn act_request(at: ElementRef, action: &PageAction) -> String {
    PageToolRequest::Act {
        at,
        action: action.action.word(),
        text: action.text.clone(),
        submit: action.submit,
    }
    .to_json(PAGE_TOOL_LIMITS)
}

/// **A PNG's size, read from its header** — nothing decoded; `None` for bytes that are no PNG.
fn picture_size(png: &[u8]) -> Option<(u32, u32)> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(png));
    reader.set_format(image::ImageFormat::Png);
    reader.into_dimensions().ok()
}

/// The lower-case hex of `bytes`' SHA-256: a picture's digest, which its record carries.
fn picture_digest(bytes: &[u8]) -> String {
    bt_winres::digest::hex(&bt_winres::digest::sha256(bytes))
}

/// **The window and leaf of `pane`**, when it is one of `caller`'s own (its opener is the caller
/// now), read off the windows as they stand.
fn callers_browser_in<B: Backend>(
    windows: &crate::Windows<WindowId, crate::WindowRuntime<B>>,
    caller: &ToolCaller,
    pane: BrowserPaneId,
) -> Result<(WindowId, LeafId), CallRefusal> {
    let (window, leaf) =
        crate::agent_browsers::browser_seat_in(windows, pane).ok_or(CallRefusal::NoSuchPane)?;
    let opener = caller.opener();
    let theirs = seat_in(windows, window, leaf).is_some_and(|web| web.opener() == Some(&opener));
    if theirs {
        Ok((window, leaf))
    } else {
        Err(CallRefusal::NotYours)
    }
}

/// The seat on `leaf` of `window`.
fn seat_in<B: Backend>(
    windows: &crate::Windows<WindowId, crate::WindowRuntime<B>>,
    window: WindowId,
    leaf: LeafId,
) -> Option<&webhost::WebSeat> {
    windows
        .in_order()
        .find(|(id, _)| *id == window)
        .and_then(|(_, window)| window.web.get(&leaf))
}

/// **What `caller`'s browser pane `pane` is on** (`ToolHost::browser_pane_profile`): a Blank, or
/// a named profile of `browser` as the door asks for it.
///
/// # Errors
///
/// [`CallRefusal::NoSuchPane`], [`CallRefusal::NotYours`]; a named profile gone since is
/// [`CallRefusal::NoSuchPane`] too, for no door can be asked for it.
pub(crate) fn browser_profile_in<B: Backend>(
    windows: &crate::Windows<WindowId, crate::WindowRuntime<B>>,
    browser: &bt_persist::BrowserV1,
    caller: &ToolCaller,
    pane: BrowserPaneId,
) -> Result<PaneProfileFacts, CallRefusal> {
    let (window, leaf) = callers_browser_in(windows, caller, pane)?;
    let web = seat_in(windows, window, leaf).ok_or(CallRefusal::NoSuchPane)?;
    match web.pane_profile() {
        browser_profiles::PaneProfile::Named(id) => {
            browser_profiles::named_profile_of(browser, &id)
                .map(PaneProfileFacts::Named)
                .ok_or(CallRefusal::NoSuchPane)
        }
        browser_profiles::PaneProfile::Blank | browser_profiles::PaneProfile::Own => {
            Ok(PaneProfileFacts::Blank)
        }
    }
}

impl<B: Backend> FolioApp<B> {
    /// **The window and leaf of `pane`, and its seat**, when it is one of `caller`'s own.
    fn callers_browser(
        &self,
        caller: &ToolCaller,
        pane: BrowserPaneId,
    ) -> Result<(WindowId, LeafId), CallRefusal> {
        callers_browser_in(&self.windows, caller, pane)
    }

    /// The seat on `leaf` of `window`.
    fn seat_of(&self, window: WindowId, leaf: LeafId) -> Option<&webhost::WebSeat> {
        seat_in(&self.windows, window, leaf)
    }

    /// **What `caller`'s browser pane `pane` is on** (`ToolHost::browser_pane_profile`): a Blank,
    /// or a named profile as the door asks for it.
    ///
    /// # Errors
    ///
    /// [`CallRefusal::NoSuchPane`], [`CallRefusal::NotYours`]; a named profile gone since is
    /// [`CallRefusal::NoSuchPane`] too, for no door can be asked for it.
    pub(crate) fn agent_browser_profile(
        &self,
        caller: &ToolCaller,
        pane: BrowserPaneId,
    ) -> Result<PaneProfileFacts, CallRefusal> {
        let app = self.app.as_ref().ok_or(CallRefusal::NoSuchPane)?;
        browser_profile_in(
            &self.windows,
            &app.settings_store.loaded().browser,
            caller,
            pane,
        )
    }

    /// **`browser_navigate`, `browser_read`, `browser_screenshot`, `browser_act`, and a proposal's
    /// two steps** (`ToolHost::browser_page`, carried out once the face has answered —
    /// `FolioApp::carry_page_orders`): the checks of the moment, then the engine asked; the answer
    /// is queued when it comes ([`PageTools::take_answers`]).
    ///
    /// # Errors
    ///
    /// Why nothing was asked of the page.
    pub(crate) fn ask_agent_browser_page(
        &mut self,
        caller: &ToolCaller,
        operation: OperationId,
        pane: BrowserPaneId,
        call: BrowserPageCall,
    ) -> Result<(), BrowserRefused> {
        let (window, leaf) = self
            .callers_browser(caller, pane)
            .map_err(|refusal| refused(refusal, ""))?;
        let call = match call {
            BrowserPageCall::Navigate { url } => {
                return self.navigate_agent_browser(operation, pane, (window, leaf), &url);
            }
            call => call,
        };
        let profile = self
            .agent_browser_profile(caller, pane)
            .map_err(|refusal| refused(refusal, ""))?;
        let app = self
            .app
            .as_ref()
            .ok_or_else(|| refused(CallRefusal::NoSuchPane, ""))?;
        let web = self
            .seat_of(window, leaf)
            .ok_or_else(|| refused(CallRefusal::NoSuchPane, ""))?;
        let document = web.document_stamp();
        let controller = web.controller_stamp();
        let address = web.current_address().filter(|address| !address.is_empty());
        let browser = &app.settings_store.loaded().browser;
        let profile_id = match &profile {
            PaneProfileFacts::Named(named) => Some(named.resource.clone()),
            PaneProfileFacts::Blank => None,
        };
        let (request, step, picture) = match call {
            // Answered by its own road above.
            BrowserPageCall::Navigate { .. } => return Ok(()),
            BrowserPageCall::Read { outline } => (
                Some(PageToolRequest::Read { outline }.to_json(PAGE_TOOL_LIMITS)),
                Step::Read { outline, document },
                None,
            ),
            BrowserPageCall::Screenshot => {
                if !web.on_the_glass() {
                    return Err(refused(CallRefusal::PaneNotShown, PANE_NOT_SHOWN));
                }
                (
                    None,
                    Step::Shot {
                        address: address.clone().unwrap_or_default(),
                        title: web.page().title.clone(),
                    },
                    Some(bt_platform::PictureFormat::Jpeg),
                )
            }
            BrowserPageCall::Act(action) => {
                // The profile's marks, then the page's site — both as they stand now, on any
                // named profile (BMI §6) — then the read.
                if let PaneProfileFacts::Named(named) = &profile {
                    let marks = browser_profiles::profile_flags(browser, named.resource.id())
                        .unwrap_or_default();
                    if marks.ask_before_acting || marks.social {
                        return Err(refused(CallRefusal::AskBeforeActing, ASK_BEFORE_ACTING));
                    }
                    if address
                        .as_deref()
                        .is_some_and(|address| browser_profiles::on_a_social_site(browser, address))
                    {
                        return Err(refused(CallRefusal::SocialSite, SOCIAL_SITE));
                    }
                }
                if address.is_none() {
                    return Err(refused(CallRefusal::PageChanged, NO_PAGE_YET));
                }
                let (read, found) = named_element(&app.page_tools.reads, pane, &action, document)?;
                (
                    Some(act_request(read_element(read, &found), &action)),
                    Step::Act { perform: false },
                    None,
                )
            }
            BrowserPageCall::Prepare(action) => {
                if !web.on_the_glass() {
                    return Err(refused(CallRefusal::PaneNotShown, PANE_NOT_SHOWN));
                }
                if address.is_none() {
                    return Err(refused(CallRefusal::PageChanged, NO_PAGE_YET));
                }
                let (read, found) = named_element(&app.page_tools.reads, pane, &action, document)?;
                let request = PageToolRequest::Locate {
                    at: read_element(read, &found),
                    scroll: true,
                    submit: action.submit,
                }
                .to_json(PAGE_TOOL_LIMITS);
                let preparing = Preparing {
                    pane,
                    profile: profile_id,
                    address: read.address.clone(),
                    document,
                    read: read.read.clone(),
                    found,
                    action,
                };
                (Some(request), Step::Locate(preparing), None)
            }
            BrowserPageCall::Perform(record) => {
                let record: &ProposalRecord = &record;
                // **What the card showed is what runs**: the pane, the profile and the document
                // as the record froze them, or nothing — and the script acts only on the node it
                // kept for the proposal, in that document, at the read's address.
                if record.pane != pane
                    || profile_id != record.profile
                    || record.document != document
                {
                    return Err(refused(CallRefusal::PageChanged, PROPOSAL_PAGE_CHANGED));
                }
                let action = PageAction {
                    read: record.read.clone(),
                    element: record.element.clone(),
                    action: record.action,
                    text: record.text.clone(),
                    submit: record.submit,
                };
                (
                    Some(act_request(ElementRef::Pin(record.pin.clone()), &action)),
                    Step::Act { perform: true },
                    None,
                )
            }
        };
        let app = self
            .app
            .as_mut()
            .ok_or_else(|| refused(CallRefusal::NoSuchPane, ""))?;
        let ask = app.page_tools.mint_ask();
        let web = self
            .seat_of(window, leaf)
            .ok_or_else(|| refused(CallRefusal::NoSuchPane, ""))?;
        let asked = match (&request, picture) {
            (Some(request), _) => web.ask_page_tool(ask, request),
            (None, Some(format)) => web.ask_page_picture(ask, format),
            (None, None) => Ok(()),
        };
        asked.map_err(|why| refused(CallRefusal::BrowserFailed, &why))?;
        let app = self
            .app
            .as_mut()
            .ok_or_else(|| refused(CallRefusal::NoSuchPane, ""))?;
        app.page_tools.asks.push(PageAsk {
            ask,
            operation,
            pane,
            controller,
            step,
        });
        Ok(())
    }

    /// **`browser_navigate`**: an http or https address, through `webnav::address_bar` and then the
    /// seat's machine and its navigation gate — answered when **its own** navigation ends
    /// (`WebOutcome::AgentNavigation`), never by another that ended around it. One at a time on a
    /// pane: a second while one is on its way — or while the open's first load is — is refused
    /// `busy`.
    fn navigate_agent_browser(
        &mut self,
        operation: OperationId,
        pane: BrowserPaneId,
        (window, leaf): (WindowId, LeafId),
        url: &str,
    ) -> Result<(), BrowserRefused> {
        let target = match crate::webnav::address_bar(url) {
            crate::webnav::Decision::Navigate(target)
                if target.starts_with("https://") || target.starts_with("http://") =>
            {
                target
            }
            _ => return Err(refused(CallRefusal::NotAnAddress, NOT_AN_ADDRESS)),
        };
        let Some(mut runtime) = self.runtime(window) else {
            return Err(refused(CallRefusal::NoSuchPane, ""));
        };
        let (controller, pending) = runtime
            .window
            .web
            .get(&leaf)
            .map(|web| (web.controller_stamp(), web.agent_navigation_pending()))
            .ok_or_else(|| refused(CallRefusal::NoSuchPane, ""))?;
        let tools = &mut runtime.app.page_tools;
        // **One agent navigation in flight per pane** (BMI §6, the narrowed contract): its own
        // earlier one, or the open's first load, still on its way refuses this one.
        if pending
            || tools
                .navigations
                .iter()
                .any(|navigation| navigation.pane == pane)
        {
            return Err(refused(CallRefusal::Busy, BUSY));
        }
        let ask = tools.mint_ask();
        tools.navigations.push(Navigation {
            operation,
            pane,
            ask,
            controller,
        });
        if let Err(error) = runtime.navigate_an_agent_browser(leaf, &target, ask) {
            runtime
                .app
                .page_tools
                .navigations
                .retain(|navigation| navigation.operation != operation);
            return Err(refused(CallRefusal::BrowserFailed, &format!("{error:#}")));
        }
        Ok(())
    }

    /// **A page call withdrawn before its answer** (`ToolHost::withdraw_browser_page`).
    pub(crate) fn withdraw_agent_browser_page(&mut self, operation: OperationId) {
        if let Some(app) = self.app.as_mut() {
            app.page_tools.withdraw(operation);
        }
    }

    /// **Once a turn** (beside the agents' browsers' own settle): what waits on a pane that went,
    /// was handed over, moved to another controller or went off the glass is answered, and a pane
    /// no longer an agent's is told to the grant door.
    pub(crate) fn settle_agent_page_tools(&mut self) {
        let panes: Vec<PaneNow> = self
            .windows
            .in_order()
            .flat_map(|(_, window)| {
                window.web.values().map(|web| PaneNow {
                    pane: web.browser_pane(),
                    agents: web.opener().is_some(),
                    shown: web.on_the_glass(),
                    controller: web.controller_stamp(),
                })
            })
            .collect();
        if let Some(app) = self.app.as_mut() {
            app.page_tools.settle(&panes);
        }
    }
}

impl<B: Backend> crate::Runtime<'_, B> {
    /// **Load `target` in the agent's pane on `leaf`** (`browser_navigate`): through the seat's
    /// machine, as the address bar's commit goes, so through its navigation gate; its end is said
    /// for `ask`.
    pub(crate) fn navigate_an_agent_browser(
        &mut self,
        leaf: LeafId,
        target: &str,
        ask: u64,
    ) -> anyhow::Result<()> {
        let window = &mut *self.window;
        let outcomes = window
            .web
            .get_mut(&leaf)
            .map(|web| web.navigate_for_its_agent(target, ask, &window.compositor))
            .unwrap_or_default();
        self.apply_web_outcomes(leaf, outcomes)
    }

    /// **What a seat said that a browser tool waits on** (0.5.0 T-05-BROWSER-TOOLS): a script's
    /// answer, a picture, an agent's navigation ended — each answered to the call it is for, and
    /// nothing else.
    pub(crate) fn agent_page_heard(&mut self, leaf: LeafId, outcome: &webhost::WebOutcome) {
        let Some(web) = self.window.web.get(&leaf) else {
            return;
        };
        let pane = web.browser_pane();
        match outcome {
            webhost::WebOutcome::AgentNavigation { ask, end } => {
                let title = web.page().title.clone();
                let tools = &mut self.app.page_tools;
                let Some(at) = tools
                    .navigations
                    .iter()
                    .position(|navigation| navigation.ask == *ask && navigation.pane == pane)
                else {
                    return;
                };
                let navigation = tools.navigations.remove(at);
                let answer = match end {
                    webhost::AgentNavigationEnd::Loaded { uri, arrived: true } => {
                        BrowserAnswer::Navigated {
                            url: uri.clone(),
                            title,
                        }
                    }
                    webhost::AgentNavigationEnd::Loaded { arrived: false, .. } => {
                        BrowserAnswer::Failed {
                            detail: PAGE_DID_NOT_LOAD.to_owned(),
                        }
                    }
                    webhost::AgentNavigationEnd::Refused => BrowserAnswer::Refused(refused(
                        CallRefusal::NavigationRefused,
                        NAVIGATION_REFUSED,
                    )),
                    webhost::AgentNavigationEnd::Superseded => {
                        BrowserAnswer::Refused(refused(CallRefusal::Superseded, SUPERSEDED))
                    }
                    webhost::AgentNavigationEnd::Uncorrelated => {
                        BrowserAnswer::Refused(refused(CallRefusal::Uncorrelated, UNCORRELATED))
                    }
                    webhost::AgentNavigationEnd::Interrupted => {
                        BrowserAnswer::Refused(refused(CallRefusal::Interrupted, INTERRUPTED))
                    }
                    webhost::AgentNavigationEnd::Failed { error } => BrowserAnswer::Failed {
                        detail: format!("{NAVIGATION_FAILED}{error}"),
                    },
                };
                tools.answer(navigation.operation, answer);
            }
            webhost::WebOutcome::PageTool { ask, answer } => {
                self.page_tool_answered(leaf, pane, *ask, answer);
            }
            webhost::WebOutcome::PagePicture { ask, bytes } => {
                self.page_picture_answered(leaf, pane, *ask, bytes.as_deref());
            }
            _ => {}
        }
    }

    /// The ask `ask` on `pane`, taken from the waiting list.
    fn take_page_ask(&mut self, pane: BrowserPaneId, ask: u64) -> Option<PageAsk> {
        let tools = &mut self.app.page_tools;
        let at = tools
            .asks
            .iter()
            .position(|held| held.ask == ask && held.pane == pane)?;
        Some(tools.asks.remove(at))
    }

    /// **Ask the seat on `leaf` again for the call `asked` was**, as `step`: a script's request, or
    /// a picture — a picture only of a page on the glass, asked at this moment — and only of the
    /// controller the call began on. `None` when it was asked; otherwise the call's answer.
    fn ask_again(
        &mut self,
        leaf: LeafId,
        asked: &PageAsk,
        request: Option<String>,
        step: Step,
    ) -> Option<BrowserAnswer> {
        let next = self.app.page_tools.mint_ask();
        let Some(web) = self.window.web.get(&leaf) else {
            return Some(BrowserAnswer::Failed {
                detail: PANE_CLOSED.to_owned(),
            });
        };
        if web.controller_stamp() != asked.controller {
            return Some(BrowserAnswer::Failed {
                detail: PAGE_ENGINE_CHANGED.to_owned(),
            });
        }
        let sent = match &request {
            Some(request) => web.ask_page_tool(next, request),
            None if !web.on_the_glass() => {
                return Some(BrowserAnswer::Refused(refused(
                    CallRefusal::PaneNotShown,
                    PANE_NOT_SHOWN,
                )));
            }
            None => web.ask_page_picture(next, bt_platform::PictureFormat::Png),
        };
        if let Err(detail) = sent {
            return Some(BrowserAnswer::Failed { detail });
        }
        self.app.page_tools.asks.push(PageAsk {
            ask: next,
            operation: asked.operation,
            pane: asked.pane,
            controller: asked.controller,
            step,
        });
        None
    }

    fn page_tool_answered(
        &mut self,
        leaf: LeafId,
        pane: BrowserPaneId,
        ask: u64,
        answer: &Result<String, String>,
    ) {
        let Some(asked) = self.take_page_ask(pane, ask) else {
            return;
        };
        let proposal = matches!(
            asked.step,
            Step::Act { perform: true } | Step::Locate(_) | Step::Verify { .. }
        );
        let parsed = match answer
            .as_deref()
            .map_err(ToOwned::to_owned)
            .and_then(PageToolAnswer::parse)
        {
            Ok(parsed) => parsed,
            Err(detail) => {
                self.app
                    .page_tools
                    .answer(asked.operation, BrowserAnswer::Failed { detail });
                return;
            }
        };
        let answered = match (asked.step.clone(), parsed) {
            (_, PageToolAnswer::Refused { why }) => {
                BrowserAnswer::Refused(script_refusal(&why, proposal))
            }
            (
                Step::Read { outline, document },
                PageToolAnswer::Read {
                    read: token,
                    url,
                    title,
                    text,
                    outline: lines,
                    elements,
                    truncated,
                },
            ) => {
                let tools = &mut self.app.page_tools;
                tools.reads_made += 1;
                let read = format!("r{}", tools.reads_made);
                let named: Vec<PageElement> = elements
                    .iter()
                    .map(|element: &ReadElement| PageElement {
                        name: element.element.clone(),
                        role: element.role.clone(),
                        label: element.name.clone(),
                        value: element.value.clone(),
                    })
                    .collect();
                tools.reads.insert(
                    pane,
                    LatestRead {
                        read: read.clone(),
                        token,
                        address: url.clone(),
                        document,
                        elements,
                    },
                );
                BrowserAnswer::Read(PageRead {
                    url,
                    title,
                    read,
                    text: if outline {
                        None
                    } else {
                        Some(text.unwrap_or_default())
                    },
                    outline: lines,
                    elements: named,
                    truncated,
                })
            }
            (Step::Act { perform: false }, PageToolAnswer::Acted { url }) => {
                BrowserAnswer::Acted { url }
            }
            (Step::Act { perform: true }, PageToolAnswer::Acted { url }) => {
                BrowserAnswer::Performed { url }
            }
            (
                Step::Locate(preparing),
                PageToolAnswer::Located {
                    pin,
                    role,
                    name,
                    rect,
                    viewport,
                    ..
                },
            ) => {
                // The element is where the page now shows it: the picture is taken next — of a
                // page on the glass, asked now — and the element asked again after it.
                let located = Located {
                    pin,
                    role,
                    name,
                    rect,
                    viewport,
                };
                let step = Step::Picture { preparing, located };
                match self.ask_again(leaf, &asked, None, step) {
                    None => return,
                    Some(answer) => answer,
                }
            }
            (
                Step::Verify {
                    preparing,
                    located,
                    png,
                },
                PageToolAnswer::Located { rect, viewport, .. },
            ) => {
                // **The picture shows the element where the record says** — the same rectangle in
                // the same viewport after the picture as before it — or no card is raised.
                if rect != located.rect || viewport != located.viewport {
                    BrowserAnswer::Refused(refused(CallRefusal::PageChanged, PROPOSAL_MOVED))
                } else {
                    match self.picture_for_the_card(
                        leaf,
                        (asked.operation, asked.controller),
                        preparing,
                        located,
                        png,
                    ) {
                        None => return,
                        Some(answer) => answer,
                    }
                }
            }
            _ => BrowserAnswer::Failed {
                detail: "The page answered a call it was not asked.".to_owned(),
            },
        };
        self.app.page_tools.answer(asked.operation, answered);
    }

    fn page_picture_answered(
        &mut self,
        leaf: LeafId,
        pane: BrowserPaneId,
        ask: u64,
        bytes: Option<&[u8]>,
    ) {
        let Some(asked) = self.take_page_ask(pane, ask) else {
            return;
        };
        let Some(bytes) = bytes else {
            self.app.page_tools.answer(
                asked.operation,
                BrowserAnswer::Failed {
                    detail: "The engine took no picture of the page.".to_owned(),
                },
            );
            return;
        };
        let answered = match asked.step.clone() {
            Step::Shot { address, title } => BrowserAnswer::Shot {
                url: address,
                title,
                image: bytes.to_vec(),
                mime_type: "image/jpeg".to_owned(),
            },
            Step::Picture { preparing, located } => {
                let request = PageToolRequest::Locate {
                    at: ElementRef::Pin(located.pin.clone()),
                    scroll: false,
                    submit: preparing.action.submit,
                }
                .to_json(PAGE_TOOL_LIMITS);
                let step = Step::Verify {
                    preparing,
                    located,
                    png: bytes.to_vec(),
                };
                match self.ask_again(leaf, &asked, Some(request), step) {
                    None => return,
                    Some(answer) => answer,
                }
            }
            _ => BrowserAnswer::Failed {
                detail: "The page answered a call it was not asked.".to_owned(),
            },
        };
        self.app.page_tools.answer(asked.operation, answered);
    }

    /// **A proposal's record, its picture decoded for the card first**: the record frozen and the
    /// picture kept under the call; the record is answered — and the card raised — only once the
    /// shrinker has decoded the picture at the size the card draws it
    /// ([`PageTools::picture_decoded`]). `None` when it went to the shrinker; otherwise the call's
    /// answer.
    fn picture_for_the_card(
        &mut self,
        leaf: LeafId,
        (operation, controller): (OperationId, u64),
        preparing: Preparing,
        located: Located,
        png: Vec<u8>,
    ) -> Option<BrowserAnswer> {
        let unshown = || BrowserAnswer::Failed {
            detail: PICTURE_UNSHOWN.to_owned(),
        };
        // The box is the picture's own size fitted to the card — read from its header, so what is
        // decoded is the very picture taken, whatever the pane was told since.
        let Some(target) = picture_size(&png).and_then(proposal_picture_cell) else {
            return Some(unshown());
        };
        let [width, height] = located.viewport;
        if width <= 0.0 || height <= 0.0 {
            return Some(unshown());
        }
        let element = [
            located.rect[0] / width,
            located.rect[1] / height,
            located.rect[2] / width,
            located.rect[3] / height,
        ];
        // The visible box the script answered lies in the viewport with an area of its own, or
        // there is no outline to draw and no card to raise.
        let inside = element[2] > 0.0
            && element[3] > 0.0
            && element[0] >= 0.0
            && element[1] >= 0.0
            && element[0] + element[2] <= 1.0 + 1e-9
            && element[1] + element[3] <= 1.0 + 1e-9;
        if !inside {
            return Some(BrowserAnswer::Refused(refused(
                CallRefusal::NotVisible,
                NOT_VISIBLE,
            )));
        }
        let record = ProposalRecord {
            pane: preparing.pane,
            profile: preparing.profile,
            address: preparing.address,
            document: preparing.document,
            frame: preparing.found.frame.clone(),
            read: preparing.read,
            element: preparing.found.element.clone(),
            role: located.role,
            name: located.name,
            fingerprint: preparing.found.fingerprint.clone(),
            pin: located.pin,
            action: preparing.action.action,
            text: preparing.action.text,
            submit: preparing.action.submit,
            picture: picture_digest(&png),
        };
        let tools = &mut self.app.page_tools;
        tools.pictures.retain(|(held, _)| *held != operation);
        tools.pictures.push((
            operation,
            ProposalPicture {
                png: png.clone(),
                digest: record.picture.clone(),
                element,
                decoded: None,
            },
        ));
        tools.decoding.retain(|(held, _, _)| *held != operation);
        tools.decoding.push((operation, record, controller));
        // Decoded off the window thread, by the shrinker the cards' pictures take, to the size the
        // card's record draws it at.
        let job = crate::web_thumb::ShrinkJob {
            leaf,
            ticket: operation.get(),
            png,
            target: Some(target),
            product: crate::web_thumb::Product::Proposal,
        };
        self.page_shrinker().send(job);
        None
    }
}

#[cfg(test)]
#[path = "agent_page_tools_tests.rs"]
mod tests;
