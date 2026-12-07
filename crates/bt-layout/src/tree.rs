//! The layout tree: a binary tree whose only leaf type is a seat.

use crate::geom::Axis;
use crate::metrics::SeatMetrics;
use crate::{LogicalPx, MIN_RATIO_PPM, RATIO_DENOM_PPM};

/// Identity of a seat within one tab's tree.
///
/// Red line L1: this is a *geometry* identity, not a content identity. No
/// session uid, no buffer, no files root ever enters the solver — content moving
/// house produces no layout event, and a layout change produces no content event.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct SeatId(pub u64);

/// Identity of a split node.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct SplitId(pub u64);

/// The family of seats.
///
/// The extension seam of §1.1 is exactly two things: a row in
/// [`SeatMetrics`](crate::SeatMetrics) (its minimum sizes and its extent class),
/// and a variant here. The tree, the allocation formulas and the determinism
/// rules do not change when a new pane kind arrives — that is the point.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum SeatKind {
    Terminal,
    Files,
    Preview,
    /// A leaf that was loaded from a persisted tree whose `kind` this build does
    /// not recognise.
    ///
    /// §1.1 / §5 constraint 2: an unknown kind degrades *per leaf* into a
    /// visible placeholder rather than losing the tree, and it must not be
    /// silently turned into a terminal.
    Placeholder,
}

/// How a seat's extent is decided along an axis (§1.3).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum ExtentClass {
    /// A share of what is left, by ratio, on both axes.
    Flex,
    /// Pixels along `Row`, full slot along `Col`.
    ///
    /// Fixedness holds only on the row axis: a files column dropped into a
    /// vertical slot fills that slot's width. A column of *only* fixed subtrees
    /// is still fixed, at its widest member — without that, two stacked files
    /// columns balloon to half the window (a bug the prototype actually shipped).
    FixedAlongRow,
    /// Reserved: extent from the content's intrinsic size. No member today.
    ///
    /// Named because §1.3 tabulates three classes; it behaves as [`Flex`] until
    /// a member exists, which is honest — there is no intrinsic size to ask for.
    ///
    /// [`Flex`]: ExtentClass::Flex
    ReservedIntrinsic,
}

impl ExtentClass {
    /// Whether this class is fixed along `axis`.
    #[must_use]
    pub fn is_fixed_along(self, axis: Axis) -> bool {
        matches!(self, ExtentClass::FixedAlongRow) && axis == Axis::Row
    }
}

/// A leaf.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Seat {
    pub id: SeatId,
    pub kind: SeatKind,
    /// The row-axis pixel width of a fixed seat. Ignored for flex kinds.
    ///
    /// Durable (§5). `None` means "this kind's default".
    pub fixed_extent: Option<LogicalPx>,
    /// Whether a preview seat is pinned. Durable (§5); consumed by the
    /// preview-landing edit of §1.3, never by the allocator.
    pub pinned: bool,
}

impl Seat {
    /// A seat of `kind` with default geometry.
    #[must_use]
    pub fn new(id: SeatId, kind: SeatKind) -> Self {
        Self {
            id,
            kind,
            fixed_extent: None,
            pinned: false,
        }
    }

    /// The same seat with an explicit fixed extent.
    #[must_use]
    pub fn with_fixed_extent(mut self, extent: LogicalPx) -> Self {
        self.fixed_extent = Some(extent);
        self
    }

    /// The same seat, pinned.
    #[must_use]
    pub fn pinned(mut self) -> Self {
        self.pinned = true;
        self
    }

