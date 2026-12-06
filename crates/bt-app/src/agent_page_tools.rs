//! **Folio's own browser tools on an agent's browser pane** (0.5.0 T-05-BROWSER-TOOLS;
//! `docs/plans/design/browser-multi-instance-2026-11-30.md` §5–§6, "BMI" below): the
//! application's side of `browser_navigate`, `browser_read`, `browser_screenshot`, `browser_act`
//! and `browser_propose`, which the tool face routes (`bt_workbench::tool_face::browser_tools`).
//! The engine's side is `bt_platform::page_tools` — one script, run in a world of Folio's own —
//! and the seat's ([`crate::webhost::WebSeat::ask_page_tool`]); nothing here or there uses a
//! debugging endpoint, so a named profile, which has none (Q34), is driven only here.
//!
//! - **Only the caller's own panes**: those whose opener is the caller now — a Blank it opened,
//!   or a named profile it opened through the grant door. A person's pane is reached by no tool.
//! - **The checks at the moment of acting** ([`FolioApp::ask_agent_browser_page`], in this
//!   order, on the window thread, just before the engine is asked): on a named profile its marks
//!   as they stand now — *Ask before acting* or *Social sites* refuse the act; then the site of
//!   the page **as the engine holds it now** — on the person's list of social sites, on any named
//!   profile, the act is refused; then the read: the pane's latest, its document still the page's.
//!   The script then checks, in the same page task that acts, that the page is still at the
//!   address checked here and that the element is the one the read named. A refusal anywhere
//!   does nothing.
//! - **A proposal** is prepared here (its element scrolled into view and checked, then the
//!   page's picture taken) into the record the card shows; on Allow **the record** is performed,
//!   checked against the page again, never the call.
//! - **A picture only of a page on the glass**: a hidden WebView2 never answers one, so a
//!   screenshot or a proposal of a pane not shown is refused `pane_not_shown`.

use std::collections::HashMap;

use crate::window_seam::prelude::*;
use crate::{FolioApp, LeafId, browser_profiles, webhost};
use bt_platform::{ElementAt, PAGE_TOOL_LIMITS, PageToolAnswer, PageToolRequest, ReadElement};
use bt_workbench::grant::ResourceId;
use bt_workbench::session::BrowserPaneId;
use bt_workbench::tool_face::browser_tools::{
    BrowserAnswer, BrowserPageCall, NamedProfile, PageAction, PageElement, PageRead,
    PaneProfileFacts, ProposalRecord,
};
use bt_workbench::tool_face::{BrowserRefused, CallRefusal, OperationId, ToolCaller};
use winit::window::WindowId;

/// What an act is refused with while the page is not the one the read named.
pub(crate) const PAGE_CHANGED: &str =
    "The page changed since your read named the element: read it again.";
/// What a proposal is refused with when the page moved on before the person's answer.
pub(crate) const PROPOSAL_PAGE_CHANGED: &str =
    "The page changed before the answer, so nothing was done: propose again.";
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

/// **A proposal's picture**, kept for the card that asks it: the page's viewport as PNG, its
/// digest (the record's `picture`), where the element is on it — as fractions of the viewport
/// (left, top, width, height) — and, once the shrinker has decoded it off the window thread, its
/// pixels at the size the card draws them.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ProposalPicture {
    pub(crate) png: Vec<u8>,
    pub(crate) digest: String,
    pub(crate) element: [f64; 4],
    pub(crate) decoded: Option<crate::web_thumb::Picture>,
}

/// **The latest read of a pane**: its id, the document it read, and the elements it named.
#[derive(Clone, Debug)]
struct LatestRead {
    read: String,
    document: u64,
    elements: Vec<ReadElement>,
}

/// **What a proposal was prepared from**, until its picture is in.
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
    Locate(Preparing),
    Picture {
        preparing: Preparing,
        role: String,
        name: String,
        element: [f64; 4],
    },
}

/// One ask of a seat's engine, waiting.
#[derive(Clone, Debug)]
struct PageAsk {
    ask: u64,
    operation: OperationId,
    pane: BrowserPaneId,
    step: Step,
}