    /// This seat's fixed width along the row axis, if its kind is fixed there.
    ///
    /// §2.3: `max(fixed_extent, min_size(kind, Row))` — a fixed column is never
    /// narrower than its own honest minimum.
    ///
    /// **The one place a band becomes a number**, which is why the table's
    /// reduction is applied here: a column the reader has dragged wider carries
    /// its width on the seat and a column that has never been touched carries it
    /// on the table, and a card has to shrink both by the same sixth or the two
    /// disagree. Reducing before the clamp, because the clamp is against *this*
    /// table's minimum and a card's minimum is a card's.
    #[must_use]
    pub fn fixed_width(&self, metrics: &SeatMetrics, axis: Axis) -> Option<LogicalPx> {
        if !metrics.extent_class(self.kind).is_fixed_along(axis) {
            return None;
        }
        let want = self
            .fixed_extent
            .unwrap_or_else(|| metrics.default_fixed_extent(self.kind));
        Some(
            metrics
                .reduce_band(want)
                .max(metrics.min_size(self.kind, axis)),
        )
    }
}

/// The share one side of a split takes, in parts per million.
///
/// §2.4, user ruling 3 of 2026-08-03. Integers because D3 wants bit-identical
/// arithmetic, and ppm because it is the cheapest integer that is accurate
/// enough: the quantisation error across a 4K width is under 0.004px, well below
/// one physical pixel, while a rational pair would need reducing and
/// cross-multiplying for no gain.
///
/// Both endpoints of `(0, 1)` are excluded *by the type*: a zero-extent seat is
/// something [`Presentation::Collapsed`] or a close says, never something a
/// ratio says (red line L4).
///
/// [`Presentation::Collapsed`]: crate::Presentation::Collapsed
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Ratio(u32);

impl Ratio {
    /// Half and half — the birth ratio of a fresh split, before its run is
    /// rebalanced.
    pub const HALF: Self = Self(RATIO_DENOM_PPM / 2);

    /// A ratio from parts per million, rejecting the excluded endpoints.
    #[must_use]
    pub const fn from_ppm(ppm: u32) -> Option<Self> {
        if ppm >= MIN_RATIO_PPM && ppm <= RATIO_DENOM_PPM - MIN_RATIO_PPM {
            Some(Self(ppm))
        } else {
            None
        }
    }

    /// A ratio from parts per million, clamped into the domain.
    ///
    /// §5 constraint 2: a persisted tree carrying an illegal ratio is clamped,
    /// not rejected — one bad number must not cost the whole tree.
    #[must_use]
    pub const fn clamped_from_ppm(ppm: u32) -> Self {
        if ppm < MIN_RATIO_PPM {
            Self(MIN_RATIO_PPM)
        } else if ppm > RATIO_DENOM_PPM - MIN_RATIO_PPM {
            Self(RATIO_DENOM_PPM - MIN_RATIO_PPM)
        } else {
            Self(ppm)
        }
    }

    /// The canonical representation: parts per million.
    ///
    /// §5 constraint 1: persistence writes *this* `u32` and reads it back
    /// unchanged. Serialising it as a decimal or a JSON float breaks the
    /// round-trip on multi-column layouts.
    #[must_use]
    pub const fn ppm(self) -> u32 {
        self.0
    }

    /// `avail * ratio`, multiply-then-divide so the division happens once.
    pub(crate) fn apply(self, avail: LogicalPx) -> LogicalPx {
        let numer = i128::from(avail.subpixels()) * i128::from(self.0);
        LogicalPx::from_subpixels((numer / i128::from(RATIO_DENOM_PPM)) as i64)
    }

    /// The ratio that gives `a` out of `a + b` of the space, clamped into the
    /// domain.
    ///
    /// The two weights are integers — column counts when a run is rebalanced,
    /// shares out of `SHARE_DENOM` when a move settles one — and the callers
    /// are required to hand a pair that is not `0:0`, which is not a division
    /// anybody can name a ratio for.
    pub(crate) fn from_parts(a: u128, b: u128) -> Self {
        let total = a + b;
        debug_assert!(total > 0, "a ratio has no meaning between two nothings");
        let ppm = (a * u128::from(RATIO_DENOM_PPM) / total) as u32;
        Self::clamped_from_ppm(ppm)
    }
}

/// A node of the layout tree.
///
/// Binary, not n-ary (§1.2, structural). Every ruled edit is a binary edit — an
/// edge drop halves a leaf, the centre swaps, a close promotes a sibling — and
/// the n-ary feel of "a row of equal panes" is recovered by the [`run`] concept,
/// which is a transitive closure over same-direction splits rather than a node.
/// Promoting runs to n-ary nodes would erase the structural difference between
/// "split this pane" and "add a column to this row", two gestures the UI-UX
/// ruling keeps apart.
///
/// [`run`]: crate::members
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum LayoutNode {
    Split {
        id: SplitId,
        dir: Axis,
        ratio: Ratio,
        a: Box<LayoutNode>,
        b: Box<LayoutNode>,
    },
    Seat(Seat),
}

impl LayoutNode {
    /// A leaf.
    #[must_use]
    pub fn seat(seat: Seat) -> Self {
        LayoutNode::Seat(seat)
    }

    /// A split of two subtrees at the birth ratio.
    #[must_use]
    pub fn split(id: SplitId, dir: Axis, a: LayoutNode, b: LayoutNode) -> Self {
        Self::split_at(id, dir, Ratio::HALF, a, b)
    }

    /// A split of two subtrees at an explicit ratio.
    #[must_use]
    pub fn split_at(id: SplitId, dir: Axis, ratio: Ratio, a: LayoutNode, b: LayoutNode) -> Self {
        LayoutNode::Split {
            id,
            dir,
            ratio,
            a: Box::new(a),
            b: Box::new(b),
        }
    }

    /// The seats of this subtree in in-order.
    ///
    /// D2: output order is a function of the tree, never of an iteration order.
    #[must_use]
    pub fn seats_in_order(&self) -> Vec<&Seat> {
        self.seat_walk().collect()
    }

    /// **The seats of this subtree in in-order, one at a time** — [`Self::seats_in_order`]'s
    /// order, walked as it is asked for: a reader that stops after its first few seats walks no
    /// further and holds no list of the rest (a stack as deep as the tree is all it keeps).
    #[must_use]
    pub fn seat_walk(&self) -> SeatWalk<'_> {
        SeatWalk { stack: vec![self] }
    }

    pub(crate) fn walk_in_order<'a>(&'a self, f: &mut impl FnMut(&'a Seat)) {
        match self {
            LayoutNode::Seat(seat) => f(seat),
            LayoutNode::Split { a, b, .. } => {
                a.walk_in_order(f);
                b.walk_in_order(f);
            }
        }
    }

    pub(crate) fn walk_splits(&self, f: &mut impl FnMut(SplitId, Ratio)) {
        if let LayoutNode::Split {
            id, ratio, a, b, ..
        } = self
        {
            f(*id, *ratio);
            a.walk_splits(f);
            b.walk_splits(f);
        }
    }

    /// Every split's ratio, keyed by id, in in-order. A `Vec` of pairs rather
    /// than a hash map, by red line L8.
    #[must_use]
    pub fn ratios(&self) -> Vec<(SplitId, Ratio)> {
        let mut out = Vec::new();
        self.walk_splits(&mut |id, ratio| out.push((id, ratio)));
        out.sort_unstable_by_key(|(id, _)| *id);
        out
    }

    /// Whether this subtree contains `seat`.
    #[must_use]
    pub fn contains(&self, seat: SeatId) -> bool {
        match self {
            LayoutNode::Seat(s) => s.id == seat,
            LayoutNode::Split { a, b, .. } => a.contains(seat) || b.contains(seat),
        }
    }

    /// The seat with this id, if the tree holds one.
    #[must_use]
    pub fn find_seat(&self, id: SeatId) -> Option<&Seat> {
        match self {
            LayoutNode::Seat(s) => (s.id == id).then_some(s),
            LayoutNode::Split { a, b, .. } => a.find_seat(id).or_else(|| b.find_seat(id)),
        }
    }

    /// Turn a preview seat's pin over, reporting whether it moved.
    ///
    /// A method on the tree rather than a caller reaching in with
    /// `find_seat_mut`, because that door is `pub(crate)`: the pin is durable
    /// state (§5) and the one gesture that writes it is the header's button, so
    /// it gets a named verb the way every other durable change does. The kind is
    /// checked here, not at the call site — nothing but a preview has a pin, and
    /// a terminal quietly acquiring one would persist and come back.
    #[must_use]
    pub fn toggle_preview_pin(&mut self, id: SeatId) -> bool {
        match self.find_seat_mut(id) {
            Some(seat) if seat.kind == SeatKind::Preview => {
                seat.pinned = !seat.pinned;
                true
            }
            _ => false,
        }
    }

    pub(crate) fn find_seat_mut(&mut self, id: SeatId) -> Option<&mut Seat> {
        match self {
            LayoutNode::Seat(s) => (s.id == id).then_some(s),
            LayoutNode::Split { a, b, .. } => a.find_seat_mut(id).or_else(|| b.find_seat_mut(id)),
        }
    }

    /// The number of seats.
    #[must_use]
    pub fn seat_count(&self) -> usize {
        match self {
            LayoutNode::Seat(_) => 1,
            LayoutNode::Split { a, b, .. } => a.seat_count() + b.seat_count(),
        }
    }
}