/// **The browser tools' state** — on the application, for `session_registry`'s reason: a pane
/// moves between windows, and what it was asked goes with it.
#[derive(Debug, Default)]
pub(crate) struct PageTools {
    last_ask: u64,
    reads_made: u64,
    asks: Vec<PageAsk>,
    navigations: Vec<(OperationId, BrowserPaneId)>,
    reads: HashMap<BrowserPaneId, LatestRead>,
    answers: Vec<(OperationId, BrowserAnswer)>,
    pictures: Vec<(OperationId, ProposalPicture)>,
    /// The browser panes that stood at the last turn, so one that went is told once.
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

    /// **Every answer not yet taken**, oldest first: the window's turn hands each to the tool face
    /// (`ToolFace::browser_answered`).
    #[allow(
        dead_code,
        reason = "T-05-BROWSER-TOOLS until 2027-01-31: drained by ticket 24's tool turn, wired by this ticket once 24's host is merged"
    )]
    pub(crate) fn take_answers(&mut self) -> Vec<(OperationId, BrowserAnswer)> {
        std::mem::take(&mut self.answers)
    }

    /// **Every browser pane that closed since the last turn**, for the grant door to let go of
    /// what held for it (`ToolFace::browser_pane_closed`).
    #[allow(
        dead_code,
        reason = "T-05-BROWSER-TOOLS until 2027-01-31: drained by ticket 24's tool turn, wired by this ticket once 24's host is merged"
    )]
    pub(crate) fn take_closed_panes(&mut self) -> Vec<BrowserPaneId> {
        std::mem::take(&mut self.closed)
    }

    /// **The picture a proposal's card shows**, while its call is waiting on the card.
    #[cfg(test)]
    pub(crate) fn proposal_picture(&self, operation: OperationId) -> Option<&ProposalPicture> {
        self.pictures
            .iter()
            .find(|(held, _)| *held == operation)
            .map(|(_, picture)| picture)
    }

    /// **The picture whose digest a card's record names** — what the grant strip draws for a
    /// proposal: the record names its picture by digest, so the card shows the very bytes the
    /// record froze.
    pub(crate) fn picture_named(&self, digest: &str) -> Option<&ProposalPicture> {
        self.pictures
            .iter()
            .map(|(_, picture)| picture)
            .find(|picture| picture.digest == digest)
    }

    /// **A proposal's picture decoded** by the shrinker: kept beside its bytes for the card.
    pub(crate) fn picture_decoded(
        &mut self,
        ticket: u64,
        decoded: Option<crate::web_thumb::Picture>,
    ) {
        if let Some((_, picture)) = self
            .pictures
            .iter_mut()
            .find(|(operation, _)| operation.get() == ticket)
        {
            picture.decoded = decoded;
        }
    }

    /// **The call `operation` withdrawn**: its asks and its navigation forgotten, its picture let
    /// go of; an answer that comes for it goes to nobody.
    fn withdraw(&mut self, operation: OperationId) {
        self.asks.retain(|ask| ask.operation != operation);
        self.navigations.retain(|(held, _)| *held != operation);
        self.pictures.retain(|(held, _)| *held != operation);
        self.answers.retain(|(held, _)| *held != operation);
    }

    /// **A proposal's call ended** (answered, performed, refused): its picture is let go of.
    #[allow(
        dead_code,
        reason = "T-05-BROWSER-TOOLS until 2027-01-31: called by ticket 24's tool turn when a proposal's card is answered, wired by this ticket once 24's host is merged"
    )]
    pub(crate) fn forget_picture(&mut self, operation: OperationId) {
        self.pictures.retain(|(held, _)| *held != operation);
    }

    /// **The panes that stand now**: an ask or a navigation on any other pane is answered
    /// [`PANE_CLOSED`], its read forgotten, and the pane told to the grant door.
    fn settle(&mut self, standing: &[BrowserPaneId]) {
        let gone = |pane: &BrowserPaneId| !standing.contains(pane);
        let mut ended: Vec<OperationId> = self
            .asks
            .iter()
            .filter(|ask| gone(&ask.pane))
            .map(|ask| ask.operation)
            .collect();
        ended.extend(
            self.navigations
                .iter()
                .filter(|(_, pane)| gone(pane))
                .map(|(operation, _)| *operation),
        );
        self.asks.retain(|ask| !gone(&ask.pane));
        self.navigations.retain(|(_, pane)| !gone(pane));
        for operation in ended {
            self.answer(
                operation,
                BrowserAnswer::Failed {
                    detail: PANE_CLOSED.to_owned(),
                },
            );
        }
        self.reads.retain(|pane, _| !gone(pane));
        let went: Vec<BrowserPaneId> = self.standing.iter().copied().filter(gone).collect();
        self.closed.extend(went);
        self.standing = standing.to_vec();
    }
}