/// **A subtree's seats in in-order, walked lazily** ([`LayoutNode::seat_walk`]): the nodes still
/// to visit, the next on top.
#[derive(Debug)]
pub struct SeatWalk<'a> {
    stack: Vec<&'a LayoutNode>,
}

impl<'a> Iterator for SeatWalk<'a> {
    type Item = &'a Seat;

    fn next(&mut self) -> Option<&'a Seat> {
        while let Some(node) = self.stack.pop() {
            match node {
                LayoutNode::Seat(seat) => return Some(seat),
                LayoutNode::Split { a, b, .. } => {
                    self.stack.push(b);
                    self.stack.push(a);
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod seat_walk_tests {
    use super::{LayoutNode, Ratio, Seat, SeatId, SeatKind, SplitId};
    use crate::geom::Axis;

    fn leaf(id: u64, kind: SeatKind) -> LayoutNode {
        LayoutNode::seat(Seat::new(SeatId(id), kind))
    }

    /// RED (Codex's part-2 r3 review, P2-2) — **the walk is the tree's in-order, and stops where
    /// its reader stops**: every seat of a nested tree in [`LayoutNode::seats_in_order`]'s order,
    /// and a reader that takes two has been handed two, with the rest of the tree still unwalked
    /// on the walk's stack rather than in a list.
    #[test]
    fn the_seat_walk_is_the_in_order_and_stops_with_its_reader() {
        let tree = LayoutNode::split_at(
            SplitId(1),
            Axis::Row,
            Ratio::HALF,
            LayoutNode::split_at(
                SplitId(2),
                Axis::Col,
                Ratio::HALF,
                leaf(1, SeatKind::Terminal),
                leaf(2, SeatKind::Preview),
            ),
            LayoutNode::split_at(
                SplitId(3),
                Axis::Col,
                Ratio::HALF,
                leaf(3, SeatKind::Preview),
                leaf(4, SeatKind::Terminal),
            ),
        );
        let walked: Vec<SeatId> = tree.seat_walk().map(|seat| seat.id).collect();
        let listed: Vec<SeatId> = tree.seats_in_order().iter().map(|seat| seat.id).collect();
        assert_eq!(walked, [SeatId(1), SeatId(2), SeatId(3), SeatId(4)]);
        assert_eq!(walked, listed);
        let mut walk = tree.seat_walk();
        assert_eq!(walk.next().map(|seat| seat.id), Some(SeatId(1)));
        assert_eq!(walk.next().map(|seat| seat.id), Some(SeatId(2)));
        assert_eq!(
            walk.stack.len(),
            1,
            "the right half is still one unwalked node"
        );
    }
}