/// **The largest box a proposal's picture is drawn in**, in physical pixels: the record panel's
/// width at most, and a height that keeps the picture under the strip in a pane of ordinary size.
const PROPOSAL_PICTURE_BOX: (u32, u32) = (720, 450);

/// **The box a viewport of `size` is decoded into for a proposal's card**: the viewport fitted
/// into [`PROPOSAL_PICTURE_BOX`] with its own aspect, never enlarged; `None` for an empty one.
fn proposal_picture_cell((width, height): (u32, u32)) -> Option<crate::web_thumb::CardCell> {
    if width == 0 || height == 0 {
        return None;
    }
    let (box_width, box_height) = PROPOSAL_PICTURE_BOX;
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

/// The refusal a script's `why` says.
fn script_refusal(why: &str, perform: bool) -> BrowserRefused {
    match why {
        "no_such_element" if !perform => refused(CallRefusal::NoSuchElement, NO_SUCH_ELEMENT),
        _ if perform => refused(CallRefusal::PageChanged, PROPOSAL_PAGE_CHANGED),
        _ => refused(CallRefusal::PageChanged, PAGE_CHANGED),
    }
}

/// **The element `action` names, in the pane's latest read** — refused when the read is not the
/// latest or the page moved to another document since, or the read named no such element.
fn named_element(
    reads: &HashMap<BrowserPaneId, LatestRead>,
    pane: BrowserPaneId,
    action: &PageAction,
    document: u64,
) -> Result<(String, ReadElement), BrowserRefused> {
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
    Ok((read.read.clone(), found))
}

/// The script's request for an act on `found`, at `href`.
fn act_request(href: &str, found: &ReadElement, action: &PageAction) -> String {
    PageToolRequest::Act {
        at: ElementAt {
            href: href.to_owned(),
            element: found.element.clone(),
            frame: found.frame.clone(),
            fingerprint: found.fingerprint.clone(),
        },
        action: action.action.word(),
        text: action.text.clone(),
        submit: action.submit,
    }
    .to_json(PAGE_TOOL_LIMITS)
}

/// The lower-case hex of `bytes`' SHA-256: a picture's digest, which its record carries.
fn picture_digest(bytes: &[u8]) -> String {
    bt_winres::digest::hex(&bt_winres::digest::sha256(bytes))
}

impl<B: Backend> FolioApp<B> {
    /// **The window and leaf of `pane`, and its seat**, when it is one of `caller`'s own.
    fn callers_browser(
        &self,
        caller: &ToolCaller,
        pane: BrowserPaneId,
    ) -> Result<(WindowId, LeafId), CallRefusal> {
        let (window, leaf) = self.browser_seat(pane).ok_or(CallRefusal::NoSuchPane)?;
        let opener = caller.opener();
        let theirs = self
            .windows
            .in_order()
            .find(|(id, _)| *id == window)
            .and_then(|(_, window)| window.web.get(&leaf))
            .is_some_and(|web| web.opener() == Some(&opener));
        if theirs {
            Ok((window, leaf))
        } else {
            Err(CallRefusal::NotYours)
        }
    }

    /// The seat on `leaf` of `window`.
    fn seat_of(&self, window: WindowId, leaf: LeafId) -> Option<&webhost::WebSeat> {
        self.windows
            .in_order()
            .find(|(id, _)| *id == window)
            .and_then(|(_, window)| window.web.get(&leaf))
    }

    /// **The person's named profile called `name`**, as the grant door asks for it (`ToolHost::
    /// named_profile`).
    #[allow(
        dead_code,
        reason = "T-05-BROWSER-TOOLS until 2027-01-31: ticket 24's tool host's `named_profile`, wired by this ticket once 24's host is merged"
    )]
    pub(crate) fn agent_named_profile(&self, name: &str) -> Option<NamedProfile> {
        let app = self.app.as_ref()?;
        browser_profiles::named_profile_called(&app.settings_store.loaded().browser, name)
    }

    /// **What `caller`'s browser pane `pane` is on** (`ToolHost::browser_pane_profile`): a Blank,
    /// or a named profile as the door asks for it.
    ///
    /// # Errors
    ///
    /// [`CallRefusal::NoSuchPane`], [`CallRefusal::NotYours`]; a named profile gone since is
    /// [`CallRefusal::NoSuchPane`] too, for no door can be asked for it.
    #[allow(
        dead_code,
        reason = "T-05-BROWSER-TOOLS until 2027-01-31: ticket 24's tool host's `browser_pane_profile`, wired by this ticket once 24's host is merged"
    )]
    pub(crate) fn agent_browser_profile(
        &self,
        caller: &ToolCaller,
        pane: BrowserPaneId,
    ) -> Result<PaneProfileFacts, CallRefusal> {
        let (window, leaf) = self.callers_browser(caller, pane)?;
        let web = self.seat_of(window, leaf).ok_or(CallRefusal::NoSuchPane)?;
        match web.pane_profile() {
            browser_profiles::PaneProfile::Named(id) => {
                let app = self.app.as_ref().ok_or(CallRefusal::NoSuchPane)?;
                browser_profiles::named_profile_of(&app.settings_store.loaded().browser, &id)
                    .map(PaneProfileFacts::Named)
                    .ok_or(CallRefusal::NoSuchPane)
            }
            browser_profiles::PaneProfile::Blank | browser_profiles::PaneProfile::Own => {
                Ok(PaneProfileFacts::Blank)
            }
        }
    }

    /// **`browser_navigate`, `browser_read`, `browser_screenshot`, `browser_act`, and a proposal's
    /// two steps** (`ToolHost::browser_page`): the checks of the moment, then the engine asked;
    /// the answer is queued when it comes ([`PageTools::take_answers`]).
    ///
    /// # Errors
    ///
    /// Why nothing was asked of the page.
    #[allow(
        dead_code,
        reason = "T-05-BROWSER-TOOLS until 2027-01-31: ticket 24's tool host's `browser_page`, wired by this ticket once 24's host is merged"
    )]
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
        let address = web.current_address().filter(|address| !address.is_empty());
        let browser = &app.settings_store.loaded().browser;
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
                let address =
                    address.ok_or_else(|| refused(CallRefusal::PageChanged, NO_PAGE_YET))?;
                let (_, found) = named_element(&app.page_tools.reads, pane, &action, document)?;
                (
                    Some(act_request(&address, &found, &action)),
                    Step::Act { perform: false },
                    None,
                )
            }
            BrowserPageCall::Prepare(action) => {
                if !web.on_the_glass() {
                    return Err(refused(CallRefusal::PaneNotShown, PANE_NOT_SHOWN));
                }
                let address =
                    address.ok_or_else(|| refused(CallRefusal::PageChanged, NO_PAGE_YET))?;
                let (read, found) = named_element(&app.page_tools.reads, pane, &action, document)?;
                let request = PageToolRequest::Locate(ElementAt {
                    href: address.clone(),
                    element: found.element.clone(),
                    frame: found.frame.clone(),
                    fingerprint: found.fingerprint.clone(),
                })
                .to_json(PAGE_TOOL_LIMITS);
                let profile = match &profile {
                    PaneProfileFacts::Named(named) => Some(named.resource.clone()),
                    PaneProfileFacts::Blank => None,
                };
                (
                    Some(request),
                    Step::Locate(Preparing {
                        pane,
                        profile,
                        address,
                        document,
                        read,
                        found,
                        action,
                    }),
                    None,
                )
            }
            BrowserPageCall::Perform(record) => {
                let record: &ProposalRecord = &record;
                // **What the card showed is what runs**: the profile, the document and the address
                // as the record froze them, or nothing — and the script checks the element.
                let profile_now = match &profile {
                    PaneProfileFacts::Named(named) => Some(named.resource.clone()),
                    PaneProfileFacts::Blank => None,
                };
                if record.pane != pane
                    || profile_now != record.profile
                    || record.document != document
                    || address.as_deref() != Some(record.address.as_str())
                {
                    return Err(refused(CallRefusal::PageChanged, PROPOSAL_PAGE_CHANGED));
                }
                let found = ReadElement {
                    element: record.element.clone(),
                    role: record.role.clone(),
                    name: record.name.clone(),
                    value: None,
                    frame: record.frame.clone(),
                    fingerprint: record.fingerprint.clone(),
                };
                let action = PageAction {
                    read: record.read.clone(),
                    element: record.element.clone(),
                    action: record.action,
                    text: record.text.clone(),
                    submit: record.submit,
                };
                (
                    Some(act_request(&record.address, &found, &action)),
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
            step,
        });
        Ok(())
    }

    /// **`browser_navigate`**: an http or https address, through `webnav::address_bar` and then the
    /// seat's machine and its navigation gate — answered when the page loads, or when the gate
    /// refuses it. A navigation waiting on the same pane is answered `superseded`.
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
        let earlier: Vec<OperationId> = runtime
            .app
            .page_tools
            .navigations
            .iter()
            .filter(|(_, held)| *held == pane)
            .map(|(held, _)| *held)
            .collect();
        for superseded in earlier {
            runtime
                .app
                .page_tools
                .navigations
                .retain(|(held, _)| *held != superseded);
            runtime.app.page_tools.answer(
                superseded,
                BrowserAnswer::Refused(refused(CallRefusal::Superseded, SUPERSEDED)),
            );
        }
        runtime.app.page_tools.navigations.push((operation, pane));
        if let Err(error) = runtime.navigate_an_agent_browser(leaf, &target) {
            runtime
                .app
                .page_tools
                .navigations
                .retain(|(held, _)| *held != operation);
            return Err(refused(CallRefusal::BrowserFailed, &format!("{error:#}")));
        }
        Ok(())
    }

    /// **A page call withdrawn before its answer** (`ToolHost::withdraw_browser_page`).
    #[allow(
        dead_code,
        reason = "T-05-BROWSER-TOOLS until 2027-01-31: ticket 24's tool host's `withdraw_browser_page`, wired by this ticket once 24's host is merged"
    )]
    pub(crate) fn withdraw_agent_browser_page(&mut self, operation: OperationId) {
        if let Some(app) = self.app.as_mut() {
            app.page_tools.withdraw(operation);
        }
    }

    /// **Once a turn** (beside the agents' browsers' own settle): an ask on a pane that no longer
    /// stands is answered, and the pane told to the grant door.
    pub(crate) fn settle_agent_page_tools(&mut self) {
        let standing: Vec<BrowserPaneId> = self
            .windows
            .in_order()
            .flat_map(|(_, window)| window.web.values().map(webhost::WebSeat::browser_pane))
            .collect();
        if let Some(app) = self.app.as_mut() {
            app.page_tools.settle(&standing);
        }
    }
}

impl<B: Backend> crate::Runtime<'_, B> {
    /// **Load `target` in the agent's pane on `leaf`** (`browser_navigate`): through the seat's
    /// machine, as the address bar's commit goes, so through its navigation gate.
    pub(crate) fn navigate_an_agent_browser(
        &mut self,
        leaf: LeafId,
        target: &str,
    ) -> anyhow::Result<()> {
        let window = &mut *self.window;
        let outcomes = window
            .web
            .get_mut(&leaf)
            .map(|web| web.navigate_for_its_agent(target, &window.compositor))
            .unwrap_or_default();
        self.apply_web_outcomes(leaf, outcomes)
    }

    /// **What a seat said that a browser tool waits on** (0.5.0 T-05-BROWSER-TOOLS): a script's
    /// answer, a picture, a page loaded, a navigation refused — each answered to the call it is
    /// for, and nothing else.
    pub(crate) fn agent_page_heard(&mut self, leaf: LeafId, outcome: &webhost::WebOutcome) {
        let Some(web) = self.window.web.get(&leaf) else {
            return;
        };
        let pane = web.browser_pane();
        match outcome {
            webhost::WebOutcome::Loaded { uri, arrived } => {
                let title = web.page().title.clone();
                let tools = &mut self.app.page_tools;
                let waiting: Vec<OperationId> = tools
                    .navigations
                    .iter()
                    .filter(|(_, held)| *held == pane)
                    .map(|(operation, _)| *operation)
                    .collect();
                tools.navigations.retain(|(_, held)| *held != pane);
                for operation in waiting {
                    let answer = if *arrived {
                        BrowserAnswer::Navigated {
                            url: uri.clone(),
                            title: title.clone(),
                        }
                    } else {
                        BrowserAnswer::Failed {
                            detail: "The page did not load.".to_owned(),
                        }
                    };
                    tools.answer(operation, answer);
                }
            }
            webhost::WebOutcome::Refused(_) => {
                let tools = &mut self.app.page_tools;
                let waiting: Vec<OperationId> = tools
                    .navigations
                    .iter()
                    .filter(|(_, held)| *held == pane)
                    .map(|(operation, _)| *operation)
                    .collect();
                tools.navigations.retain(|(_, held)| *held != pane);
                for operation in waiting {
                    tools.answer(
                        operation,
                        BrowserAnswer::Refused(refused(
                            CallRefusal::NavigationRefused,
                            NAVIGATION_REFUSED,
                        )),
                    );
                }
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
        let perform = matches!(asked.step, Step::Act { perform: true });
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
        let answered = match (asked.step, parsed) {
            (_, PageToolAnswer::Refused { why }) => {
                BrowserAnswer::Refused(script_refusal(&why, perform))
            }
            (
                Step::Read { outline, document },
                PageToolAnswer::Read {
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
                    role,
                    name,
                    rect,
                    viewport,
                    ..
                },
            ) => {
                // The element is where the page now shows it: the picture is taken next, its
                // place on it kept as fractions of the viewport.
                let [width, height] = viewport;
                let element = if width > 0.0 && height > 0.0 {
                    [
                        rect[0] / width,
                        rect[1] / height,
                        rect[2] / width,
                        rect[3] / height,
                    ]
                } else {
                    [0.0; 4]
                };
                let next = self.app.page_tools.mint_ask();
                let asked_picture = self
                    .window
                    .web
                    .get(&leaf)
                    .ok_or_else(|| PANE_CLOSED.to_owned())
                    .and_then(|web| web.ask_page_picture(next, bt_platform::PictureFormat::Png));
                match asked_picture {
                    Ok(()) => {
                        self.app.page_tools.asks.push(PageAsk {
                            ask: next,
                            operation: asked.operation,
                            pane,
                            step: Step::Picture {
                                preparing,
                                role,
                                name,
                                element,
                            },
                        });
                        return;
                    }
                    Err(detail) => BrowserAnswer::Failed { detail },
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
        let answered = match asked.step {
            Step::Shot { address, title } => BrowserAnswer::Shot {
                url: address,
                title,
                image: bytes.to_vec(),
                mime_type: "image/jpeg".to_owned(),
            },
            Step::Picture {
                preparing,
                role,
                name,
                element,
            } => {
                let record = ProposalRecord {
                    pane: preparing.pane,
                    profile: preparing.profile,
                    address: preparing.address,
                    document: preparing.document,
                    frame: preparing.found.frame.clone(),
                    read: preparing.read,
                    element: preparing.found.element.clone(),
                    role,
                    name,
                    fingerprint: preparing.found.fingerprint.clone(),
                    action: preparing.action.action,
                    text: preparing.action.text,
                    submit: preparing.action.submit,
                    picture: picture_digest(bytes),
                };
                self.app.page_tools.pictures.push((
                    asked.operation,
                    ProposalPicture {
                        png: bytes.to_vec(),
                        digest: record.picture.clone(),
                        element,
                        decoded: None,
                    },
                ));
                // Decoded off the window thread, by the shrinker the cards' pictures take, to the
                // size the card's record draws it at.
                let size = self
                    .window
                    .web
                    .get(&leaf)
                    .and_then(|web| web.capture_facts().size);
                if let Some(target) = size.and_then(proposal_picture_cell) {
                    let job = crate::web_thumb::ShrinkJob {
                        leaf,
                        ticket: asked.operation.get(),
                        png: bytes.to_vec(),
                        target: Some(target),
                        product: crate::web_thumb::Product::Proposal,
                    };
                    self.page_shrinker().send(job);
                }
                BrowserAnswer::Prepared(record)
            }
            _ => BrowserAnswer::Failed {
                detail: "The page answered a call it was not asked.".to_owned(),
            },
        };
        self.app.page_tools.answer(asked.operation, answered);
    }
}

#[cfg(test)]
#[path = "agent_page_tools_tests.rs"]
mod tests;
