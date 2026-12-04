use std::{
    fmt,
    io::{self, Cursor, Read},
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
    time::{Duration, UNIX_EPOCH},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use bt_doc::svg::SvgRasterError;
use image::{ImageFormat, ImageReader, Limits, codecs::png::PngDecoder};
use rayon::prelude::*;

/// Maximum decoded file payload accepted from OSC 1337. The streaming adapter applies the
/// corresponding encoded bound before a worker task is allocated.
pub const MAX_INLINE_IMAGE_BYTES: usize = 8 * 1024 * 1024;
pub(crate) const MAX_INLINE_IMAGE_BASE64_BYTES: usize = MAX_INLINE_IMAGE_BYTES.div_ceil(3) * 4;
/// Keep a compressed image from expanding into an unbounded CPU/GPU artifact.
pub const MAX_INLINE_IMAGE_RGBA_BYTES: u64 = 64 * 1024 * 1024;
/// **What a picture *file* somebody asked to look at may weigh** (owner's ruling
/// 2026-09-12).
///
/// 64 MiB, the same number [`MAX_BACKGROUND_IMAGE_BYTES`] is set to and for the
/// same reading of the same question: the largest ordinary camera JPEG in
/// circulation — a 100 MP medium-format frame at maximum quality — is under 60
/// MB, and everything above that is a scan, a render or a wrong file.
///
/// **It is deliberately not [`MAX_INLINE_IMAGE_BYTES`]**, which is what the
/// local-file lane used to read behind. Eight megabytes is the honest allowance
/// for a picture a shell *pastes into a scrollback*: it arrives unasked, it may
/// arrive a hundred times in a screenful, and it costs a texture each. A file in
/// the files column is the opposite object in every one of those respects —
/// there is one of it, a hand named it, and the read is transient because the
/// bytes are dropped the moment the pixels exist — and a phone photograph or a
/// 4K screenshot is five to fifteen megabytes, so the terminal's allowance
/// refused the ordinary case of the other lane. The OSC 1337 payload cap stays
/// where it is, because that one really is a byte stream nobody asked for, and
/// [`MAX_INLINE_IMAGE_BASE64_BYTES`] follows *it* and not this.
pub const MAX_LOCAL_IMAGE_FILE_BYTES: u64 = 64 * 1024 * 1024;
/// **How many bytes of remembered decodes [`InlineImageDecoder`] may hold**
/// (review row R1-8, adversarial review 2026-09-08).
///
/// 128 MiB, and the number follows from what this map is *for*. It is a memo and
/// not a store: every picture in it is also held by whoever asked for it, so its
/// whole job is to save a second read of a file that has not changed. A memo
/// that grows past the pictures actually on the glass has stopped saving
/// anything and started keeping things — which is what it did, without limit,
/// for the life of the process. Two of the largest single decode this crate will
/// admit ([`MAX_INLINE_IMAGE_RGBA_BYTES`]) is the ceiling, and an ordinary
/// screenful of inline pictures is a long way under it.
///
/// **Two is still two after the owner's ruling of 2026-09-12**, which raised the
/// length a picture file may have and left the pixel budget where it was: a
/// picture over [`MAX_INLINE_IMAGE_RGBA_BYTES`] is reduced to fit it before it
/// is remembered, so what this counts is the reduced bytes and the largest
/// single entry has not moved.
pub const MAX_LOCAL_IMAGE_MEMO_BYTES: u64 = 128 * 1024 * 1024;
const MAX_OSC_1337_FILE_HEADER_BYTES: usize = 4 * 1024;
/// How many bytes of an `OSC 1337;<key>` are read before the key is abandoned.
///
/// The same bound the file header gets, because it is the same bound: everything before the first
/// `=` of an `OSC 1337` payload is one key, and a payload that reaches this without producing one
/// is not a sequence this terminal has a name for.
const MAX_OSC_1337_KEY_BYTES: usize = MAX_OSC_1337_FILE_HEADER_BYTES;
/// How many bytes of a `RequestAttention=` value are kept.
///
/// The four words iTerm2 defines are nine bytes at their longest, so this is not a truncation
/// anything real can reach — it is the guarantee that an unterminated sequence cannot grow a
/// buffer. A value that reaches it cannot equal any of the four and is therefore already unknown.
const MAX_OSC_1337_ATTENTION_VALUE_BYTES: usize = 64;
/// Bound on the `file://` URI an OSC 7 report may carry. A Windows extended-length path tops out
/// at 32767 UTF-16 units, but a working directory that percent-encodes past this is not a
/// directory this terminal will resolve relative text against; the report is dropped whole rather
/// than truncated into a different directory.
const MAX_OSC_7_URI_BYTES: usize = 4 * 1024;

/// How much text one `OSC 9` / `OSC 777;notify` payload may carry.
///
/// A kilobyte, and it is a bound on a *message a person reads*: Windows renders a toast in two
/// lines and clips the rest, so anything past this could not be read even if it were kept. The
/// number matters because these two sequences are the first ones whose payload is arbitrary text
/// from the far end of a pipe — everything else this scanner holds is a URI, a marker letter or a
/// pair of integers.
const MAX_OSC_NOTIFICATION_BYTES: usize = 1024;

/// How many bytes of an OSC this scanner does **not** own it will hold before dropping the
/// sequence.
///
/// Everything with a number this scanner recognises is already bounded a few lines above. Every
/// other number — a window title, an `OSC 8` hyperlink target, an `OSC 52` clipboard store —
/// belongs to the vendored parser behind this one, and that parser keeps its payload in a `Vec`
/// with no ceiling of its own while the `std` feature is on. So the ceiling is applied here, at
/// the one place every byte from the child passes through, and it covers the parser behind it as
/// well as this one.
///
/// Sixty-four kibibytes is far past anything real: the longest hyperlink target anybody sends is
/// a few hundred bytes and a window title is a line of text. A sequence that reaches this is not
/// a title or a target, and it is dropped **whole** — the same rule the four sequences above
/// follow, for the same reason, because half a URI names a different page. Whole is also the only
/// choice available: there is no byte that takes a parser out of a string state *without*
/// dispatching what it has already collected (`vte-0.15.0/src/lib.rs` `advance_osc_string`), so a
/// sequence this scanner has begun passing on can no longer be recalled. It is held here until it
/// terminates instead, which is what makes the ceiling a ceiling.
pub(crate) const MAX_UNOWNED_OSC_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InlineImageTask {
    pub occurrence_id: u64,
    pub source: InlineImageSource,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum InlineImageSource {
    Osc1337(Vec<u8>),
    LocalPath(PathBuf),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DecodedInlineImage {
    pub occurrence_id: u64,
    /// Stable content identity. The `image:` prefix keeps it disjoint from math render keys in the
    /// shared GPU texture LRU.
    pub key: String,
    pub rgba: Arc<[u8]>,
    pub width_px: u32,
    pub height_px: u32,
    /// **How large the picture in the file is, when these pixels are a reduction
    /// of it** (owner's ruling 2026-09-12) — `None` when they are the file's own
    /// pixels, which is the ordinary answer.
    ///
    /// A picture whose decode is over [`MAX_INLINE_IMAGE_RGBA_BYTES`] is
    /// resampled down to fit it rather than refused ([`size_within_rgba_budget`]),
    /// so for a 24 MP photograph `width_px`/`height_px` are no longer what the
    /// file holds. Both numbers are true and they answer different questions —
    /// the same parting a video's frame makes against its recording — so the one
    /// about the *file* is carried beside the one about the pixels instead of
    /// being lost at the moment the resample happens, which is the only moment
    /// anybody knows it.
    pub native_size: Option<(u32, u32)>,
    /// GIF and APNG are deliberately decoded as one static frame.
    pub animated: bool,
}

/// Resample a native decode into the exact pixel box the current layout will show it in.
///
/// A band hands the renderer display-resolution pixels, never the native decode: a 3840x2400
/// wallpaper shown 1280px wide is 35 MiB of texture for 4 MiB of visible detail, and two of those
/// evict each other out of the GPU texture budget on every frame. Resampling is worker-only work —
/// see `scale_inline_image`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InlineImageScaleTask {
    pub occurrence_id: u64,
    /// Identity of the native decode this request resamples. A completion whose content key no
    /// longer matches the record's decode is a stale answer to a superseded question.
    pub content_key: String,
    pub rgba: Arc<[u8]>,
    pub width_px: u32,
    pub height_px: u32,
    pub display_width_px: u32,
    pub display_height_px: u32,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScaledInlineImage {
    pub occurrence_id: u64,
    pub content_key: String,
    /// `<content key>@<width>x<height>`. The display size is part of the texture identity, so a
    /// zoom or DPI change asks the shared GPU LRU a different question and gets a re-raster
    /// instead of a stale raster stretched by the sampler.
    pub key: String,
    pub rgba: Arc<[u8]>,
    pub width_px: u32,
    pub height_px: u32,
}

/// The texture identity of one content at one display size.
pub fn display_texture_key(content_key: &str, width_px: u32, height_px: u32) -> String {
    format!("{content_key}@{width_px}x{height_px}")
}

/// Resample a decoded image into its display box with a Lanczos3 kernel.
///
/// Worker-only: a wallpaper-sized downscale costs tens of milliseconds, which is exactly why the
/// event thread hands this out instead of doing it inline. The native decode stays in the
/// decoder's cache, so a later display size is one resample and never a second disk read.
///
/// **The pass itself runs across the machine's cores** (user ruling 2026-08-25) — see
/// [`resize_lanczos3_rgba8`]. A single-threaded Lanczos3 over a 4000×3000 decode measured
/// 0.21–0.78 s on this host, which is the whole of the "a zoom takes half a second to settle"
/// report; the arithmetic is embarrassingly parallel by output row and was serial only because
/// that is how `image::imageops::resize` happens to be written.
pub fn scale_inline_image(task: &InlineImageScaleTask) -> ScaledInlineImage {
    let key = display_texture_key(
        &task.content_key,
        task.display_width_px,
        task.display_height_px,
    );
    let native = (task.width_px, task.height_px);
    let display = (task.display_width_px, task.display_height_px);
    let rgba = if native == display {
        Arc::clone(&task.rgba)
    } else {
        Arc::from(resize_lanczos3_rgba8(
            &task.rgba,
            task.width_px,
            task.height_px,
            task.display_width_px,
            task.display_height_px,
        ))
    };
    ScaledInlineImage {
        occurrence_id: task.occurrence_id,
        content_key: task.content_key.clone(),
        key,
        rgba,
        width_px: task.display_width_px,
        height_px: task.display_height_px,
    }
}

/// The sinc function, and the Lanczos window of 3 built from it.
///
/// **Transcribed from `image::imageops::sample` rather than derived**, down to the
/// order of the multiply — see [`resize_lanczos3_rgba8`] for why every f32 here has
/// to land on the same bit the serial resampler landed on.
fn sinc(t: f32) -> f32 {
    let a = t * std::f32::consts::PI;
    if t == 0.0 { 1.0 } else { a.sin() / a }
}

fn lanczos3_kernel(x: f32) -> f32 {
    const SUPPORT: f32 = 3.0;
    if x.abs() < SUPPORT {
        sinc(x) * sinc(x / SUPPORT)
    } else {
        0.0
    }
}

/// The cores this lane is allowed to spread a pass over, in the band it has
/// always run in.
///
/// **A pool of its own rather than rayon's global one, and the reason is the
/// band.** The resample lane has run below normal priority since it existed, so
/// that a wallpaper-sized pass cannot take the window thread's cores; spreading
/// that pass over every core at *normal* priority would undo the discipline in
/// the act of speeding the lane up. Windows gives a new thread `Normal`
/// whatever its creator stands in, so the band has to be said by whoever makes
/// the threads — and rayon's global pool belongs to the whole process, which in
/// this program also means typst's layout. A pool this crate owns is a pool this
/// crate can dress.
///
/// It is not a hypothetical. With the pass on the global pool at normal
/// priority, an existing wall-clock ratio test in this very crate
/// (`session::tests::a_pathological_dollar_screen_arms_nothing_where_the_site_can_never_answer_yes`,
/// which times a sub-millisecond window while twenty other tests run) failed one
/// run in three, against twenty clean runs of the same suite without this
/// change. A test binary is not a product, but it is a machine with other work
/// on it, which is exactly what the band is for.
///
/// **The band is the host's to say** (`crate::host`): every thread of the pool
/// runs the hook the host installed with
/// [`install_pool_thread_start`](crate::install_pool_thread_start) before it
/// takes any work, and Folio's desktop build installs the step below normal. A
/// host that installed none gets threads that run no hook.
///
/// Built once, on the first pass big enough to want it — see
/// [`worth_the_machine`], which is why a program that never resamples anything
/// large never starts these threads at all. A pool that cannot be built is not
/// worth refusing a picture over: the pass then runs on the calling thread,
/// which is what it did before this ruling.
fn resample_pool() -> Option<&'static rayon::ThreadPool> {
    static POOL: OnceLock<Option<rayon::ThreadPool>> = OnceLock::new();
    POOL.get_or_init(|| build_resample_pool(crate::host::pool_thread_start()))
        .as_ref()
}

/// The resample pool, its threads named and each running `start` first when there is one.
fn build_resample_pool(start: Option<fn()>) -> Option<rayon::ThreadPool> {
    let builder =
        rayon::ThreadPoolBuilder::new().thread_name(|index| format!("bt-image-resample-{index}"));
    match start {
        Some(start) => builder.start_handler(move |_| start()),
        None => builder,
    }
    .build()
    .ok()
}

/// Whether a pass is big enough to be worth waking other cores for.
///
/// **"Too small" has to mean *not touching the pool*, not merely *not
/// splitting*:** every `ParallelIterator` installs into a pool even when it ends
/// up running as one job, and installing is what starts that pool's threads. So
/// the decision is a branch, and below it the lane is exactly the code it was
/// before this ruling — one thread, one pass.
///
/// **The size that matters is the work, not the picture that comes out.** A
/// separable resample reads roughly `src_w × src_h` samples in the vertical pass
/// and writes roughly `dst_w × dst_h` in the horizontal one, so a 4000×3000
/// photograph fitted into a 400×300 corner is a *large* pass with a tiny
/// destination — 74 ms of it, measured. A threshold on the destination alone
/// would send exactly that case, which is what a pane resize does, down the
/// slow road.
///
/// A quarter of a million samples is the line: about a megabyte of RGBA either
/// side, which is larger than every favicon, glance thumbnail and inline band
/// this program draws, and about two milliseconds on one thread here. Below it
/// there is nothing to win — the lane already runs on a background worker behind
/// a settle deadline — and something to lose, which is the round trip that hands
/// the work out.
fn worth_the_machine(src_width: u32, src_height: u32, dst_width: u32, dst_height: u32) -> bool {
    const FLOOR_SAMPLES: u64 = 256 * 1024;
    let samples =
        u64::from(src_width) * u64::from(src_height) + u64::from(dst_width) * u64::from(dst_height);
    samples >= FLOOR_SAMPLES
}

/// Rows per task once a pass *is* being split.
///
/// Stated in work and converted to rows, because the lane resamples pictures of
/// every width and a row count would mean something different for each one. A
/// task this size is tens of microseconds — comfortably more than the round trip
/// that hands it out, and small enough that a big pass still reaches every core.
fn parallel_grain_rows(stride: usize) -> usize {
    const GRAIN_BYTES: usize = 64 * 1024;
    GRAIN_BYTES.div_ceil(stride.max(1)).max(1)
}

/// One output sample's window into one source axis: where its taps begin, and the
/// normalised weights that run from there.
struct AxisTaps {
    left: u32,
    weights: Vec<f32>,
}

/// Every output sample's window along one axis, solved once for the whole pass.
///
/// The serial resampler recomputes these inside the loop it also accumulates in,
/// which is exactly what makes that loop unsplittable. Lifting them out is the
/// whole trick: the weights depend only on the two lengths, so they can be solved
/// once, up front, and then read — never written — by every worker at once.
fn lanczos3_axis_taps(src_len: u32, dst_len: u32) -> Vec<AxisTaps> {
    const SUPPORT: f32 = 3.0;
    let ratio = src_len as f32 / dst_len as f32;
    // Upsampling does not widen the kernel: a magnified picture is interpolated at
    // the source's own scale, not blurred at the destination's.
    let sratio = if ratio < 1.0 { 1.0 } else { ratio };
    let src_support = SUPPORT * sratio;
    (0..dst_len)
        .map(|out| {
            // The point in the source that this output sample's *centre* lands on.
            let centre = (out as f32 + 0.5) * ratio;
            let left = (centre - src_support).floor() as i64;
            let left = left.clamp(0, i64::from(src_len) - 1) as u32;
            let right = (centre + src_support).ceil() as i64;
            let right = right.clamp(i64::from(left) + 1, i64::from(src_len)) as u32;
            // Back to the pixel's left edge, because the kernel puts zero at a
            // pixel's centre and the taps are indexed by edge.
            let centre = centre - 0.5;
            let mut weights: Vec<f32> = (left..right)
                .map(|tap| lanczos3_kernel((tap as f32 - centre) / sratio))
                .collect();
            // Normalised, so a window clipped by the picture's edge still sums to
            // one and the border does not darken.
            let sum: f32 = weights.iter().sum();
            for weight in &mut weights {
                *weight /= sum;
            }
            AxisTaps { left, weights }
        })
        .collect()
}

/// Resample one RGBA8 buffer into another size with a Lanczos3 kernel, in parallel.
///
/// **Bit-for-bit what `image::imageops::resize(_, _, _, FilterType::Lanczos3)` returns**
/// — the same two separable passes in the same order (vertical into an f32
/// intermediate, then horizontal back to 8-bit), the same window arithmetic, the same
/// normalisation, the same `clamp` and round on the way out, and above all the same
/// *accumulation order* within each output sample. That last one is not a nicety:
/// f32 addition is not associative, so a resampler that summed its taps in a
/// different order would produce a picture that differs from the old one by a unit
/// here and there, and nothing downstream — a texture key, a golden buffer, a
/// screenshot — could then be compared across the change. Held by
/// [`tests::the_parallel_pass_lands_on_the_same_bits_the_serial_one_did`].
///
/// **What is parallel is the row, not the tap.** Both passes write each output row
/// from a read-only source and a read-only tap table, so the rows are independent and
/// `par_chunks_mut` hands each worker a disjoint slice of the destination. The
/// arithmetic inside a row is untouched — which is also why the serial branch below
/// is not a second resampler: it is the same per-row closure, driven by
/// `chunks_mut` instead.
///
/// **A small pass takes the serial branch**, and takes it all the way — see
/// [`worth_the_machine`]. The cores a big one spreads over, and the band they
/// stand in, are [`resample_pool`]'s.
fn resize_lanczos3_rgba8(
    source: &[u8],
    src_width: u32,
    src_height: u32,
    dst_width: u32,
    dst_height: u32,
) -> Vec<u8> {
    resize_lanczos3_rgba8_across(
        source,
        src_width,
        src_height,
        dst_width,
        dst_height,
        worth_the_machine(src_width, src_height, dst_width, dst_height),
    )
}

/// The pass, with the parallel/serial choice handed in rather than made.
///
/// Split out for one reader: the parity test, which runs the *same* sizes down both
/// branches and demands the same bytes. A threshold that could change the picture
/// depending on how big it happens to be would be the worst kind of bug — invisible
/// in every test that stays on one side of it.
fn resize_lanczos3_rgba8_across(
    source: &[u8],
    src_width: u32,
    src_height: u32,
    dst_width: u32,
    dst_height: u32,
    across_the_machine: bool,
) -> Vec<u8> {
    let dst_len = dst_width as usize * dst_height as usize * 4;
    if src_width == 0 || src_height == 0 || dst_width == 0 || dst_height == 0 {
        // Nothing to sample from, or nowhere to put it. `image::imageops::resize`
        // answers an empty source with a zeroed buffer of the asked size, and a
        // zero-width chunk would panic `par_chunks_mut` besides.
        return vec![0; dst_len];
    }

    // Pass one, vertical: (src_width × src_height) u8 → (src_width × dst_height) f32.
    // The intermediate is float and full source width, which is what keeps the two
    // passes from rounding twice.
    let vertical = lanczos3_axis_taps(src_height, dst_height);
    let src_stride = src_width as usize * 4;
    let mut tall = vec![0.0_f32; src_width as usize * dst_height as usize * 4];
    let down_a_column = |row: &mut [f32], taps: &AxisTaps| {
        for (x, sample) in row.chunks_exact_mut(4).enumerate() {
            let mut sum = [0.0_f32; 4];
            for (tap, weight) in taps.weights.iter().enumerate() {
                let base = (taps.left as usize + tap) * src_stride + x * 4;
                for (channel, total) in sum.iter_mut().enumerate() {
                    *total += f32::from(source[base + channel]) * weight;
                }
            }
            sample.copy_from_slice(&sum);
        }
    };
    match across_the_machine.then(resample_pool).flatten() {
        Some(pool) => pool.install(|| {
            tall.par_chunks_mut(src_stride)
                .zip(vertical.par_iter())
                .with_min_len(parallel_grain_rows(src_stride))
                .for_each(|(row, taps)| down_a_column(row, taps));
        }),
        None => {
            for (row, taps) in tall.chunks_mut(src_stride).zip(vertical.iter()) {
                down_a_column(row, taps);
            }
        }
    }

    // Pass two, horizontal: (src_width × dst_height) f32 → (dst_width × dst_height) u8.
    let horizontal = lanczos3_axis_taps(src_width, dst_width);
    let dst_stride = dst_width as usize * 4;
    let mut out = vec![0_u8; dst_len];
    let along_a_row = |y: usize, row: &mut [u8]| {
        let tall_row = &tall[y * src_stride..(y + 1) * src_stride];
        for (sample, taps) in row.chunks_exact_mut(4).zip(horizontal.iter()) {
            let mut sum = [0.0_f32; 4];
            for (tap, weight) in taps.weights.iter().enumerate() {
                let base = (taps.left as usize + tap) * 4;
                for (channel, total) in sum.iter_mut().enumerate() {
                    *total += tall_row[base + channel] * weight;
                }
            }
            for (out, total) in sample.iter_mut().zip(sum) {
                // A kernel with negative lobes overshoots at an edge, so the
                // clamp is the picture's own range and not a safety net.
                *out = total.clamp(0.0, 255.0).round() as u8;
            }
        }
    };
    match across_the_machine.then(resample_pool).flatten() {
        Some(pool) => pool.install(|| {
            out.par_chunks_mut(dst_stride)
                .enumerate()
                .with_min_len(parallel_grain_rows(dst_stride))
                .for_each(|(y, row)| along_a_row(y, row));
        }),
        None => {
            for (y, row) in out.chunks_mut(dst_stride).enumerate() {
                along_a_row(y, row);
            }
        }
    }
    out
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum InlineImageDecodeError {
    InvalidBase64,
    /// An `OSC 1337` payload past [`MAX_INLINE_IMAGE_BYTES`]. A *file* past its
    /// own allowance is [`Self::FileTooLarge`], which carries the two numbers so
    /// the sentence can name the limit it applied.
    TooLarge,
    /// A picture file past [`MAX_LOCAL_IMAGE_FILE_BYTES`].
    ///
    /// Both numbers, for [`BackgroundImageError::TooLarge`]'s reason: a refusal
    /// that says only "too large" leaves the reader with no way to tell a 70 MB
    /// file from a 700 MB one.
    FileTooLarge {
        bytes: u64,
        limit: u64,
    },
    InvalidPath,
    Io(String),
    /// **The file is held by another program at this moment**
    /// (T-DECODE-UNSTARTED-FILED-AS-A-DECODE-FAILURE): its open or its read was refused because
    /// another handle does not share it ([`bt_effects::file_reads::held_elsewhere`]), in the
    /// operating system's own words. An answer about the moment and not about the file, which is
    /// why it is not [`Self::Io`]: the same read may succeed once the holder lets go, and a
    /// surface that files it asks again within its bound rather than standing on a refusal.
    HeldElsewhere(String),
    UnsupportedFormat,
    Decode(String),
    /// More pixels than the budget in force would hold, **before** any reduction
    /// — for a file that is the transient bound, [`MAX_BACKGROUND_IMAGE_RGBA_BYTES`].
    ///
    /// Its own variant and not [`Self::InvalidDimensions`], because the two are
    /// different facts: a picture with no pixels at all, or one whose decoder
    /// contradicted itself about how many it produced, is a broken file, and a
    /// 192-megapixel scan is a perfectly good file this build will not hold.
    /// They were one variant while both were simply refused; once one of them is
    /// answered by resampling, the sentence has to be able to say which happened.
    TooManyPixels,
    InvalidDimensions,
    /// The host that answers this session's decoration work does not decode pictures, and said so
    /// for this one (`bt_compose::Outcome::Declined`). Final: the reference stays text, and it is
    /// not a failure of the file — a missing file is [`Self::Io`].
    HostDeclined,
}

impl fmt::Display for InlineImageDecodeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidBase64 => formatter.write_str("invalid base64 image payload"),
            Self::TooLarge => formatter.write_str("inline image exceeds its decode limit"),
            Self::FileTooLarge { bytes, limit } => write!(
                formatter,
                "picture file is {} and this window opens up to {}",
                mebibytes(*bytes),
                mebibytes(*limit)
            ),
            Self::InvalidPath => formatter.write_str("local image path is not admissible"),
            Self::Io(error) => write!(formatter, "local image read failed: {error}"),
            Self::HeldElsewhere(error) => {
                write!(formatter, "local image is held by another program: {error}")
            }
            Self::UnsupportedFormat => {
                formatter.write_str("inline image format is not supported in v1")
            }
            Self::Decode(error) => write!(formatter, "inline image decode failed: {error}"),
            Self::TooManyPixels => {
                formatter.write_str("picture has more pixels than this build will decode")
            }
            Self::InvalidDimensions => {
                formatter.write_str("inline image dimensions are invalid or too large")
            }
            Self::HostDeclined => formatter.write_str("this host does not decode pictures"),
        }
    }
}

impl std::error::Error for InlineImageDecodeError {}

#[derive(Clone, Debug, Eq, PartialEq)]
struct DecodedImagePayload {
    key: String,
    rgba: Arc<[u8]>,
    width_px: u32,
    height_px: u32,
    /// See [`DecodedInlineImage::native_size`], which this is carried out to.
    native_size: Option<(u32, u32)>,
    animated: bool,
}

/// **What the file looked like when these pixels were decoded out of it.**
///
/// `preview_watch::Stamp`'s twin, one crate down and for the same argument: two
/// fields and not a hash, because a hash is a read of the whole file and the
/// read is the very thing the memo beside it exists to avoid. Length alone
/// misses an edit that keeps the size; a modified time alone misses a write
/// inside the filesystem's own resolution while the length changed. The cost of
/// being wrong is one decode that finds identical pixels.
///
/// `None` is a real answer — the file is not there — and it compares equal to
/// itself, which is what lets a refusal about a missing file be remembered
/// rather than re-asked on every occurrence of it in a screenful.
///
/// The modified time is the file system's, kept as its offset from the Unix
/// epoch — `Ok` at or after it, `Err` before it — which is the same value one to
/// one, without naming the standard library's clock type: on
/// `wasm32-unknown-unknown` that type is not the one the rest of this crate
/// reads time through (`crates/bt-source/tests/clock_guard.rs`), and nothing here
/// reads a clock.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct LocalImageStamp {
    modified: Option<Result<Duration, Duration>>,
    len: u64,
}

impl LocalImageStamp {
    fn of(path: &Path) -> Option<Self> {
        let metadata = std::fs::metadata(path).ok()?;
        Some(Self {
            modified: metadata.modified().ok().map(|at| {
                at.duration_since(UNIX_EPOCH)
                    .map_err(|before| before.duration())
            }),
            len: metadata.len(),
        })
    }
}

/// One remembered decode, and the file it was a decode *of*.
#[derive(Clone, Debug)]
struct CachedLocalImage {
    /// Read **before** the bytes, deliberately. A file replaced between this
    /// stat and the read is then remembered under the *older* stamp, so the next
    /// caller stats, disagrees and reads again — one wasted decode. Stamping
    /// after the read would put the *newer* stamp on the older bytes, which is
    /// the same race resolved the wrong way: a stale picture nobody would ever
    /// ask about again.
    stamp: Option<LocalImageStamp>,
    decoded: Result<DecodedImagePayload, InlineImageDecodeError>,
}

impl crate::bounded_cache::Weighed for CachedLocalImage {
    fn bytes_held(&self) -> u64 {
        self.decoded
            .as_ref()
            .map_or(0, |payload| payload.rgba.len() as u64)
    }
}

/// Stateful decoration-worker decoder. Local paths are keyed lexically after slash/case
/// normalization, so repeated occurrences reuse the one bounded read and decoded pixel artifact.
///
/// **The memo names the file it came from** (user report 2026-08-31). It used to
/// be keyed by the path alone and to say so — "the cache deliberately has no
/// invalidation: file watching belongs to the later M2 buffer model" — and that
/// sentence was the whole of a reported defect: a picture replaced on disk under
/// its own name (`mv` over it, an export written again, a delete and a recreate)
/// went on being served from here for the rest of the session, so a preview pane
/// closed and reopened over the new file showed the old one. A path is not an
/// identity; a path *and* what the file at it looked like is. One `metadata` per
/// request answers it, on a worker thread, against a read of the whole file that
/// it replaces whenever the answer is "unchanged".
/// **And it is bounded** (review row R1-8, adversarial review 2026-09-08). It
/// used to be a plain `HashMap` that was inserted into and never emptied, so a
/// session that walked a directory of screenshots kept every one of them decoded
/// for as long as the process lived. See [`MAX_LOCAL_IMAGE_MEMO_BYTES`].
#[derive(Debug)]
pub struct InlineImageDecoder {
    local_path_cache: crate::bounded_cache::BoundedCache<String, CachedLocalImage>,
}

impl Default for InlineImageDecoder {
    fn default() -> Self {
        Self {
            local_path_cache: crate::bounded_cache::BoundedCache::with_budget(
                MAX_LOCAL_IMAGE_MEMO_BYTES,
            ),
        }
    }
}

impl InlineImageDecoder {
    /// **What the memo is holding**, in bytes — the counter the budget is kept
    /// against.
    #[must_use]
    pub fn bytes_held(&self) -> u64 {
        self.local_path_cache.bytes_held()
    }

    pub fn decode(
        &mut self,
        task: InlineImageTask,
    ) -> Result<DecodedInlineImage, InlineImageDecodeError> {
        self.decode_in_lane(task, bt_effects::file_reads::Lane::InlineImage)
    }

    /// Attribution only; both callers retain the same decoder and memo.
    pub fn decode_in_lane(
        &mut self,
        task: InlineImageTask,
        lane: bt_effects::file_reads::Lane,
    ) -> Result<DecodedInlineImage, InlineImageDecodeError> {
        let payload = match &task.source {
            InlineImageSource::Osc1337(encoded) => decode_osc_payload(encoded)?,
            InlineImageSource::LocalPath(path) => {
                // **The admissibility question comes before the stat** (route A of the
                // untrusted-path audit, 2026-09-08). `LocalImageStamp::of` is a bare
                // `std::fs::metadata`, and it used to stand here, one line above the memo and
                // several above `read_and_decode_local_image`'s gate — so a path this decoder was
                // about to refuse had already been stat-ed, which for `\\server\share\probe.png`
                // is the SMB round trip the refusal exists to prevent. The gate is the same one,
                // asked in the order the two questions actually stand in: may this be read, and
                // only then, what does it look like now.
                if !is_admissible_local_image_path(path) {
                    return Err(InlineImageDecodeError::InvalidPath);
                }
                let cache_key = normalized_local_path_key(path);
                let stamp = LocalImageStamp::of(path);
                match self.local_path_cache.get(&cache_key) {
                    Some(cached) if cached.stamp == stamp => cached.decoded.clone()?,
                    _ => {
                        let decoded = read_and_decode_local_image(path, lane);
                        // **A file held by another program is not remembered**
                        // (T-DECODE-UNSTARTED-FILED-AS-A-DECODE-FAILURE): the answer is about the
                        // moment, and the holder letting go changes nothing the stamp sees, so a
                        // remembered `HeldElsewhere` would answer every later ask of the unchanged file
                        // without reading it.
                        if let Err(held @ InlineImageDecodeError::HeldElsewhere(_)) = decoded {
                            return Err(held);
                        }
                        self.local_path_cache.insert(
                            cache_key,
                            CachedLocalImage {
                                stamp,
                                decoded: decoded.clone(),
                            },
                        );
                        decoded?
                    }
                }
            }
        };
        Ok(DecodedInlineImage {
            occurrence_id: task.occurrence_id,
            key: payload.key,
            rgba: payload.rgba,
            width_px: payload.width_px,
            height_px: payload.height_px,
            native_size: payload.native_size,
            animated: payload.animated,
        })
    }
}

pub fn decode_inline_image(
    task: InlineImageTask,
) -> Result<DecodedInlineImage, InlineImageDecodeError> {
    InlineImageDecoder::default().decode(task)
}

fn decode_osc_payload(encoded: &[u8]) -> Result<DecodedImagePayload, InlineImageDecodeError> {
    let decoded_len =
        decoded_len_upper_bound(encoded).ok_or(InlineImageDecodeError::InvalidBase64)?;
    if decoded_len > MAX_INLINE_IMAGE_BYTES {
        return Err(InlineImageDecodeError::TooLarge);
    }

    let mut bytes = vec![0_u8; decoded_len];
    let written = STANDARD
        .decode_slice(encoded, &mut bytes)
        .map_err(|_| InlineImageDecodeError::InvalidBase64)?;
    bytes.truncate(written);
    if bytes.len() > MAX_INLINE_IMAGE_BYTES {
        return Err(InlineImageDecodeError::TooLarge);
    }
    decode_image_bytes(&bytes)
}

fn read_and_decode_local_image(
    path: &Path,
    lane: bt_effects::file_reads::Lane,
) -> Result<DecodedImagePayload, InlineImageDecodeError> {
    // The lexical gate, and then the disk's half of it: a drive-rooted name may still be a local
    // spelling of a share, and this is the line the bytes are about to be read behind. Both are
    // the one predicate, and this call is the one that may touch a disk — which is why it is here,
    // on the decoration worker, and not in the scan that finds these names.
    if !bt_transcript::paths::may_read_unasked_through_links(
        path,
        bt_transcript::paths::PathNamer::ThisWindow,
    ) || !has_admissible_image_extension(path)
    {
        return Err(InlineImageDecodeError::InvalidPath);
    }
    let mut file = bt_effects::file_reads::open(lane, path).map_err(read_refused)?;
    let metadata = file.metadata().map_err(read_refused)?;
    if !metadata.is_file() {
        return Err(InlineImageDecodeError::InvalidPath);
    }
    if metadata.len() > MAX_LOCAL_IMAGE_FILE_BYTES {
        return Err(InlineImageDecodeError::FileTooLarge {
            bytes: metadata.len(),
            limit: MAX_LOCAL_IMAGE_FILE_BYTES,
        });
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.by_ref()
        .take(MAX_LOCAL_IMAGE_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(read_refused)?;
    if bytes.len() as u64 > MAX_LOCAL_IMAGE_FILE_BYTES {
        return Err(InlineImageDecodeError::FileTooLarge {
            bytes: bytes.len() as u64,
            limit: MAX_LOCAL_IMAGE_FILE_BYTES,
        });
    }
    decode_local_image_bytes(&bytes)
}

/// **What a picture file's failed open or read is filed as**: [`InlineImageDecodeError::HeldElsewhere`]
/// when another program holds the file at this moment ([`bt_effects::file_reads::held_elsewhere`]),
/// and [`InlineImageDecodeError::Io`] for every other refusal of the disk — each in the operating
/// system's own words (T-DECODE-UNSTARTED-FILED-AS-A-DECODE-FAILURE).
fn read_refused(error: io::Error) -> InlineImageDecodeError {
    if bt_effects::file_reads::held_elsewhere(&error) {
        InlineImageDecodeError::HeldElsewhere(error.to_string())
    } else {
        InlineImageDecodeError::Io(error.to_string())
    }
}

/// **[`read_refused`] for the window's ground**: [`BackgroundImageError::HeldElsewhere`] when
/// another program holds the file at this moment, [`BackgroundImageError::Io`] for every other
/// refusal of the disk (T-HELD-FILE-IN-THE-OTHER-PICTURE-LANES). The same one reading of "held"
/// ([`bt_effects::file_reads::held_elsewhere`]), into the type the settings row speaks from.
fn background_read_refused(error: io::Error) -> BackgroundImageError {
    if bt_effects::file_reads::held_elsewhere(&error) {
        BackgroundImageError::HeldElsewhere(error.to_string())
    } else {
        BackgroundImageError::Io(error.to_string())
    }
}

fn decode_image_bytes(bytes: &[u8]) -> Result<DecodedImagePayload, InlineImageDecodeError> {
    decode_image_bytes_within(bytes, MAX_INLINE_IMAGE_RGBA_BYTES)
}

/// The picture in a file somebody asked to look at: **decoded whole, and then
/// reduced to fit the pixel budget rather than refused by it** (owner's ruling
/// 2026-09-12).
///
/// A viewer does not need the native pixels of a 24 megapixel photograph; it
/// needs the picture. [`MAX_INLINE_IMAGE_RGBA_BYTES`] is the right ceiling on
/// what this program *holds* — a decode is a texture, a memo entry and a share
/// of a window's peek cache, and every one of those is counted in bytes — and it
/// was the wrong answer to a picture over it, because "6000×4000 is 96 MiB" is a
/// fact about the file and "Preview failed" is a sentence about the reader.
///
/// So the budget is met by resampling, in one pass, to the largest size that
/// fits it with the aspect ratio kept ([`size_within_rgba_budget`]), through
/// [`scale_inline_image`] — the same Lanczos3 the exact-size lane uses, so one
/// filter lives in this tree and a reduced picture is made of the same pixels a
/// zoom would have made of it.
///
/// **The transient decode is what the bound is really on.** The full picture
/// exists for the length of the resample and is dropped, so what has to be
/// bounded is that moment, not the artifact: it gets
/// [`MAX_BACKGROUND_IMAGE_RGBA_BYTES`], already the allowance the background
/// lane trusts on a worker for exactly this shape of transient. Above it the
/// refusal is [`InlineImageDecodeError::TooManyPixels`], which is what the
/// sentence should always have said.
///
/// **Worker work, always.** Every caller of [`InlineImageDecoder::decode`] is on
/// the decoration worker (`bt_app`'s `run_decoration_worker`), which is what
/// keeps a half-second resample off the thread that answers the keyboard —
/// `bt_app`'s `the_reduction_happens_on_the_worker_not_the_window_thread` pins
/// it from the other side.
fn decode_local_image_bytes(bytes: &[u8]) -> Result<DecodedImagePayload, InlineImageDecodeError> {
    let payload = decode_image_bytes_within(bytes, MAX_BACKGROUND_IMAGE_RGBA_BYTES)?;
    let Some((width_px, height_px)) = size_within_rgba_budget(
        (payload.width_px, payload.height_px),
        MAX_INLINE_IMAGE_RGBA_BYTES,
    ) else {
        return Ok(payload);
    };
    let native_size = (payload.width_px, payload.height_px);
    let scaled = scale_inline_image(&InlineImageScaleTask {
        // This lane is asked about a file, never about an occurrence in a stream.
        occurrence_id: 0,
        content_key: payload.key.clone(),
        rgba: payload.rgba,
        width_px: payload.width_px,
        height_px: payload.height_px,
        display_width_px: width_px,
        display_height_px: height_px,
    });
    Ok(DecodedImagePayload {
        // **The content key is the file's bytes and stays the file's bytes.** The
        // reduction is a pure function of those bytes and of a constant in this
        // build, so two decodes of one file are the same pixels; and the display
        // identity every consumer actually rasters by is
        // [`display_texture_key`], which carries the display size on top of this.
        key: payload.key,
        rgba: scaled.rgba,
        width_px,
        height_px,
        native_size: Some(native_size),
        animated: payload.animated,
    })
}

/// The largest box inside `max_rgba_bytes` that keeps `size`'s proportions, or
/// `None` when `size` is already inside it.
///
/// `None` rather than "the size you gave me" so that the caller cannot resample
/// a picture into its own dimensions, which is a full Lanczos3 pass that
/// produces the bytes it started with.
///
/// The scale is one number for both axes — the aspect ratio belongs to the
/// picture — and both edges are floored, so the product is under the budget by
/// construction. The two clamps after it are for the one shape floors cannot
/// answer: a picture so long and thin that one edge floors to nothing is raised
/// to a pixel, and a raised edge can put the product back over. Each clamp is
/// the other edge's own division, so they are exact rather than a search.
#[must_use]
pub fn size_within_rgba_budget(size: (u32, u32), max_rgba_bytes: u64) -> Option<(u32, u32)> {
    let (width, height) = size;
    let pixels = u64::from(width).checked_mul(u64::from(height))?;
    let budget = max_rgba_bytes / 4;
    if width == 0 || height == 0 || budget == 0 || pixels <= budget {
        return None;
    }
    let scale = (budget as f64 / pixels as f64).sqrt();
    let shrink = |side: u32| ((f64::from(side) * scale).floor() as u32).max(1);
    let mut target_width = shrink(width);
    let mut target_height = shrink(height);
    let fit = |side: u32, other: u32| (budget / u64::from(other)).clamp(1, u64::from(side)) as u32;
    target_width = fit(target_width, target_height);
    target_height = fit(target_height, target_width);
    Some((target_width, target_height))
}

/// The container walk, under a caller's pixel budget.
///
/// The budget is a parameter and not a constant because there are two callers
/// with two honest answers: an inline image nobody asked for gets
/// [`MAX_INLINE_IMAGE_RGBA_BYTES`], and a background picture somebody chose
/// through a chooser gets [`MAX_BACKGROUND_IMAGE_RGBA_BYTES`]. Everything else
/// about the walk — which containers are admitted, how APNG is detected, the
/// dimension check that follows the decode — is one reading for both, which is
/// the reason this is a parameter rather than a second function.
fn decode_image_bytes_within(
    bytes: &[u8],
    max_rgba_bytes: u64,
) -> Result<DecodedImagePayload, InlineImageDecodeError> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| InlineImageDecodeError::Decode(error.to_string()))?;
    let Some(format) = reader.format() else {
        // Not a recognized raster container. SVG is admitted as a static raster (preview matrix
        // §2); the parse itself is the validity check — XML that usvg rejects is simply an
        // unsupported payload, with no sniffing heuristics in front of it.
        return decode_svg_bytes(bytes);
    };
    if !matches!(
        format,
        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP | ImageFormat::Gif
    ) {
        return Err(InlineImageDecodeError::UnsupportedFormat);
    }
    // **The header's own answer, before a buffer is asked for** (owner's ruling
    // 2026-09-12). The `Limits` below already stop an over-budget decode, but
    // they stop it as a `Decode` failure with the `image` crate's own wording in
    // it — and "too many pixels" is a different fact from "this file is broken",
    // which is exactly the difference a reader is owed now that one of them is
    // answered by resampling instead. A second reader over the same bytes is the
    // container's header again and nothing more.
    if let Some((width, height)) = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()
        .and_then(|header| header.into_dimensions().ok())
        && u64::from(width)
            .checked_mul(u64::from(height))
            .and_then(|pixels| pixels.checked_mul(4))
            .is_none_or(|expected| expected > max_rgba_bytes)
    {
        return Err(InlineImageDecodeError::TooManyPixels);
    }
    let animated = match format {
        ImageFormat::Gif => true,
        ImageFormat::Png => PngDecoder::new(Cursor::new(bytes))
            .and_then(|decoder| decoder.is_apng())
            .map_err(|error| InlineImageDecodeError::Decode(error.to_string()))?,
        _ => false,
    };

    let mut limits = Limits::default();
    limits.max_alloc = Some(max_rgba_bytes);
    reader.limits(limits);
    let image = reader
        .decode()
        .map_err(|error| InlineImageDecodeError::Decode(error.to_string()))?;
    let rgba = image.into_rgba8();
    let (width_px, height_px) = rgba.dimensions();
    let expected = u64::from(width_px)
        .checked_mul(u64::from(height_px))
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or(InlineImageDecodeError::InvalidDimensions)?;
    if expected > max_rgba_bytes {
        return Err(InlineImageDecodeError::TooManyPixels);
    }
    if width_px == 0 || height_px == 0 || expected != rgba.len() as u64 {
        return Err(InlineImageDecodeError::InvalidDimensions);
    }

    Ok(DecodedImagePayload {
        key: format!("image:{:032x}", content_hash_128(bytes)),
        rgba: Arc::from(rgba.into_raw()),
        width_px,
        height_px,
        native_size: None,
        animated,
    })
}

fn decode_svg_bytes(bytes: &[u8]) -> Result<DecodedImagePayload, InlineImageDecodeError> {
    let raster = crate::host::svg_rasterizer()(bytes).map_err(|error| match error {
        // Bytes that fail the SVG parse are simply not any admitted format — the same quiet
        // verdict a text file with a .png extension has always received.
        SvgRasterError::Parse(_) => InlineImageDecodeError::UnsupportedFormat,
        SvgRasterError::Dimensions(_) => InlineImageDecodeError::InvalidDimensions,
    })?;
    Ok(DecodedImagePayload {
        key: format!("image:{:032x}", content_hash_128(bytes)),
        rgba: Arc::from(raster.rgba),
        width_px: raster.width_px,
        height_px: raster.height_px,
        native_size: None,
        animated: false,
    })
}

fn normalized_local_path_key(path: &Path) -> String {
    path.as_os_str()
        .to_string_lossy()
        .replace('/', "\\")
        .to_ascii_lowercase()
}

/// The slash/case-normalized identity every local-image cache layer keys on. Exposed so callers
/// (e.g. the hover-peek cache) share the decoder's notion of "same file" instead of re-deriving it.
pub fn normalized_local_image_path_key(path: &Path) -> String {
    normalized_local_path_key(path)
}

// ── the window's ground picture, which is not an inline image ──────────────
//
// **The background borrowed the inline decoder's gates and inherited the wrong
// budget** (user report 2026-08-18: a 24 MP camera JPEG raised "inline image
// exceeds its decode limit" from a settings row). §7.1.6c-4b's ruling was
// "decode with the one decoder this repo has, limits and all", and the limits
// were the honest ones *for an inline image*: a picture a shell wrote into a
// scrollback arrives unasked, may arrive a hundred times in a screenful, and
// costs a texture each — 8 MiB of file and 64 MiB of pixels is a generous
// allowance for something nobody chose.
//
// A wallpaper is the opposite object in every one of those respects. There is
// exactly one per window, it was chosen by hand through a modal chooser, it is
// uploaded once and it is never a surprise. So it gets its own budget, and the
// budget is stated against what it actually costs rather than against what an
// inline image costs.

/// What a background picture's *file* may weigh.
///
/// 64 MiB, which is the whole of the "is this a picture or a mistake" question
/// at this size: the largest ordinary camera JPEG in circulation — a 100 MP
/// medium-format frame at maximum quality — is under 60 MB, and everything
/// above that is a scan, a render or a wrong file. The read is transient (it is
/// dropped the moment the pixels exist) and it happens on a worker, so the cost
/// of being generous here is a moment of memory on a thread nobody is waiting
/// on.
pub const MAX_BACKGROUND_IMAGE_BYTES: u64 = 64 * 1024 * 1024;

/// What a background picture may decode to before it is resampled.
///
/// 768 MiB of RGBA, which is 192 megapixels. It is deliberately far above
/// anything the *upload* will ever see — [`background_target_size`] cuts the
/// picture down to the largest monitor before it leaves this module — because
/// this bound is not a resource budget, it is the line between a large photo
/// and a decompression bomb. The resource budget is the resample target.
pub const MAX_BACKGROUND_IMAGE_RGBA_BYTES: u64 = 768 * 1024 * 1024;

/// Why a chosen background picture is not on screen.
///
/// A type of its own rather than [`InlineImageDecodeError`] because the failure
/// is reported on a **settings row**, and that row must not speak about inline
/// images: "inline image exceeds its decode limit" is true of a mechanism the
/// reader of that row has never heard of, and it names a limit that is not the
/// one that was applied (user report 2026-08-18).
///
/// **The variants carry the facts and not a sentence**, which is what lets the
/// window say them in either language: `bt_app::i18n::background_picture_refused`
/// matches on this type. The `Display` below is the developer-facing reading —
/// what a log line or an `anyhow` chain gets — and it is held to the same rule
/// by `a_refused_background_picture_never_speaks_of_inline_images`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BackgroundImageError {
    /// Not a drive-rooted path spelled like one of the formats this build
    /// decodes.
    InvalidPath,
    Io(String),
    /// **Another program holds the file at this moment**
    /// (T-HELD-FILE-IN-THE-OTHER-PICTURE-LANES): its open or its read was refused because another
    /// handle does not share it ([`bt_effects::file_reads::held_elsewhere`]), in the operating
    /// system's own words. An answer about the moment and not about the file, which is why it is
    /// not [`Self::Io`]: the window asks once more before it says anything (`bt_app`'s
    /// `background_answer`), and says it in [`Self::Io`]'s words when the second read is held too.
    HeldElsewhere(String),
    /// The file is bigger than [`MAX_BACKGROUND_IMAGE_BYTES`]. Both numbers are
    /// carried so the sentence can name the limit it applied — an error that
    /// says only "too large" leaves the reader with no way to tell a 70 MB file
    /// from a 700 MB one.
    TooLarge {
        bytes: u64,
        limit: u64,
    },
    /// A container this build has no decoder for.
    UnsupportedFormat,
    /// The decoder read the header and then refused the body.
    Decode(String),
    /// Zero-sized, or past [`MAX_BACKGROUND_IMAGE_RGBA_BYTES`].
    InvalidDimensions,
}

impl fmt::Display for BackgroundImageError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPath => formatter.write_str("not a picture file this window can open"),
            Self::Io(error) | Self::HeldElsewhere(error) => {
                write!(formatter, "could not be read: {error}")
            }
            Self::TooLarge { bytes, limit } => write!(
                formatter,
                "is {} and a background picture may be up to {}",
                mebibytes(*bytes),
                mebibytes(*limit)
            ),
            Self::UnsupportedFormat => {
                formatter.write_str("is not a picture format this build decodes")
            }
            Self::Decode(error) => write!(formatter, "could not be decoded: {error}"),
            Self::InvalidDimensions => {
                formatter.write_str("has no pixels, or more of them than this build will decode")
            }
        }
    }
}

impl std::error::Error for BackgroundImageError {}

/// A byte count as a reader of a file listing would see it.
///
/// Public because the two sentences that quote a byte count — this module's
/// developer-facing `Display` and the window's own bilingual card — have to
/// quote the *same* number in the same units, and a second rounding written
/// beside the second sentence is how "64 MB" and "67 MB" come to name one limit.
#[must_use]
pub fn mebibytes(bytes: u64) -> String {
    format!("{:.0} MB", bytes as f64 / (1024.0 * 1024.0))
}

/// The size a background picture is resampled to before it is uploaded.
///
/// **The ceiling is the largest monitor's pixel size, and never the picture's
/// own.** The ground quad covers the window and nothing else, so the most
/// texels that can ever be resolved from it is the number of physical pixels
/// the window can occupy — which is bounded, for the life of the process, by
/// the biggest screen attached to it. A 6000x4000 photo on a 3840-wide monitor
/// has three quarters of its pixels resolved by the sampler into texels nobody
/// can see, and it costs 96 MiB of upload to not show them.
///
/// The window's *current* size was the other candidate and is the wrong one: a
/// window is resized and maximised constantly, and a ceiling taken from it
/// would either re-decode the file on every drag or lock the picture to
/// whatever shape the window happened to have when it was chosen. The monitor
/// does not change while a frame is being dragged.
///
/// Downscale only — a picture smaller than the ceiling is uploaded as it is,
/// because upsampling on the CPU produces exactly what the sampler would have
/// produced from the smaller texture and charges memory for it.
///
/// **What this changes for `Tile`**, stated rather than discovered: a tile
/// larger than the largest monitor is shrunk to it, so a picture that used to
/// show one copy and a sliver of a second now shows exactly one. Every tile
/// smaller than a screen — which is every picture anybody tiles — is untouched.
#[must_use]
pub fn background_target_size(image: (u32, u32), ceiling: (u32, u32)) -> (u32, u32) {
    let (width, height) = image;
    let (max_width, max_height) = ceiling;
    if width == 0 || height == 0 || max_width == 0 || max_height == 0 {
        return image;
    }
    if width <= max_width && height <= max_height {
        return image;
    }
    // One scale for both axes: the aspect ratio is the picture's own and the
    // three fits are the only things allowed to change it.
    let scale = f64::min(
        f64::from(max_width) / f64::from(width),
        f64::from(max_height) / f64::from(height),
    );
    let shrink = |side: u32, cap: u32| ((f64::from(side) * scale).round() as u32).clamp(1, cap);
    (shrink(width, max_width), shrink(height, max_height))
}

/// Read the picture named for the window's ground, and hand back the texture it
/// will be uploaded as.
///
/// Worker work, always (§7.1.6c-4d, user report 2026-08-18). 4b decoded on the
/// event thread and argued it: the two moments this runs are startup and a
/// modal chooser closing, and "both already have somebody waiting". The
/// argument holds for a screenshot and fails for a photograph — a 24 MP JPEG is
/// a fifth of a second of decode plus a resample on top, and a window that
/// stops answering the keyboard for a quarter of a second is not a window that
/// was being polite to somebody waiting. The row applies immediately; the
/// picture lands a beat later.
///
/// The returned key carries the resample target, so a picture that comes back
/// at a different size is a different texture rather than a stale one — the
/// same rule [`display_texture_key`] states for an inline image at a zoom.
pub fn decode_background_image(
    path: &Path,
    ceiling: (u32, u32),
) -> Result<DecodedInlineImage, BackgroundImageError> {
    if !is_admissible_local_image_path(path) {
        return Err(BackgroundImageError::InvalidPath);
    }
    let mut file = bt_effects::file_reads::open(bt_effects::file_reads::Lane::InlineImage, path)
        .map_err(background_read_refused)?;
    let metadata = file.metadata().map_err(background_read_refused)?;
    if !metadata.is_file() {
        return Err(BackgroundImageError::InvalidPath);
    }
    if metadata.len() > MAX_BACKGROUND_IMAGE_BYTES {
        return Err(BackgroundImageError::TooLarge {
            bytes: metadata.len(),
            limit: MAX_BACKGROUND_IMAGE_BYTES,
        });
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.by_ref()
        .take(MAX_BACKGROUND_IMAGE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(background_read_refused)?;
    if bytes.len() as u64 > MAX_BACKGROUND_IMAGE_BYTES {
        return Err(BackgroundImageError::TooLarge {
            bytes: bytes.len() as u64,
            limit: MAX_BACKGROUND_IMAGE_BYTES,
        });
    }
    let payload =
        decode_image_bytes_within(&bytes, MAX_BACKGROUND_IMAGE_RGBA_BYTES).map_err(|error| {
            match error {
                InlineImageDecodeError::UnsupportedFormat => {
                    BackgroundImageError::UnsupportedFormat
                }
                // **One sentence for both, and it is the sentence that was
                // already there**: "has no pixels, or more of them than this
                // build will decode" is exactly the pair this row can raise, and
                // splitting the decoder's variant in two (owner's ruling
                // 2026-09-12) was for a *picture pane*, where one of the two is
                // now answered by resampling. Nothing about a wallpaper changed.
                InlineImageDecodeError::InvalidDimensions
                | InlineImageDecodeError::TooManyPixels => BackgroundImageError::InvalidDimensions,
                InlineImageDecodeError::FileTooLarge { bytes, limit } => {
                    BackgroundImageError::TooLarge { bytes, limit }
                }
                InlineImageDecodeError::TooLarge => BackgroundImageError::TooLarge {
                    bytes: bytes.len() as u64,
                    limit: MAX_BACKGROUND_IMAGE_BYTES,
                },
                other => BackgroundImageError::Decode(other.to_string()),
            }
        })?;
    let (width_px, height_px) =
        background_target_size((payload.width_px, payload.height_px), ceiling);
    let scaled = scale_inline_image(&InlineImageScaleTask {
        occurrence_id: 0,
        content_key: payload.key,
        rgba: payload.rgba,
        width_px: payload.width_px,
        height_px: payload.height_px,
        display_width_px: width_px,
        display_height_px: height_px,
    });
    Ok(DecodedInlineImage {
        occurrence_id: 0,
        key: scaled.key,
        rgba: scaled.rgba,
        width_px,
        height_px,
        // The ground picture is cut to the largest monitor on its way out
        // ([`background_target_size`]), which is the same parting the picture
        // lane records — said here too so that no holder of this type has to
        // know which lane filled it.
        native_size: ((payload.width_px, payload.height_px) != (width_px, height_px))
            .then_some((payload.width_px, payload.height_px)),
        animated: payload.animated,
    })
}

/// Whether a name may become a picture: somewhere this window may read without being asked
/// ([`bt_transcript::paths::may_read_unasked`]), and spelled like a picture it can show.
///
/// The locality half used to be [`bt_transcript::paths::is_local_absolute_path`], which answers a
/// neighbouring question — "is this a place on this machine" — and had grown a second reader here
/// (route A of the untrusted-path audit, 2026-09-08). Nothing about which names are admitted
/// changes: a drive-rooted path and a WSL distribution's share are the two this window reads, and
/// they were the two that function admitted. What changes is that there is one function to change
/// when that list does.
///
/// Nothing here touches a disk — this is the scan's gate as well as the decoder's, and the scan
/// runs on the event thread. The disk's half is asked in [`read_and_decode_local_image`].
fn is_admissible_local_image_path(path: &Path) -> bool {
    bt_transcript::paths::may_read_unasked(path, bt_transcript::paths::PathNamer::ThisWindow)
        && has_admissible_image_extension(path)
}

/// Whether a name is spelled like a picture this build can show.
///
/// Public because it is the *routing* question as well as the detection one: a
/// files row being activated has to decide between the preview pane and the
/// system's own handler, and deciding it against a second copy of this list is
/// how a tree comes to send a `.webp` somewhere the terminal would not.
pub fn has_admissible_image_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg"
            )
        })
}

/// How a reference is *spelled* on the line — the one property that decides whether it may ever
/// grow an inline band, kept on the candidate so the verification layer never has to re-derive it.
///
/// The distinction is older than this type: a printed native path is the file's name in the flow
/// and has always been band-eligible, while a `file://` URI is a reference *to* a file and never
/// was. Both are verified and both wear the resting underline; only `Native` reaches
/// `projected_inline_image`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ImageReferenceShape {
    /// A drive-rooted path, or a relative reference resolved against the OSC 7 working directory.
    Native,
    /// A `file://` URI, whose printed form is not its path.
    Uri,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LocalImagePathCandidate {
    pub path: String,
    pub byte_start: usize,
    pub byte_end: usize,
    pub shape: ImageReferenceShape,
}

/// The drive-rooted printed paths of one line that name a picture this build can show.
///
/// Where a path begins and ends is not asked here — that question belongs to one table
/// ([`bt_transcript::paths::detect_absolute_path_candidates`]) shared with everything else in this
/// window that reads a printed path, because two copies of a boundary rule are two opinions about
/// what the pointer is standing on. What is asked here, and only here, is the **extension
/// allowlist**: this is the scan that decides what may become a picture, and admitting a `.txt`
/// would put a text file in front of an image decoder. Existence, size, content format and decode
/// remain worker-only.
///
/// # Why this scan stops at a space and the link scan does not
///
/// [`bt_transcript::paths::TokenSpaces`] is the whole answer, and it is a question about *this*
/// scan rather than about the boundary table it shares. §7.30 reads a space as a seam and hands the
/// caller several readings of one token; which of them is real is settled by asking the disk
/// longest first, and the printed-path chain settles it that way — one token, one link. This scan
/// has no such judge. Its evidence is the extension allowlist below, which is a filter and not a
/// judgement, and it decorates **every** reading that filter admits: `D:\a.png and D:\b.png` would
/// offer `D:\a.png and D:\b.png` and `D:\a.png`, both ending in `.png`, and the line would wear two
/// bands over each other. So it is given [`TokenSpaces::StopAt`] and reads exactly the extent it
/// always read. A picture whose name holds a space is still named here the way it always was —
/// **quoted**, which is a declaration of extent and admits every name there is. Giving this scan
/// the readings needs an arbitration of its own, and an arbitration is a ruling about what a hover
/// answers, not a lexical change.
pub fn detect_local_image_path_candidates(text: &str) -> Vec<LocalImagePathCandidate> {
    bt_transcript::paths::detect_absolute_path_candidates(
        text,
        bt_transcript::paths::TokenSpaces::StopAt,
    )
    .into_iter()
    .filter_map(|candidate| {
        let path = candidate.path_text(text);
        is_admissible_local_image_path(Path::new(path)).then(|| LocalImagePathCandidate {
            path: path.to_owned(),
            byte_start: candidate.byte_start,
            byte_end: candidate.byte_end,
            shape: ImageReferenceShape::Native,
        })
    })
    .collect()
}

/// The relative references of one line that name a picture this build can show, each still spelled
/// **exactly as printed**: a relative reference names nothing until it is joined to a directory, and
/// this terminal only ever learns a directory by being told one (OSC 7).
/// `resolve_relative_image_path` is the join; `detect_inline_image_candidates` is where the two meet.
///
/// Which text is a relative reference at all — anchored `./`, `../`, or bare with a separator, and
/// where it stops — is [`bt_transcript::paths::detect_relative_path_candidates`]'s answer, shared
/// with every other reader of a printed path in this window. The **extension allowlist** is what
/// this scan adds, and it is passed *into* the scan rather than applied to its result because
/// admission decides how far the cursor moves: a candidate this reading refuses gives up a single
/// character, so a reference may still begin one character later inside the same token.
pub fn detect_relative_image_path_candidates(text: &str) -> Vec<LocalImagePathCandidate> {
    bt_transcript::paths::detect_relative_path_candidates(text, &|candidate| {
        has_admissible_image_extension(Path::new(candidate))
    })
    .into_iter()
    .map(|candidate| LocalImagePathCandidate {
        path: candidate.path_text(text).to_owned(),
        byte_start: candidate.byte_start,
        byte_end: candidate.byte_end,
        shape: ImageReferenceShape::Native,
    })
    .collect()
}

/// Join a relative candidate onto an authoritative working directory and normalize it lexically.
///
/// Lexical by construction: `..` pops the component to its left instead of asking the filesystem
/// what a symlink underneath it resolves to. That is exactly what keeps this on the event thread —
/// existence, file kind, size and decode stay worker-only, precisely as they are for a printed
/// absolute path. The result meets the same `is_admissible_local_image_path` gate every other
/// shape meets, so resolution widens how a file may be *named* and never what may be previewed.
///
/// `..` that would climb past the drive root names nothing a filesystem can hold, and a join that
/// lands on the bare drive root names a directory rather than a file; both are simply not
/// candidates.
pub fn resolve_relative_image_path(working_directory: &Path, relative: &str) -> Option<PathBuf> {
    bt_transcript::paths::resolve_relative_reference(working_directory, relative)
        .filter(|path| is_admissible_local_image_path(path))
}

/// Every image reference one line of text offers **inline admission**: native drive-rooted paths,
/// plus relative references — anchored (`./`, `../`) or bare with a separator — resolved against
/// `working_directory`.
///
/// `working_directory` is `None` for any session whose shell has never reported one over OSC 7,
/// and then relative text yields no candidates at all. That is the ruling, not a limitation to be
/// worked around: a relative path without an authoritative directory is a guess, and this terminal
/// does not guess where a line of text was printed from.
pub fn detect_inline_image_candidates(
    text: &str,
    working_directory: Option<&Path>,
) -> Vec<LocalImagePathCandidate> {
    let mut candidates = detect_local_image_path_candidates(text);
    if let Some(working_directory) = working_directory {
        candidates.extend(resolved_relative_image_candidates(text, working_directory));
    }
    candidates
}

/// The relative candidates of one line — anchored and bare alike — each carrying its **resolved**
/// absolute path under the span of the relative text that must be hovered, the convention
/// `detect_local_image_uri_candidates` already established for a reference whose printed form is
/// not its path.
fn resolved_relative_image_candidates(
    text: &str,
    working_directory: &Path,
) -> Vec<LocalImagePathCandidate> {
    detect_relative_image_path_candidates(text)
        .into_iter()
        .filter_map(|candidate| {
            let path = resolve_relative_image_path(working_directory, &candidate.path)?;
            Some(LocalImagePathCandidate {
                path: path.to_string_lossy().into_owned(),
                ..candidate
            })
        })
        .collect()
}

/// The `file://` URIs of one line that name an admissible local image, spelled as URIs.
///
/// Kept apart from `detect_local_image_path_candidates` because the two shapes earn different
/// presentations: a printed native path grows an inline band on the primary screen, a URI never
/// does. A URI is a reference to a file, not the file's name in the flow, so it answers hover and
/// nothing else. `path` on the returned candidate is therefore the **resolved** local path, while
/// the byte span covers the URI text that must be hovered to reach it.
pub fn detect_local_image_uri_candidates(text: &str) -> Vec<LocalImagePathCandidate> {
    bt_transcript::paths::detect_file_uri_candidates(text)
        .into_iter()
        .filter_map(|candidate| {
            let path = file_uri_to_local_image_path(candidate.path_text(text))?;
            Some(LocalImagePathCandidate {
                path: path.to_string_lossy().into_owned(),
                byte_start: candidate.byte_start,
                byte_end: candidate.byte_end,
                shape: ImageReferenceShape::Uri,
            })
        })
        .collect()
}

/// Every image one line of text offers the hover peek: everything inline admission reads
/// (`detect_inline_image_candidates` — native drive-rooted paths and resolved relative paths) plus
/// `file://` URIs, which only ever peek.
///
/// No two shapes can claim the same text. A URI's embedded `D:/…` and its `./…`-looking interior
/// are both preceded by `/`, which `is_path_tail_char` rejects as an opening; a native path's own
/// `\.\` is preceded by `\` for the same reason. The bare relative shape, which has no prefix of
/// its own to be recognized by, is held off the other two by `is_relative_image_reference`: a
/// candidate carrying a `:` is somebody else's (a drive's, a scheme's), and one opening with a
/// separator is the remainder of somebody else's.
pub fn detect_peek_image_candidates(
    text: &str,
    working_directory: Option<&Path>,
) -> Vec<LocalImagePathCandidate> {
    let mut candidates = detect_inline_image_candidates(text, working_directory);
    candidates.extend(detect_local_image_uri_candidates(text));
    candidates
}

/// Resolve a `file://` URI to the local image path it names, or `None` when it names something
/// this terminal will not preview.
///
/// The URI is a *reference*; the gates it must pass are the same ones printed path text passes
/// (`is_admissible_local_image_path`: drive-rooted and an allowlisted image extension), so no
/// shape buys a privilege another lacks. Existence, size, and decode stay worker-side as always.
///
/// A peeked image URI is text some process printed into the flow, so its authority must be empty
/// or `localhost` and nothing else — this machine's hostname is deliberately not consulted here.
/// A trailing slash names a directory, which is never an image.
pub fn file_uri_to_local_image_path(uri: &str) -> Option<PathBuf> {
    bt_transcript::paths::file_uri_to_local_reference(uri)
        .filter(|path| has_admissible_image_extension(path))
}

/// Decode a `file://` URI to the local path it names, applying only the shape gate every local
/// reference shares (`is_local_absolute_path`) and no extension allowlist.
///
/// This is the URI machinery itself, shared by the image peek above and by the OSC 7 working
/// directory — a directory has no extension, so the image gate must not be wired into the decoder.
///
/// Resolution is per URI segment: each is percent-decoded on its own and the results are joined
/// with `\`. An escape that decodes to a separator (`%2F`, `%5C`) is refused and the URI names no
/// file: on Windows both characters are separators, so `D:/a%2Fb.png` would have named `b.png`
/// inside `D:\a`, a different file from the one the URI spells, and a run of `%5C` at the front
/// rebuilt `\\host\share` (review row R3-1, 2026-09-08). Raw backslashes in a URI are still read.
/// A single **trailing** empty segment is a directory's trailing slash rather than an empty name
/// (`file:///D:/src/` and `file:///D:/` both name directories); an interior one (`file:///D://a`)
/// stays rejected.
///
/// A non-empty authority is accepted only when it is `localhost` or one of `local_hosts`, this
/// machine's own names ([`local_host_names`](crate::local_host_names)). Anything else is a
/// remote share (`file://server/share/a.png`), which no local read may follow. Callers that must
/// not honour a hostname at all pass an empty list.
///
/// **This one accepts a POSIX root as well as a drive letter**, and that is what an OSC 7 report
/// from a shell running inside WSL looks like: `file:///home/alice/src`. The directory a shell is
/// standing in is a fact about *that shell's* filesystem, and a Linux shell on this machine has no
/// drive letter to offer — `wslpath -w` would answer `\\wsl.localhost\<distro>\home\alice`, a UNC
/// whose authority this very function is obliged to reject as a remote share. Refusing the POSIX
/// spelling therefore does not keep a foreign path out; it only makes the most common directory in
/// WSL unnameable, so a WSL pane could never say where it is.
///
/// What the wider door does **not** do is make such a path resolvable as a Windows one. Everything
/// downstream that joins a relative reference onto this directory asks `is_local_absolute_path`
/// first (see [`resolve_relative_reference`]), which still means "drive-rooted"; a POSIX directory
/// therefore leaves relative image text undetected, which is the standing rule for a directory this
/// terminal cannot vouch for (`docs/shell-integration.md` §34-35) rather than a new exception. The
/// image peek keeps the strict reading too — see [`file_uri_to_local_image_path`].
/// **And it accepts the directory a shell with no encoder can still say.** `cmd.exe`'s whole
/// integration is its `PROMPT` variable, which has a substitution for the current directory and
/// none that could percent-encode it, so `D:\Code\C# Projects` goes out with the hash and the space
/// in it — and used to be recorded as `D:\Code\C`, or forgotten outright when a directory held a
/// `%`. A payload that is not a percent-encoded URI is read as the path it plainly is
/// (`bt_transcript::paths::Spelling`), which is the same acceptance the raw backslashes above
/// already had. The printed-reference door keeps the strict reading.
pub fn file_uri_to_local_path(uri: &str, local_hosts: &[String]) -> Option<PathBuf> {
    bt_transcript::paths::decode_file_uri(
        uri,
        local_hosts,
        bt_transcript::paths::TrailingSlash::Directory,
        bt_transcript::paths::Rooting::DriveOrPosixRoot,
        bt_transcript::paths::Spelling::EncodedOrVerbatim,
    )
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum InlineImageStreamAction {
    Bytes(Vec<u8>),
    Image(Vec<u8>),
    ShellIntegration(ShellIntegrationMarker),
    Progress(Option<crate::session::ProgressState>),
    /// One desktop notification a program asked for, over `OSC 9` or `OSC 777;notify`.
    Notification(crate::session::TerminalNotification),
    /// One `OSC 1337;RequestAttention=` a program sent (iTerm2's sequence, its spelling).
    ///
    /// A *report of the bytes* and nothing more: whether a `yes` is a new request or a repeat of
    /// one already standing is a question about the session's own ledger, and it is answered one
    /// layer up in [`crate::session::DualPlaneSession`]. This scanner only says what arrived.
    AttentionRequest(crate::session::AttentionRequest),
    /// One `OSC 777;folio-psreadline;<version>`: Folio's PowerShell integration saying that the
    /// pane's PSReadLine after the profile ran is not the one Folio gave it, and which version it
    /// is (T-INTEGRATION-INJECT-2-BUILD). A report for the log, nothing else.
    ForeignLineEditor(String),
    /// One OSC 7 report: the `file://` URI bytes the shell named its working directory with. An
    /// empty payload is the report "I no longer have one to give", which is a fact of its own and
    /// therefore still an action.
    WorkingDirectory(Vec<u8>),
    TooLarge,
}

/// FinalTerm Command Status markers used by PowerShell shell integration. Parameters after the
/// command letter do not affect region ownership; `D` retains a numeric exit status for session
/// attention facts, and `C` the number Folio's own shell integration gave the command.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShellIntegrationMarker {
    PromptStart,
    CommandStart,
    /// `C`. `number` is the command's number when the mark carries Folio's `folio=<n>` option
    /// (C1; the session-identity note's §2.6): the number the shell integration also exported to
    /// the command as `FOLIO_COMMAND`, so a hook line that names it can be placed in this
    /// command whatever order its pipe and this stream arrive in. `None` from every other shell
    /// integration, which writes no such option, and for an option that is not one decimal
    /// number from 1.
    CommandExecuted {
        number: Option<u64>,
    },
    CommandFinished {
        exit_code: Option<i32>,
    },
}

/// **The `folio=<n>` option of a `C` mark's parameters**, or `None`. Options are `;`-separated
/// `key=value` pairs, the shape other terminals give `133` options; one this build does not know
/// is read past. Only one such option, of plain decimal digits, names a number, and only one from
/// 1: a sign, a space, a number past `u64` or a second `folio=` is no mark this build's scripts
/// wrote.
fn folio_command_number(parameters: &[u8]) -> Option<u64> {
    let mut options = parameters
        .split(|byte| *byte == b';')
        .filter_map(|option| option.strip_prefix(b"folio="));
    let digits = options.next()?;
    if options.next().is_some() || digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(digits)
        .ok()?
        .parse::<u64>()
        .ok()
        .filter(|number| *number != 0)
}

/// The OSC sequences whose payload this scanner keeps whole and reads at the terminator.
///
/// Four sequences and one state, because all four are the same *machine*: hold the bytes between
/// the prefix and the terminator, drop the C0 controls that can never be part of a payload, stop
/// retaining past a limit, and hand what survives to one function at the end. Only that limit and
/// that function differ, so both hang off this enum rather than off four copies of the state —
/// a fifth text OSC is a variant and two match arms, not another pair of states.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TextOsc {
    /// `OSC 133;` — FinalTerm's command-status markers.
    ShellIntegration,
    /// `OSC 7;` — the working directory the shell reports.
    WorkingDirectory,
    /// `OSC 9;` — ConEmu's numbered subcommand slot (of which this terminal implements `4`,
    /// progress) and, for a body that is not a number, iTerm2's desktop notification.
    Osc9,
    /// `OSC 777;` — urxvt's `notify` extension, the only verb of that sequence anybody sends.
    Osc777,
}

impl TextOsc {
    /// How many payload bytes are kept before the sequence is abandoned.
    ///
    /// Two answers rather than one: a URI is a path and paths are long, while a marker, a
    /// progress report and a notification are all things a person reads. The limit is not a
    /// truncation — a payload that reaches it is dropped whole, because half a URI names a
    /// different directory and half a message is a message nobody wrote.
    fn payload_limit(self) -> usize {
        match self {
            Self::WorkingDirectory => MAX_OSC_7_URI_BYTES,
            Self::ShellIntegration => 128,
            Self::Osc9 | Self::Osc777 => MAX_OSC_NOTIFICATION_BYTES,
        }
    }

    fn finish(self, actions: &mut Vec<InlineImageStreamAction>, payload: Vec<u8>, oversized: bool) {
        match self {
            Self::ShellIntegration => finish_shell_integration(actions, &payload, oversized),
            Self::WorkingDirectory => finish_working_directory(actions, payload, oversized),
            Self::Osc9 => finish_osc_9(actions, &payload, oversized),
            Self::Osc777 => finish_osc_777(actions, &payload, oversized),
        }
    }
}

#[derive(Debug)]
enum StreamState {
    Ground,
    Escape,
    OscPrefix {
        held: Vec<u8>,
    },
    /// An OSC with a number this scanner does not own, held whole until it terminates so the
    /// ceiling in [`MAX_UNOWNED_OSC_BYTES`] can be a ceiling. `held` carries the introducer too.
    OscPass {
        held: Vec<u8>,
    },
    OscPassEscape {
        held: Vec<u8>,
    },
    /// An unowned OSC past the ceiling: everything up to its terminator is dropped.
    OscOverBudget,
    OscOverBudgetEscape,
    Osc1337(Osc1337Capture),
    AfterInlineEscape,
    Text {
        kind: TextOsc,
        payload: Vec<u8>,
        oversized: bool,
    },
    AfterTextEscape {
        kind: TextOsc,
        payload: Vec<u8>,
        oversized: bool,
    },
}

/// What `OSC 1337;` turned out to be, decided at its **first `=`** and not before.
///
/// `1337` is a number iTerm2 hung several unrelated payloads on, and this terminal now reads two of
/// them: `File=` (an inline image) and `RequestAttention=` (a program asking to be noticed). They
/// share a prefix and nothing else — one is megabytes of base64 read against a decoder, the other
/// is one of four words — so the shared prefix is where the split belongs, and it is a split rather
/// than a second scanner because the C0 handling, the terminator handling and the
/// bytes-are-swallowed-whole rule around them are the same machine for both.
///
/// **A key this terminal has no name for is swallowed exactly as it was before this variant
/// existed**: it becomes a [`InlineFileCapture`] whose header cannot begin `File=`, which finishes
/// as nothing. That is deliberate and not an oversight — `OSC 1337;SetMark` and its dozen siblings
/// were never printed to the grid, and beginning to print them would be this change's own
/// regression.
#[derive(Debug)]
enum Osc1337Capture {
    /// Before the first `=`: the key that decides which payload this is.
    Key(Vec<u8>),
    File(InlineFileCapture),
    /// After `RequestAttention=`: the value, read at the terminator.
    Attention(Vec<u8>),
}

impl Osc1337Capture {
    fn push(self, byte: u8, encoded_limit: usize) -> Self {
        match self {
            Self::Key(mut key) => {
                if byte == b'=' {
                    if key == b"RequestAttention" {
                        Self::Attention(Vec::new())
                    } else {
                        key.push(b'=');
                        Self::File(InlineFileCapture {
                            header: key,
                            ..InlineFileCapture::default()
                        })
                    }
                } else if key.len() < MAX_OSC_1337_KEY_BYTES {
                    key.push(byte);
                    Self::Key(key)
                } else {
                    // Past the bound the key is abandoned, and abandoning it is spelled as the
                    // file capture that has already given up on its header: one finish, one
                    // answer, and the answer is nothing.
                    Self::File(InlineFileCapture {
                        header_too_large: true,
                        ..InlineFileCapture::default()
                    })
                }
            }
            Self::Attention(mut value) => {
                if value.len() < MAX_OSC_1337_ATTENTION_VALUE_BYTES {
                    value.push(byte);
                }
                Self::Attention(value)
            }
            Self::File(mut capture) => {
                capture.push(byte, encoded_limit);
                Self::File(capture)
            }
        }
    }

    fn finish(self) -> Option<InlineImageStreamAction> {
        match self {
            // A payload that never reached an `=` names nothing.
            Self::Key(_) => None,
            Self::File(capture) => capture.finish(),
            Self::Attention(value) => {
                parse_request_attention(&value).map(InlineImageStreamAction::AttentionRequest)
            }
        }
    }
}

/// Read one `RequestAttention=` value, or refuse to read it.
///
/// iTerm2 defines four: `yes` enters a standing request, `no` withdraws it, `once` is a one-shot,
/// and `fireworks` is an animation this terminal does not have. **Three of the four are facts here
/// and the fourth is dropped in silence** — dropping is what "this terminal has no such gesture"
/// looks like from the program's side, and inventing a bell or a state out of it would be this
/// terminal answering a request it did not implement.
///
/// The spelling is matched exactly and no case is folded. iTerm2's own vocabulary is lower case
/// throughout, an unknown value is dropped whole (there is no half-understood attention request),
/// and a terminal that accepted `YES` would be teaching programs a dialect no other terminal
/// speaks.
fn parse_request_attention(value: &[u8]) -> Option<crate::session::AttentionRequest> {
    match value {
        b"yes" => Some(crate::session::AttentionRequest::Yes),
        b"no" => Some(crate::session::AttentionRequest::No),
        b"once" => Some(crate::session::AttentionRequest::Once),
        _ => None,
    }
}

#[derive(Debug, Default)]
struct InlineFileCapture {
    header: Vec<u8>,
    inline: Option<bool>,
    encoded: Vec<u8>,
    header_too_large: bool,
    payload_too_large: bool,
}

impl InlineFileCapture {
    fn push(&mut self, byte: u8, encoded_limit: usize) {
        if self.inline.is_none() {
            if byte == b':' {
                self.inline = parse_inline_file_header(&self.header);
            } else if self.header.len() < MAX_OSC_1337_FILE_HEADER_BYTES {
                self.header.push(byte);
            } else {
                self.header_too_large = true;
            }
        } else if self.inline == Some(true) && !self.payload_too_large {
            if self.encoded.len() < encoded_limit {
                self.encoded.push(byte);
            } else {
                self.encoded.clear();
                self.payload_too_large = true;
            }
        }
    }

    fn finish(self) -> Option<InlineImageStreamAction> {
        if self.header_too_large || self.inline != Some(true) {
            None
        } else if self.payload_too_large {
            Some(InlineImageStreamAction::TooLarge)
        } else if self.encoded.is_empty() {
            None
        } else {
            Some(InlineImageStreamAction::Image(self.encoded))
        }
    }
}

fn parse_inline_file_header(header: &[u8]) -> Option<bool> {
    let arguments = header.strip_prefix(b"File=")?;
    let mut inline = false;
    for argument in arguments.split(|byte| *byte == b';') {
        if let Some(value) = argument.strip_prefix(b"inline=") {
            inline = value == b"1";
        }
    }
    Some(inline)
}

/// Streaming OSC prefilter at the existing adapter parser seam.
///
/// The OSC sequences Folio gives meaning to — `1337;File=` (inline image),
/// `1337;RequestAttention=` (a standing request to be noticed), `133;` (shell
/// integration), `9;` (ConEmu progress and iTerm2 notifications), `777;` (urxvt notifications)
/// and `7;` (working directory) — are swallowed by `vte::ansi::Performer` before they
/// reach `alacritty_terminal::Term`, so they are recognized here instead. This is the whole of the
/// vendor face for all five: nothing upstream is patched.
///
/// Recognition is by exact prefix, and every byte of every other sequence stays on its unchanged
/// path — a prefix that turns out not to match is emitted whole the moment it is ruled out.
/// Unlike a second unbounded `vte::Parser`, this can also stop retaining an oversized payload
/// before its terminator arrives.
///
/// **`7;` and `777;` share their first byte and do not collide**, because the decision is made on
/// the whole prefix and not on a leading character: `7` alone is still a candidate for both, `7;`
/// is exactly one of them, and `77` has already ruled the shorter one out.
#[derive(Debug)]
pub(crate) struct Osc1337Scanner {
    state: StreamState,
    encoded_limit: usize,
}

impl Default for Osc1337Scanner {
    fn default() -> Self {
        Self {
            state: StreamState::Ground,
            encoded_limit: MAX_INLINE_IMAGE_BASE64_BYTES,
        }
    }
}

impl Osc1337Scanner {
    pub(crate) fn scan(&mut self, bytes: &[u8]) -> Vec<InlineImageStreamAction> {
        let mut actions = Vec::new();
        let mut ordinary = Vec::new();

        for &byte in bytes {
            let state = std::mem::replace(&mut self.state, StreamState::Ground);
            self.state = match state {
                StreamState::Ground => {
                    if byte == 0x1b {
                        StreamState::Escape
                    } else {
                        ordinary.push(byte);
                        StreamState::Ground
                    }
                }
                StreamState::Escape => {
                    if byte == b']' {
                        StreamState::OscPrefix {
                            held: vec![0x1b, b']'],
                        }
                    } else if byte == 0x1b {
                        ordinary.push(0x1b);
                        StreamState::Escape
                    } else {
                        ordinary.extend_from_slice(&[0x1b, byte]);
                        StreamState::Ground
                    }
                }
                StreamState::OscPrefix { mut held } => {
                    held.push(byte);
                    let body = &held[2..];
                    if b"1337;".starts_with(body)
                        || b"133;".starts_with(body)
                        || b"9;".starts_with(body)
                        || b"777;".starts_with(body)
                        || b"7;".starts_with(body)
                    {
                        let text = match body {
                            b"133;" => Some(TextOsc::ShellIntegration),
                            b"7;" => Some(TextOsc::WorkingDirectory),
                            b"9;" => Some(TextOsc::Osc9),
                            b"777;" => Some(TextOsc::Osc777),
                            _ => None,
                        };
                        if let Some(kind) = text {
                            flush_bytes(&mut actions, &mut ordinary);
                            StreamState::Text {
                                kind,
                                payload: Vec::new(),
                                oversized: false,
                            }
                        } else if body == b"1337;" {
                            flush_bytes(&mut actions, &mut ordinary);
                            StreamState::Osc1337(Osc1337Capture::Key(Vec::new()))
                        } else {
                            StreamState::OscPrefix { held }
                        }
                    } else if byte == 0x1b {
                        held.pop();
                        ordinary.extend_from_slice(&held);
                        StreamState::Escape
                    } else if byte == 0x07 {
                        ordinary.extend_from_slice(&held);
                        StreamState::Ground
                    } else {
                        StreamState::OscPass { held }
                    }
                }
                StreamState::OscPass { mut held } => match byte {
                    // BEL, CAN and SUB all end the string where the parser behind this one is
                    // concerned, and it dispatches what it has for each of them. Pass the whole
                    // sequence on so it makes exactly that decision.
                    0x07 | 0x18 | 0x1a => {
                        held.push(byte);
                        ordinary.extend_from_slice(&held);
                        StreamState::Ground
                    }
                    0x1b => StreamState::OscPassEscape { held },
                    _ => {
                        if held.len() < MAX_UNOWNED_OSC_BYTES {
                            held.push(byte);
                            StreamState::OscPass { held }
                        } else {
                            StreamState::OscOverBudget
                        }
                    }
                },
                StreamState::OscPassEscape { mut held } => {
                    if byte == b'\\' {
                        held.extend_from_slice(&[0x1b, b'\\']);
                        ordinary.extend_from_slice(&held);
                        StreamState::Ground
                    } else if byte == b']' {
                        // One ESC does two jobs there: it ends this string and introduces the
                        // next one. Pass the payload on and let the fresh prefix carry the ESC.
                        ordinary.extend_from_slice(&held);
                        StreamState::OscPrefix {
                            held: vec![0x1b, b']'],
                        }
                    } else if byte == 0x1b {
                        ordinary.extend_from_slice(&held);
                        ordinary.push(0x1b);
                        StreamState::Escape
                    } else {
                        held.extend_from_slice(&[0x1b, byte]);
                        ordinary.extend_from_slice(&held);
                        StreamState::Ground
                    }
                }
                StreamState::OscOverBudget => match byte {
                    0x07 | 0x18 | 0x1a => StreamState::Ground,
                    0x1b => StreamState::OscOverBudgetEscape,
                    _ => StreamState::OscOverBudget,
                },
                StreamState::OscOverBudgetEscape => {
                    if byte == b'\\' {
                        StreamState::Ground
                    } else if byte == b']' {
                        StreamState::OscPrefix {
                            held: vec![0x1b, b']'],
                        }
                    } else if byte == 0x1b {
                        StreamState::Escape
                    } else {
                        ordinary.extend_from_slice(&[0x1b, byte]);
                        StreamState::Ground
                    }
                }
                StreamState::Osc1337(capture) => match byte {
                    0x07 => {
                        finish_capture(&mut actions, &mut ordinary, capture);
                        StreamState::Ground
                    }
                    0x1b => {
                        finish_capture(&mut actions, &mut ordinary, capture);
                        StreamState::AfterInlineEscape
                    }
                    0x18 | 0x1a => {
                        finish_capture(&mut actions, &mut ordinary, capture);
                        ordinary.push(byte);
                        StreamState::Ground
                    }
                    0x00..=0x06 | 0x08..=0x17 | 0x19 | 0x1c..=0x1f => StreamState::Osc1337(capture),
                    _ => StreamState::Osc1337(capture.push(byte, self.encoded_limit)),
                },
                StreamState::AfterInlineEscape => {
                    if byte == b'\\' {
                        StreamState::Ground
                    } else if byte == b']' {
                        StreamState::OscPrefix {
                            held: vec![0x1b, b']'],
                        }
                    } else if byte == 0x1b {
                        ordinary.push(0x1b);
                        StreamState::Escape
                    } else {
                        ordinary.extend_from_slice(&[0x1b, byte]);
                        StreamState::Ground
                    }
                }
                StreamState::Text {
                    kind,
                    mut payload,
                    mut oversized,
                } => match byte {
                    0x07 => {
                        kind.finish(&mut actions, payload, oversized);
                        StreamState::Ground
                    }
                    0x1b => StreamState::AfterTextEscape {
                        kind,
                        payload,
                        oversized,
                    },
                    0x18 | 0x1a => StreamState::Ground,
                    0x00..=0x06 | 0x08..=0x17 | 0x19 | 0x1c..=0x1f => StreamState::Text {
                        kind,
                        payload,
                        oversized,
                    },
                    _ => {
                        if payload.len() < kind.payload_limit() {
                            payload.push(byte);
                        } else {
                            oversized = true;
                        }
                        StreamState::Text {
                            kind,
                            payload,
                            oversized,
                        }
                    }
                },
                StreamState::AfterTextEscape {
                    kind,
                    payload,
                    oversized,
                } => {
                    if byte == b'\\' {
                        kind.finish(&mut actions, payload, oversized);
                        StreamState::Ground
                    } else if byte == b']' {
                        // A nested OSC terminates the malformed outer sequence and begins a fresh
                        // one. This bounds recovery without manufacturing a semantic event.
                        StreamState::OscPrefix {
                            held: vec![0x1b, b']'],
                        }
                    } else if byte == 0x1b {
                        StreamState::AfterTextEscape {
                            kind,
                            payload,
                            oversized,
                        }
                    } else {
                        // Anything else cancels the string this scanner owns *and begins a
                        // sequence of its own* — `ESC [` is the commonest of them, and it is what
                        // a program prints when it sets a colour on the row after a mark. The
                        // payload is dropped, because it was never terminated and half a mark is
                        // not a mark; the two bytes that cancelled it are not ours to drop, and
                        // dropping them printed the rest of the sequence as text (review row
                        // R3-18). The OSC 1337 twin above has always re-emitted them.
                        ordinary.extend_from_slice(&[0x1b, byte]);
                        StreamState::Ground
                    }
                }
            };
        }
        flush_bytes(&mut actions, &mut ordinary);
        actions
    }
}

/// Report one terminated OSC 7.
///
/// A payload we had to truncate is reported as *no* directory rather than as the prefix we
/// happened to keep: the shell said it moved, and half a URI is a different directory, not a
/// smaller one. The session's response to an unresolvable report is to forget — see
/// `DualPlaneSession::set_reported_working_directory`.
fn finish_working_directory(
    actions: &mut Vec<InlineImageStreamAction>,
    payload: Vec<u8>,
    oversized: bool,
) {
    actions.push(InlineImageStreamAction::WorkingDirectory(if oversized {
        Vec::new()
    } else {
        payload
    }));
}

fn finish_shell_integration(
    actions: &mut Vec<InlineImageStreamAction>,
    payload: &[u8],
    oversized: bool,
) {
    if oversized {
        return;
    }
    let Some((&command, parameters)) = payload.split_first() else {
        return;
    };
    if !parameters.is_empty() && parameters.first() != Some(&b';') {
        return;
    }
    let marker = match command {
        b'A' => ShellIntegrationMarker::PromptStart,
        b'B' => ShellIntegrationMarker::CommandStart,
        b'C' => ShellIntegrationMarker::CommandExecuted {
            number: folio_command_number(parameters),
        },
        b'D' => ShellIntegrationMarker::CommandFinished {
            exit_code: parameters
                .strip_prefix(b";")
                .filter(|value| !value.is_empty())
                .and_then(|value| std::str::from_utf8(value).ok())
                .and_then(|value| value.parse().ok()),
        },
        _ => return,
    };
    actions.push(InlineImageStreamAction::ShellIntegration(marker));
}

/// Split `payload` at its **first** separator, or report that it has none.
///
/// The first and not every one, and that is load-bearing in both places this is used: a
/// notification body is allowed to contain semicolons and an `OSC 777` title is not allowed to
/// swallow them (foot's rule, and the only one anybody implements — "Folio will split title from
/// body at the first ';', with any remaining ';' characters treated as part of body").
fn split_once(payload: &[u8], separator: u8) -> (&[u8], Option<&[u8]>) {
    match payload.iter().position(|byte| *byte == separator) {
        Some(index) => (&payload[..index], Some(&payload[index + 1..])),
        None => (payload, None),
    }
}

/// Read one terminated `OSC 9`, which is two protocols sharing a number.
///
/// ConEmu gave `OSC 9` a **numbered subcommand slot** — `1` sleep, `2` message box, `3` tab title,
/// `4` progress, and eight more — while iTerm2 gave the same sequence a single free-text field
/// that is a desktop notification. Windows Terminal implements only the progress arm; Ghostty is
/// the terminal that implements both, and its rule is the one written here because it is the only
/// one that can be stated in a sentence: **a body whose first field is entirely digits is
/// ConEmu's, and every other body is iTerm2's.**
///
/// Of ConEmu's numbers this terminal implements exactly one. The rest are *dropped rather than
/// notified about*: `OSC 9;9;C:\src` is a shell saying where it is, and raising a toast reading
/// "9;C:\src" would be this terminal inventing a message no program wrote. That is the whole cost
/// of the rule, and its price is stated in Ghostty's docs as well — a notification whose text
/// really does begin `12;` cannot be sent over `OSC 9`, and `OSC 777` is where it belongs.
fn finish_osc_9(actions: &mut Vec<InlineImageStreamAction>, payload: &[u8], oversized: bool) {
    if oversized {
        return;
    }
    let (head, rest) = split_once(payload, b';');
    if !head.is_empty() && head.iter().all(u8::is_ascii_digit) {
        if head == b"4"
            && let Some(progress) = parse_progress(rest.unwrap_or_default())
        {
            actions.push(InlineImageStreamAction::Progress(progress));
        }
        return;
    }
    push_notification(
        actions,
        crate::session::NotificationSource::Osc9,
        None,
        payload,
    );
}

/// `OSC 777`'s verb for Folio's own report about a pane's PSReadLine ([`finish_osc_777`]).
const FOLIO_PSREADLINE_VERB: &[u8] = b"folio-psreadline";

/// Read one terminated `OSC 777`.
///
/// The sequence has a verb slot and exactly one verb anybody else sends; WezTerm says so outright
/// ("only the notify extension is supported") and so does this. An unknown verb is dropped whole
/// rather than read as a title, because `OSC 777;foo;bar` is somebody else's extension and its
/// second field is not a name for anything.
///
/// **One verb is Folio's own**: `folio-psreadline;<version>`, which Folio's PowerShell integration
/// (`folio.ps1`) sends once when the pane's PSReadLine after the profile ran is not the copy Folio
/// put on the pane's module path. A version is digits, letters, `.`, `-` and `+`, at most 64 of
/// them; anything else is not a version and the sequence is dropped.
///
/// `OSC 777;notify;<title>` with no body is a notification: a title is a message. `OSC 777;notify`
/// with neither is not — there is nothing in it to show.
fn finish_osc_777(actions: &mut Vec<InlineImageStreamAction>, payload: &[u8], oversized: bool) {
    if oversized {
        return;
    }
    let (verb, rest) = split_once(payload, b';');
    if verb == FOLIO_PSREADLINE_VERB {
        if let Some(version) = rest
            .filter(|version| {
                !version.is_empty()
                    && version.len() <= 64
                    && version
                        .iter()
                        .all(|byte| byte.is_ascii_alphanumeric() || b".-+".contains(byte))
            })
            .and_then(|version| std::str::from_utf8(version).ok())
        {
            actions.push(InlineImageStreamAction::ForeignLineEditor(
                version.to_owned(),
            ));
        }
        return;
    }
    if verb != b"notify" {
        return;
    }
    let Some(rest) = rest else {
        return;
    };
    let (title, body) = split_once(rest, b';');
    push_notification(
        actions,
        crate::session::NotificationSource::Osc777,
        Some(title),
        body.unwrap_or_default(),
    );
}

/// File one notification, if what arrived is one.
///
/// Two refusals, and neither is a policy about notifications — they are both "this is not a
/// message":
///
/// * **bytes that are not UTF-8.** Every other payload this scanner reads has a fallback that
///   means something (an unreadable URI is "no directory"), but there is no such thing as a
///   half-decoded sentence to show a person, and lossy decoding would put replacement characters
///   into a toast.
/// * **nothing to say.** A sequence carrying neither a title nor a body is a notification with no
///   content; the application would raise a toast that is a blank rectangle.
///
/// An empty title with a body is not that case — it is `OSC 9`'s ordinary shape said in `OSC 777`,
/// and the title falls back to the pane's own name exactly as `OSC 9`'s absent one does.
fn push_notification(
    actions: &mut Vec<InlineImageStreamAction>,
    source: crate::session::NotificationSource,
    title: Option<&[u8]>,
    body: &[u8],
) {
    let title = match title {
        Some(bytes) => match std::str::from_utf8(bytes) {
            Ok(text) => Some(text),
            Err(_) => return,
        },
        None => None,
    };
    let Ok(body) = std::str::from_utf8(body) else {
        return;
    };
    let title = title.filter(|text| !text.is_empty());
    if title.is_none() && body.is_empty() {
        return;
    }
    actions.push(InlineImageStreamAction::Notification(
        crate::session::TerminalNotification {
            title: title.map(str::to_owned),
            body: body.to_owned(),
            source,
            // The scanner sees no marks; the session says which command was running when it
            // takes the notification off the stream.
            command: None,
        },
    ));
}

fn parse_progress(payload: &[u8]) -> Option<Option<crate::session::ProgressState>> {
    let mut fields = payload.split(|byte| *byte == b';');
    let status = std::str::from_utf8(fields.next()?)
        .ok()?
        .parse::<u8>()
        .ok()?;
    let percentage = match fields.next() {
        Some(value) => Some(parse_progress_percentage(value)?),
        None => None,
    };
    if fields.next().is_some() {
        return None;
    }
    match status {
        0 => Some(None),
        1 => Some(Some(crate::session::ProgressState::Normal(percentage?))),
        2 => Some(Some(crate::session::ProgressState::Error(percentage))),
        3 => Some(Some(crate::session::ProgressState::Indeterminate)),
        4 => Some(Some(crate::session::ProgressState::Paused(percentage))),
        _ => None,
    }
}

fn parse_progress_percentage(value: &[u8]) -> Option<u8> {
    let value = std::str::from_utf8(value).ok()?.parse::<i64>().ok()?;
    Some(value.clamp(0, 100) as u8)
}

fn finish_capture(
    actions: &mut Vec<InlineImageStreamAction>,
    ordinary: &mut Vec<u8>,
    capture: Osc1337Capture,
) {
    flush_bytes(actions, ordinary);
    if let Some(action) = capture.finish() {
        actions.push(action);
    }
}

fn flush_bytes(actions: &mut Vec<InlineImageStreamAction>, ordinary: &mut Vec<u8>) {
    if !ordinary.is_empty() {
        actions.push(InlineImageStreamAction::Bytes(std::mem::take(ordinary)));
    }
}

fn decoded_len_upper_bound(encoded: &[u8]) -> Option<usize> {
    if encoded.is_empty() || !encoded.len().is_multiple_of(4) {
        return None;
    }
    let padding = encoded
        .iter()
        .rev()
        .take_while(|&&byte| byte == b'=')
        .count();
    if padding > 2 {
        return None;
    }
    encoded
        .len()
        .checked_div(4)?
        .checked_mul(3)?
        .checked_sub(padding)
}

/// Stable 128-bit FNV-1a. This is an artifact/cache identity rather than an authenticity boundary;
/// 128 bits makes accidental collision across terminal image payloads negligible without adding a
/// second hashing implementation to the event path (hashing remains worker-only).
fn content_hash_128(bytes: &[u8]) -> u128 {
    const OFFSET: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    const PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;
    bytes.iter().fold(OFFSET, |hash, byte| {
        (hash ^ u128::from(*byte)).wrapping_mul(PRIME)
    })
}

#[cfg(test)]
mod tests {
    /// R1-14. A sequence nobody terminates is not a title, and this scanner is the one place
    /// every byte from the child passes through, so it is where the ceiling belongs.
    #[test]
    fn an_unterminated_osc_forwards_at_most_the_ceiling() {
        let mut scanner = Osc1337Scanner::default();
        let mut bytes = b"\x1b]0;".to_vec();
        bytes.extend(std::iter::repeat_n(b'A', 4 * 1024 * 1024));
        let forwarded = scanner
            .scan(&bytes)
            .iter()
            .map(|action| match action {
                InlineImageStreamAction::Bytes(bytes) => bytes.len(),
                _ => 0,
            })
            .sum::<usize>();
        assert!(
            forwarded <= MAX_UNOWNED_OSC_BYTES + 16,
            "the scanner passed on {forwarded} bytes of a sequence that never ended"
        );
    }

    use super::*;

    /// The threads a start hook ran on, in [`a_pool_thread_runs_its_start_hook_and_a_bare_one_runs_none`].
    static STARTED_ON: std::sync::Mutex<Vec<std::thread::ThreadId>> =
        std::sync::Mutex::new(Vec::new());

    fn record_the_starting_thread() {
        STARTED_ON.lock().unwrap().push(std::thread::current().id());
    }

    /// RED (CC-4) — **every thread of the resample pool runs the start hook it was built with,
    /// before its first work; a pool built with none builds, and runs none.**
    ///
    /// The hook is the host's (`crate::host`): Folio's desktop build puts the thread in the band
    /// below normal, and a browser build installs nothing.
    ///
    /// MUTATION: drop the `start_handler` arm of `build_resample_pool` — the hooked pool's
    /// threads record nothing and the second assertion goes red. Call the hook from the bare arm
    /// too (a stand-in that always installs one) and the last assertion goes red.
    #[test]
    fn a_pool_thread_runs_its_start_hook_and_a_bare_one_runs_none() {
        let pool = build_resample_pool(Some(record_the_starting_thread)).expect("the pool builds");
        let workers: std::collections::HashSet<_> = pool
            .broadcast(|_| std::thread::current().id())
            .into_iter()
            .collect();
        assert_eq!(
            workers.len(),
            pool.current_num_threads(),
            "one id per thread"
        );
        let started: std::collections::HashSet<_> =
            STARTED_ON.lock().unwrap().iter().copied().collect();
        assert_eq!(
            started, workers,
            "each of the pool's threads ran the hook, and only they"
        );
        assert!(
            pool.broadcast(|_| std::thread::current().name().map(ToOwned::to_owned))
                .iter()
                .all(|name| name
                    .as_deref()
                    .is_some_and(|name| name.starts_with("bt-image-resample-"))),
            "the threads keep the lane's name"
        );

        let before = STARTED_ON.lock().unwrap().len();
        let bare = build_resample_pool(None).expect("a pool with no hook builds");
        bare.broadcast(|_| ());
        assert_eq!(
            STARTED_ON.lock().unwrap().len(),
            before,
            "with no hook, nothing ran"
        );
    }

    // 1x1 opaque red PNG.
    const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";

    /// Whether this platform's absolute paths are drive-rooted with `\` between names (Windows)
    /// rather than rooted at `/` — which spelling the fixtures below are written in, and the
    /// expected answer of the few rows whose fact is the grammar itself.
    const DRIVE_ROOTED: bool = cfg!(windows);

    /// `below` (written with `/`) as this platform spells an absolute path: under the drive `D:`
    /// with `\` on Windows, under `/` elsewhere. Every absolute fixture of this module is built
    /// here, so a fact about detection is asserted in the spelling a shell on this platform prints.
    fn rooted(below: &str) -> String {
        if DRIVE_ROOTED {
            format!(r"D:\{}", below.replace('/', r"\"))
        } else {
            format!("/{below}")
        }
    }

    /// [`rooted`] with `/` between the names — the spelling `C:/tmp/a.png` a Windows program may
    /// also print, and the only spelling there is elsewhere.
    fn rooted_with_slashes(below: &str) -> String {
        if DRIVE_ROOTED {
            format!("D:/{below}")
        } else {
            format!("/{below}")
        }
    }

    /// The `file:` URI naming [`rooted`]`(below)`; `below` is written already percent-encoded.
    fn rooted_uri(below: &str) -> String {
        format!("file://{}", rooted_uri_path(below))
    }

    /// The path part of [`rooted_uri`], authority excluded: `/D:/below` or `/below`.
    fn rooted_uri_path(below: &str) -> String {
        if DRIVE_ROOTED {
            format!("/D:/{below}")
        } else {
            format!("/{below}")
        }
    }

    /// PIN — **the image lane reads the one lexicon, so what the boundary rules learn, it learns**
    /// (§7.1.5j ⑧, checked after the 2026-08-21 slice moved two of them).
    ///
    /// Two changes reach here through `bt_transcript::paths` rather than through this file. The
    /// **released tail**: a picture named at the end of a Chinese sentence is now a picture, where
    /// before the full stop went into the name and the extension read `png。`. And the **located
    /// reference**: the extension question is asked of the path, so `a.png:12` names a picture —
    /// the `:12` is a coordinate in a space a picture does not have, but where the reference
    /// *stops* is one question with one answer, and this file is not the place to give it a second.
    #[test]
    fn the_image_lane_reads_the_boundary_rules_the_one_lexicon_holds() {
        let spans = |text: &str| {
            detect_local_image_path_candidates(text)
                .into_iter()
                .map(|candidate| candidate.path)
                .collect::<Vec<_>>()
        };
        let shot = rooted("shots/a.png");
        assert_eq!(spans(&format!("见 {shot}。")), std::slice::from_ref(&shot));
        assert_eq!(spans(&format!("{shot}:12")), std::slice::from_ref(&shot));
        // The **sentence's** full stop, learned here the same way and on the same day it was ruled
        // on (2026-09-05, boundary table rows 57–61; row 16 overturned). A stop at the end of a
        // token is a seam, so the token offers `a.png` behind `a.png.` — and the extension question
        // is asked of every reading, so the picture at the end of an English sentence is a picture
        // exactly as the one at the end of a Chinese sentence became one above. The whole string
        // still goes first and still fails the extension list, which is why only one span comes
        // back.
        assert_eq!(spans(&format!("{shot}.")), [shot]);
    }

    #[test]
    fn png_decodes_to_rgba_artifact_with_content_identity() {
        let decoded = decode_inline_image(InlineImageTask {
            occurrence_id: 7,
            source: InlineImageSource::Osc1337(PNG.as_bytes().to_vec()),
        })
        .unwrap();
        assert_eq!(decoded.occurrence_id, 7);
        assert_eq!((decoded.width_px, decoded.height_px), (1, 1));
        assert_eq!(decoded.rgba.len(), 4);
        assert!(decoded.key.starts_with("image:"));
        assert!(!decoded.animated);
    }

    #[test]
    fn gif_decodes_only_its_first_frame_and_marks_the_record_animated() {
        let decoded = decode_inline_image(InlineImageTask {
            occurrence_id: 8,
            source: InlineImageSource::Osc1337(
                b"R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==".to_vec(),
            ),
        })
        .unwrap();
        assert_eq!((decoded.width_px, decoded.height_px), (1, 1));
        assert_eq!(decoded.rgba.len(), 4);
        assert!(decoded.animated);
    }

    #[test]
    fn apng_decodes_its_default_frame_and_marks_the_record_animated() {
        let mut png = STANDARD.decode(PNG).unwrap();
        let insert_at = 8 + 4 + 4 + 13 + 4;
        let mut animation_chunks = png_chunk(b"acTL", &[0, 0, 0, 1, 0, 0, 0, 0]);
        animation_chunks.extend(png_chunk(
            b"fcTL",
            &[
                0, 0, 0, 0, // sequence
                0, 0, 0, 1, // width
                0, 0, 0, 1, // height
                0, 0, 0, 0, // x
                0, 0, 0, 0, // y
                0, 1, // delay numerator
                0, 1, // delay denominator
                0, 0, // dispose, blend
            ],
        ));
        png.splice(insert_at..insert_at, animation_chunks);
        let decoded = decode_inline_image(InlineImageTask {
            occurrence_id: 9,
            source: InlineImageSource::Osc1337(STANDARD.encode(png).into_bytes()),
        })
        .unwrap();
        assert_eq!((decoded.width_px, decoded.height_px), (1, 1));
        assert!(decoded.animated);
    }

    fn png_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut chunk = Vec::with_capacity(12 + data.len());
        chunk.extend_from_slice(&(data.len() as u32).to_be_bytes());
        chunk.extend_from_slice(kind);
        chunk.extend_from_slice(data);
        let mut crc_input = Vec::with_capacity(4 + data.len());
        crc_input.extend_from_slice(kind);
        crc_input.extend_from_slice(data);
        chunk.extend_from_slice(&crc32(&crc_input).to_be_bytes());
        chunk
    }

    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = u32::MAX;
        for byte in bytes {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                let mask = 0_u32.wrapping_sub(crc & 1);
                crc = (crc >> 1) ^ (0xedb8_8320 & mask);
            }
        }
        !crc
    }

    /// The parallel pass is a faster spelling of the serial one, not a second resampler.
    ///
    /// f32 addition is not associative, so a resampler that summed its taps in another
    /// order would shift pixels by a unit here and there — enough that no golden buffer,
    /// no screenshot and no texture comparison could be carried across the change. This
    /// walks upscales, downscales, the mixed case, the one-pixel edges and a
    /// non-power-of-two size, and demands the *bytes*.
    #[test]
    fn the_parallel_pass_lands_on_the_same_bits_the_serial_one_did() {
        use image::{ImageBuffer, Rgba, imageops::FilterType};

        // Deterministic, and structured rather than flat: a flat picture would agree
        // under any kernel at all.
        let noise = |width: u32, height: u32| -> Vec<u8> {
            let mut bytes = Vec::with_capacity(width as usize * height as usize * 4);
            let mut state = 0x2545_f491_4f6c_dd1d_u64;
            for y in 0..height {
                for x in 0..width {
                    state ^= state << 13;
                    state ^= state >> 7;
                    state ^= state << 17;
                    bytes.extend_from_slice(&[
                        (x * 7) as u8,
                        (y * 11) as u8,
                        (state >> 33) as u8,
                        if (x + y) % 5 == 0 { 40 } else { 255 },
                    ]);
                }
            }
            bytes
        };

        for &(sw, sh, dw, dh) in &[
            (37_u32, 23_u32, 11_u32, 9_u32), // a real downscale
            (11, 9, 37, 23),                 // and the magnification back
            (64, 16, 17, 61),                // one axis each way at once
            (5, 5, 1, 1),                    // down to a single pixel
            (1, 1, 6, 4),                    // and out from one
            (40, 40, 39, 41),                // a hair either side of identity
        ] {
            let source = noise(sw, sh);
            let buffer: ImageBuffer<Rgba<u8>, Vec<u8>> =
                ImageBuffer::from_raw(sw, sh, source.clone()).unwrap();
            let reference =
                image::imageops::resize(&buffer, dw, dh, FilterType::Lanczos3).into_raw();
            // Both sides of `PARALLEL_RESAMPLE_FLOOR_BYTES` at every one of these
            // sizes: a threshold that could change the picture would be invisible to
            // any test that stayed on one side of it.
            for across in [false, true] {
                let ours = resize_lanczos3_rgba8_across(&source, sw, sh, dw, dh, across);
                assert_eq!(
                    ours, reference,
                    "{sw}x{sh} -> {dw}x{dh} (across={across}) must be the same bytes the \
                     serial kernel gave"
                );
            }
        }

        // Nothing to sample from, or nowhere to put it: the size asked for, zeroed.
        assert_eq!(
            resize_lanczos3_rgba8(&[], 0, 0, 3, 2),
            vec![0_u8; 3 * 2 * 4]
        );
        assert!(resize_lanczos3_rgba8(&noise(4, 4), 4, 4, 0, 5).is_empty());
    }

    #[test]
    fn resampling_produces_display_sized_pixels_under_a_size_bearing_identity() {
        // A 4x4 image split left-black / right-white, downscaled to 2x2: separable resampling of a
        // vertically uniform image keeps each column band's colour, so the result is provably a
        // resample and not a crop.
        let mut rgba = Vec::new();
        for _ in 0..4 {
            for x in 0..4 {
                let value = if x < 2 { 0 } else { 255 };
                rgba.extend_from_slice(&[value, value, value, 255]);
            }
        }
        let task = InlineImageScaleTask {
            occurrence_id: 5,
            content_key: "image:abc".to_owned(),
            rgba: Arc::from(rgba),
            width_px: 4,
            height_px: 4,
            display_width_px: 2,
            display_height_px: 2,
        };
        let scaled = scale_inline_image(&task);
        assert_eq!(scaled.occurrence_id, 5);
        assert_eq!(scaled.content_key, "image:abc");
        assert_eq!(scaled.key, "image:abc@2x2");
        assert_eq!((scaled.width_px, scaled.height_px), (2, 2));
        assert_eq!(scaled.rgba.len(), 2 * 2 * 4);
        assert!(scaled.rgba[0] < 64, "the left half stays dark");
        assert!(scaled.rgba[4] > 192, "the right half stays light");

        // The same content at a second display size is a second texture identity, never a reuse.
        let larger = scale_inline_image(&InlineImageScaleTask {
            display_width_px: 8,
            display_height_px: 8,
            ..task.clone()
        });
        assert_ne!(larger.key, scaled.key);
        assert_eq!(larger.rgba.len(), 8 * 8 * 4);

        // A request already at the native size shares the decode's buffer rather than copying it.
        let identity = scale_inline_image(&InlineImageScaleTask {
            display_width_px: 4,
            display_height_px: 4,
            ..task.clone()
        });
        assert_eq!(identity.key, "image:abc@4x4");
        assert!(Arc::ptr_eq(&identity.rgba, &task.rgba));
    }

    #[test]
    fn malformed_and_oversized_base64_are_rejected_without_panicking() {
        assert_eq!(
            decode_inline_image(InlineImageTask {
                occurrence_id: 1,
                source: InlineImageSource::Osc1337(b"not base64!".to_vec()),
            }),
            Err(InlineImageDecodeError::InvalidBase64)
        );
        let encoded_len = MAX_INLINE_IMAGE_BYTES.div_ceil(3) * 4 + 4;
        assert_eq!(
            decode_inline_image(InlineImageTask {
                occurrence_id: 2,
                source: InlineImageSource::Osc1337(vec![b'A'; encoded_len]),
            }),
            Err(InlineImageDecodeError::TooLarge)
        );
    }

    #[test]
    fn local_path_candidate_boundaries_are_conservative_and_cc_exact() {
        let picture = rooted("Users/alice/Pictures/1.png");
        assert_eq!(
            detect_local_image_path_candidates(&format!("[Image: source: {picture}]")),
            vec![LocalImagePathCandidate {
                path: picture.clone(),
                byte_start: 16,
                byte_end: 16 + picture.len(),
                shape: ImageReferenceShape::Native,
            }]
        );
        let spaced = rooted("Users/alice/My Pictures/one two.WEBP");
        assert_eq!(
            detect_local_image_path_candidates(&format!(r#"[Image: source: "{spaced}"]"#))[0].path,
            spaced
        );
        let slashed = rooted_with_slashes("tmp/picture.jpeg");
        assert_eq!(
            detect_local_image_path_candidates(&format!("source={slashed}]ignored.png"))[0].path,
            slashed
        );
        let svg = rooted("tmp/image.svg");
        assert_eq!(
            detect_local_image_path_candidates(&format!("[Image: source: {svg}]"))[0].path,
            svg,
            "svg joined the admissible extensions with the 2026-08-02 static-raster slice"
        );
        for rejected in [
            r"[Image: source: relative\image.png]".to_owned(),
            r"[Image: source: \\server\share\image.png]".to_owned(),
            format!("[Image: source: {}]", rooted("tmp/image.bmp")),
            format!(
                r#"[Image: source: "{}]"#,
                rooted("tmp/unterminated image.png")
            ),
            format!("prefixX{}", rooted("tmp/image.png")),
        ] {
            assert!(
                detect_local_image_path_candidates(&rejected).is_empty(),
                "unexpected candidate in {rejected:?}"
            );
        }
    }

    /// PIN (boundary defect, 2026-08-02): a path is opened by any character that could not be
    /// continuing a token, and closed by any closing delimiter — in every script, not only ASCII.
    /// The report that produced this: a path inside full-width parentheses in CJK prose was
    /// invisible to the detector from both ends at once, because the byte before `D` was a UTF-8
    /// continuation byte and the byte after `.png` was another one.
    #[test]
    fn path_candidates_open_after_any_non_token_character_and_close_at_any_closing_delimiter() {
        let preview = rooted("Developer/lunar-workshop/layout-preview.png");
        for (open, close) in [
            ("（", "）"),
            ("见图（", "）"),
            ("「", "」"),
            ("【", "】"),
            ("路径：", ""),
            ("(", ")"),
            ("<", ">"),
            ("《", "》"),
            ("“", "”"),
            ("图\u{3000}", ""),
        ] {
            let accepted = format!("{open}{preview}{close}");
            let accepted = accepted.as_str();
            let candidates = detect_local_image_path_candidates(accepted);
            assert_eq!(
                candidates
                    .iter()
                    .map(|candidate| candidate.path.as_str())
                    .collect::<Vec<_>>(),
                vec![preview.as_str()],
                "a path in {accepted:?} must be seen whole"
            );
            assert_eq!(
                &accepted[candidates[0].byte_start..candidates[0].byte_end],
                candidates[0].path,
                "the span must address the path text exactly in {accepted:?}"
            );
        }
        let nested = rooted("a/b.png");
        for rejected in [
            // A root that continues a token is a suffix of that token, never a path. The `/` case
            // is load-bearing: it is what keeps a `file://` URI out of the native scan.
            rooted_uri("Developer/lunar-workshop/layout-preview.png"),
            format!("见{nested}"),
            format!("v1.{nested}"),
            format!("x-{nested}"),
            format!("x_{nested}"),
            format!(r"sub\{nested}"),
        ] {
            assert!(
                detect_local_image_path_candidates(&rejected).is_empty(),
                "unexpected native candidate in {rejected:?}"
            );
        }
        // A quoted path keeps every delimiter it contains; quoting is how a filename that really
        // ends in `）` is spelled.
        assert_eq!(
            detect_local_image_path_candidates(&format!("（\"{}\"）", rooted("a/b（1）.png")))[0]
                .path,
            rooted("a/b（1）.png")
        );
    }

    /// PIN (file:// peek admission, 2026-08-02): a URI reaching the peek is decoded as a URI —
    /// per-segment percent decoding, authority checked — and then passes exactly the gates a
    /// printed path passes. Nothing here loosens what may be previewed; it only widens how the
    /// same file may be *named*.
    #[test]
    fn file_uris_resolve_to_local_image_paths_under_the_same_admission_gates() {
        for (uri, expected) in [
            (
                rooted_uri("Developer/lunar-workshop/layout-preview.png"),
                rooted("Developer/lunar-workshop/layout-preview.png"),
            ),
            (rooted_uri("x%20y.png"), rooted("x y.png")),
            (rooted_uri("%E5%9B%BE%E7%89%87.PNG"), rooted("图片.PNG")),
            (
                format!("FILE://{}", rooted_uri_path("a.png")),
                rooted("a.png"),
            ),
            (
                format!("file://localhost{}", rooted_uri_path("a.png")),
                rooted("a.png"),
            ),
            (rooted_uri("a.png#anchor"), rooted("a.png")),
            (rooted_uri("a.png?v=2"), rooted("a.png")),
        ] {
            assert_eq!(
                file_uri_to_local_image_path(&uri),
                Some(PathBuf::from(expected)),
                "{uri:?}"
            );
        }
        // A URI rooted at `/` is a drive-less name on Windows, which no reference there may be,
        // and an ordinary absolute path everywhere else.
        for (posix_rooted, elsewhere) in [
            ("file:///etc/a.png", "/etc/a.png"),
            ("file:///a.png", "/a.png"),
        ] {
            assert_eq!(
                file_uri_to_local_image_path(posix_rooted),
                (!DRIVE_ROOTED).then(|| PathBuf::from(elsewhere)),
                "{posix_rooted:?}"
            );
        }
        // `%5C` decodes to `\`, a separator on Windows — where it is refused like `%2F` below —
        // and an ordinary character of a name everywhere else.
        assert_eq!(
            file_uri_to_local_image_path(&rooted_uri("a%5Cb.png")),
            (!DRIVE_ROOTED).then(|| PathBuf::from(r"/a\b.png"))
        );
        for rejected in [
            // **An escaped separator is refused** (R3-1). This row used to read the other
            // way, on the reasoning that `%2F` is a literal slash inside one name and that
            // such a name simply will not exist. The reasoning was about the filesystem and
            // the answer was already wrong before it reached one: Windows reads `/` as a
            // separator, so `D:\a/b.png` is the file `b.png` inside `D:\a` — a different
            // file from the one the URI named. The same escape in the OSC 7 decoder rebuilt
            // a share out of two `%5C`s. An escape that decodes to a separator moves a
            // boundary the URI did not have, so the URI names nothing.
            rooted_uri("a%2Fb.png"),
            // A remote share is not the local image peek's business.
            "file://host/share/a.png".to_owned(),
            "file://192.168.0.2/pics/a.png".to_owned(),
            // The same allowlist printed paths meet.
            rooted_uri("notes.txt"),
            rooted_uri("a.bmp"),
            // Not a file URI, or not a URI at all.
            "https://example.test/a.png".to_owned(),
            "file://".to_owned(),
            "file://host".to_owned(),
            // Malformed escapes and names no filesystem may hold.
            rooted_uri("a%zz.png"),
            rooted_uri("a%2.png"),
            rooted_uri("a%00.png"),
            rooted_uri("/a.png"),
        ] {
            assert_eq!(
                file_uri_to_local_image_path(&rejected),
                None,
                "{rejected:?}"
            );
        }
    }

    /// PIN (file:// peek admission, 2026-08-02): bare URI text in a line is found the way path
    /// text is, and reports the resolved path under the span of the URI that must be hovered.
    #[test]
    fn file_uri_candidates_are_found_in_prose_and_carry_the_resolved_path() {
        let text = format!(
            "see {}, and （{}）, not {} or x{}",
            rooted_uri("a/layout-preview.png"),
            rooted_uri("b.png"),
            rooted_uri("notes.txt"),
            rooted_uri("c.png")
        );
        let text = text.as_str();
        let candidates = detect_local_image_uri_candidates(text);
        assert_eq!(
            candidates
                .iter()
                .map(|candidate| (
                    candidate.path.as_str(),
                    &text[candidate.byte_start..candidate.byte_end]
                ))
                .collect::<Vec<_>>(),
            vec![
                (
                    rooted("a/layout-preview.png").as_str(),
                    rooted_uri("a/layout-preview.png").as_str()
                ),
                (rooted("b.png").as_str(), rooted_uri("b.png").as_str()),
            ]
        );
        // The two shapes never claim the same text: the path inside a URI is not a native path.
        assert!(detect_local_image_path_candidates(text).is_empty());
        assert_eq!(
            detect_peek_image_candidates(text, None).len(),
            2,
            "the peek reads one line once, through both shapes"
        );
    }

    /// PIN (relative path ruling, 2026-08-03 (a)): OSC 7 is read off the byte stream at the same
    /// prefilter seam OSC 133 and OSC 1337 are read at — reassembled across arbitrary chunk
    /// boundaries, under either terminator, with the surrounding bytes untouched.
    #[test]
    fn osc_7_reports_its_working_directory_uri_across_chunks_and_both_terminators() {
        let mut scanner = Osc1337Scanner::default();
        let mut actions = Vec::new();
        for chunk in [
            b"before\x1b]".as_slice(),
            b"7;file:///D:/a".as_slice(),
            b"/b\x07mid\x1b]7;file:///D:/c\x1b".as_slice(),
            b"\\after".as_slice(),
        ] {
            actions.extend(scanner.scan(chunk));
        }
        assert_eq!(
            actions,
            vec![
                InlineImageStreamAction::Bytes(b"before".to_vec()),
                InlineImageStreamAction::WorkingDirectory(b"file:///D:/a/b".to_vec()),
                InlineImageStreamAction::Bytes(b"mid".to_vec()),
                InlineImageStreamAction::WorkingDirectory(b"file:///D:/c".to_vec()),
                InlineImageStreamAction::Bytes(b"after".to_vec()),
            ]
        );

        // An empty report is the fact "no directory", and an oversized one is reported as the same
        // fact rather than as the prefix that happened to fit.
        let mut scanner = Osc1337Scanner::default();
        let oversized = format!("\x1b]7;file:///D:/{}\x07", "a".repeat(MAX_OSC_7_URI_BYTES));
        assert_eq!(
            scanner.scan(b"\x1b]7;\x07"),
            vec![InlineImageStreamAction::WorkingDirectory(Vec::new())]
        );
        assert_eq!(
            scanner.scan(oversized.as_bytes()),
            vec![InlineImageStreamAction::WorkingDirectory(Vec::new())]
        );

        // OSC 777 shares OSC 7's first byte and is a sequence of its own. Until §7.6 it was the
        // worked example of a prefix ruled out and emitted whole; now it is a notification, and
        // what this pins is that neither has taken the other's bytes — the `7;` above still
        // reports a directory and the `777;` here reports a message, in one scanner.
        let mut scanner = Osc1337Scanner::default();
        assert_eq!(
            scanner.scan(b"\x1b]777;notify;hi;there\x07x"),
            vec![
                InlineImageStreamAction::Notification(crate::session::TerminalNotification {
                    title: Some("hi".to_owned()),
                    body: "there".to_owned(),
                    source: crate::session::NotificationSource::Osc777,
                    command: None,
                }),
                InlineImageStreamAction::Bytes(b"x".to_vec()),
            ]
        );
    }

    /// PIN (relative path ruling, 2026-08-03 (a)): the working directory rides the very same URI
    /// decoder the image peek uses — percent decoding, authority rules, per-segment joining — with
    /// the image extension allowlist deliberately not wired into it, because a directory has no
    /// extension to allow.
    #[test]
    fn working_directory_uris_decode_without_the_image_extension_gate() {
        for (uri, expected) in [
            (
                rooted_uri("Developer/lunar-workshop"),
                rooted("Developer/lunar-workshop"),
            ),
            // A trailing slash is how a URI names a directory, not an empty final segment.
            (rooted_uri("Developer/"), rooted("Developer")),
            (rooted_uri(""), rooted("")),
            (rooted_uri("My%20Pictures"), rooted("My Pictures")),
            (rooted_uri("%E5%9B%BE%20%E7%89%87"), rooted("图 片")),
            (
                format!("file://localhost{}", rooted_uri_path("src")),
                rooted("src"),
            ),
            (format!("FILE://{}", rooted_uri_path("src")), rooted("src")),
        ] {
            assert_eq!(
                file_uri_to_local_path(&uri, &[]),
                Some(PathBuf::from(expected)),
                "{uri:?}"
            );
        }
        // This machine's own name is the third spelling of "this host"; any other authority is a
        // remote share and names no directory this terminal may resolve against.
        let on_this_machine = format!("file://MACHINE{}", rooted_uri_path("src"));
        assert_eq!(
            file_uri_to_local_path(&on_this_machine, &["machine".to_owned()]),
            Some(PathBuf::from(rooted("src")))
        );
        for rejected in [
            "file://server/share/src".to_owned(),
            on_this_machine.clone(),
            rooted_uri("/src"),
            String::new(),
            "not a uri".to_owned(),
        ] {
            assert_eq!(file_uri_to_local_path(&rejected, &[]), None, "{rejected:?}");
        }
        // Two of these used to be on that list and are answers now, not refusals.
        // `%zz` opens no escape, so the payload was never percent-encoded and the
        // `%` is a character of a directory's name — which is the only reading a
        // shell with no encoder leaves available (review row R3-9). `file:///` is
        // the root of a POSIX namespace, which is a place a shell really stands
        // in (review row R3-11).
        assert_eq!(
            file_uri_to_local_path(&rooted_uri("a%zz"), &[]),
            Some(PathBuf::from(rooted("a%zz")))
        );
        assert_eq!(
            file_uri_to_local_path("file:///", &[]),
            Some(PathBuf::from("/"))
        );
        // The image peek keeps its own stricter reading: no hostname authority, and a trailing
        // slash names a directory, which is never an image.
        assert_eq!(
            file_uri_to_local_image_path(&format!("file://MACHINE{}", rooted_uri_path("a.png"))),
            None
        );
        assert_eq!(file_uri_to_local_image_path(&rooted_uri("a.png/")), None);
    }

    /// A Windows shell may spell its directory the only way it can spell it.
    ///
    /// `cmd.exe`'s whole shell integration is the `PROMPT` variable, whose alphabet is a dozen
    /// `$`-substitutions and nothing else: `$P` expands to `D:\Developer`, and there is no
    /// operation in that language that could turn the separators into `/` or percent-encode the
    /// space in `C:\Program Files`. So the report arrives Win32-spelled, with raw spaces, and this
    /// decoder accepts it — a backslash is not a delimiter in a URI, so a Windows path survives
    /// `split('/')` as one segment, and `is_windows_drive_absolute` takes either separator.
    ///
    /// **Pinned because that acceptance is currently a consequence rather than a decision**, and
    /// the two are indistinguishable until someone tightens the parser. Rejecting a backslash, or
    /// requiring reserved characters to be encoded, are both reasonable-looking edits to a URI
    /// decoder; either one silently blanks the working directory of every Command Prompt pane, and
    /// nothing in this crate would notice, because from inside here it is one more malformed URI
    /// on the "forget rather than guess" path. The failure would surface as an empty `Recent` row
    /// and a pane head with no place in it, three layers away.
    ///
    /// The refusal underneath is the boundary of that leniency, and it is the only one in this
    /// family: leniency about *separators* buys nothing about *authority*, so a URI that names
    /// another host is still a remote share whichever way its slashes lean. Anything else that
    /// is not drive-rooted does not fail here at all — it leaves by the POSIX door
    /// (`Rooting::DriveOrPosixRoot`, pinned below), which is WSL's and is a different question.
    /// `cmd.exe` cannot reach that door in any case: `$P` is always drive-rooted, because `cmd`
    /// refuses to stand in a UNC directory at all.
    ///
    /// Windows only: a drive letter and a `\` are this spelling, and no shell elsewhere has
    /// either; the POSIX spelling is the next test's.
    #[cfg(windows)]
    #[test]
    fn a_working_directory_may_be_spelled_the_way_a_windows_shell_can_spell_it() {
        for (uri, expected) in [
            // `$e]7;file:///$P$e\` at `D:\Developer\lunar-workshop`, measured off a real
            // pseudoconsole rather than composed here.
            (
                r"file:///D:\Developer\lunar-workshop",
                r"D:\Developer\lunar-workshop",
            ),
            // …and in a directory whose name has a space, which `PROMPT` cannot encode.
            (r"file:///C:\Program Files", r"C:\Program Files"),
            // The drive root, where `$P` is `C:\` and the separator is the one that makes it a
            // root rather than a name.
            (r"file:///C:\", r"C:\"),
            // Mixed, because nothing forbids it and a path is a path.
            (
                r"file:///D:\Developer/lunar-workshop",
                r"D:\Developer\lunar-workshop",
            ),
        ] {
            assert_eq!(
                file_uri_to_local_path(uri, &[]),
                Some(PathBuf::from(expected)),
                "{uri:?}"
            );
        }
        assert_eq!(
            file_uri_to_local_path(r"file://server\share\src", &[]),
            None,
            "a backslash in the path does not make another host's share ours"
        );
        // And a Windows-spelled path is still not an image reference: that reading is
        // `Rooting::DriveOnly` and stricter on purpose, but it is stricter about *rooting*, not
        // about separators, so it takes this one too.
        assert_eq!(
            file_uri_to_local_image_path(r"file:///D:\Developer\shot.png"),
            Some(PathBuf::from(r"D:\Developer\shot.png"))
        );
    }

    /// A shell that is not a Windows process still has a directory, and OSC 7 is the only way it
    /// can say so — the WSL half of `docs/shell-integration.md`'s working-directory contract.
    ///
    /// Red before `Rooting::DriveOrPosixRoot`: every one of these decoded to a *relative* path
    /// (`mnt\d\src`), failed `is_local_absolute_path`, and came back `None`, so a WSL pane could
    /// report its folder on every prompt and still be a pane that has never said where it is.
    #[test]
    fn a_working_directory_may_be_posix_rooted_while_an_image_reference_may_not() {
        for (uri, expected) in [
            ("file:///home/alice/src", "/home/alice/src"),
            (
                "file:///mnt/d/Developer/lunar-workshop",
                "/mnt/d/Developer/lunar-workshop",
            ),
            // The trailing-slash and percent-decoding rules are the decoder's, not the drive's.
            ("file:///mnt/d/Developer/", "/mnt/d/Developer"),
            ("file:///mnt/d/My%20Pictures", "/mnt/d/My Pictures"),
            ("file:///%E5%9B%BE%20%E7%89%87", "/图 片"),
        ] {
            assert_eq!(
                file_uri_to_local_path(uri, &[]),
                Some(PathBuf::from(expected)),
                "{uri:?}"
            );
        }
        // Every other gate still stands in front of it. A POSIX root buys no authority, no interior
        // empty segment and no broken escape.
        for rejected in ["file://server/home/alice", "file:///home//alice"] {
            assert_eq!(file_uri_to_local_path(rejected, &[]), None, "{rejected:?}");
        }
        // `%zz` is not a broken escape any more, because a payload carrying one
        // was never percent-encoded: it is a directory with a `%` in its name,
        // which is what `cmd.exe` reports and cannot spell any other way (review
        // row R3-9).
        assert_eq!(
            file_uri_to_local_path("file:///home/%zz", &[]),
            Some(PathBuf::from("/home/%zz"))
        );
        // **On Windows the image peek does not widen with it.** A reference is something this
        // terminal opens, and there it opens through Windows; `/mnt/d/a.png` is a path only the
        // shell that printed it can resolve, so it is not a candidate however plausible it looks.
        // Everywhere else `/` is this machine's own root and the same URI is an ordinary picture.
        assert_eq!(
            file_uri_to_local_image_path("file:///mnt/d/a.png"),
            (!DRIVE_ROOTED).then(|| PathBuf::from("/mnt/d/a.png"))
        );
    }

    /// PIN (relative path ruling, 2026-08-03, as widened the same day): the relative scan reads
    /// anchored (`./`, `../`) **and** bare references that carry a separator, keeps the absolute
    /// scan's boundary rules exactly, and reports the text as printed — resolution is a separate
    /// act that needs a directory this scan does not have.
    #[test]
    fn relative_candidates_are_anchored_or_bare_with_a_separator_and_report_their_printed_text() {
        let text = r#"see ./a.png and ..\b\c.svg and "./my pic.webp" and dir/d.png"#;
        let candidates = detect_relative_image_path_candidates(text);
        // `..\b\c.svg` is a reference where `\` separates names (Windows) and one name elsewhere.
        let separated = ["./a.png", r"..\b\c.svg", "./my pic.webp", "dir/d.png"];
        assert_eq!(
            candidates
                .iter()
                .map(|candidate| candidate.path.as_str())
                .collect::<Vec<_>>(),
            separated
                .into_iter()
                .filter(|reference| DRIVE_ROOTED || !reference.contains('\\'))
                .collect::<Vec<_>>()
        );
        for candidate in candidates
            .iter()
            .filter(|candidate| candidate.path != "./my pic.webp")
        {
            assert_eq!(
                &text[candidate.byte_start..candidate.byte_end],
                candidate.path,
                "an unquoted span addresses its own text exactly"
            );
        }
        // The two shapes the user reproduced, verbatim — plus the shapes the widening admits as a
        // consequence, which the anchored-only scan used to refuse for want of an anchor. A
        // directory really can be named `v1..`, and a name no filesystem holds costs one `stat`.
        for repro in [
            "local-images/sunset.svg",
            ".tmp-a85-parent/docs/spikes/artifacts/03-visual/c-fraction.svg",
            "v1../a.png",
            ".../a.png",
        ] {
            assert_eq!(
                detect_relative_image_path_candidates(&format!("生成了 {repro} 见图"))
                    .into_iter()
                    .map(|candidate| candidate.path)
                    .collect::<Vec<_>>(),
                vec![repro.to_owned()],
                "{repro:?} is a reference like any other"
            );
        }
        for rejected in [
            // The extension allowlist is the same one every shape meets.
            "./notes.txt",
            "../a.bmp",
            "dir/notes.txt",
            // A dot that continues a token opens nothing, which is what keeps the `./` inside a
            // URI and the `\.\` inside a native path out of this scan.
            rooted_uri("./a.png").as_str(),
            rooted("a/./b.png").as_str(),
            // A quoted candidate must close its quote (the unquoted re-read that follows stops at
            // the space, exactly as it does for an unterminated quoted absolute path).
            r#""./unterminated image.png"#,
        ] {
            assert!(
                detect_relative_image_path_candidates(rejected).is_empty(),
                "unexpected relative candidate in {rejected:?}"
            );
        }
        // The boundary generalization of 2026-08-02 applies unchanged: CJK prose and full-width
        // brackets open and close a relative candidate just as they do an absolute one — and a
        // bare reference in CJK prose is read from the colon that introduces it, never from the
        // prose in front of it.
        assert_eq!(
            detect_relative_image_path_candidates("见图（./图片.png）")[0].path,
            "./图片.png"
        );
        assert_eq!(
            detect_relative_image_path_candidates("路径：图片/日落.png")
                .into_iter()
                .map(|candidate| candidate.path)
                .collect::<Vec<_>>(),
            vec!["图片/日落.png".to_owned()],
            "one candidate, opened after the full-width colon and not at 路"
        );
        // §7.30 ⑩ (user report 2026-09-03, on next29): the **half-width** colon a Chinese writer
        // types on an ASCII keyboard introduces the name every bit as much. A colon binds leftward
        // to what it made absolute or schemed, and a drive, a scheme and a host are all spelled in
        // ASCII — so a colon with another script in front of it made nothing and closes nothing.
        assert_eq!(
            detect_relative_image_path_candidates("路径:图片/日落.png")
                .into_iter()
                .map(|candidate| candidate.path)
                .collect::<Vec<_>>(),
            vec!["图片/日落.png".to_owned()],
            "the sentence's colon is not the port colon of `host:8080/img/x.png`"
        );
        // §7.30, and it costs this scan nothing because the allowlist is a **parameter** of it: a
        // half-width separator with a word of another script glued onto it is a seam, and the
        // shorter reading is the one whose name ends in an extension a picture may be found under.
        // The whole token ends in `png,这里是说明` and is refused, so one token still grows one
        // band.
        assert_eq!(
            detect_relative_image_path_candidates("图片/日落.png,这里是说明")
                .into_iter()
                .map(|candidate| candidate.path)
                .collect::<Vec<_>>(),
            vec!["图片/日落.png".to_owned()],
            "the seam cuts the sentence off the name, and nothing else is admitted"
        );
        // A quoted reference keeps its spaces; a quoted region that is prose is re-read from
        // inside, so a reference sitting in it is still found.
        assert_eq!(
            detect_relative_image_path_candidates(r#""dir/my pic.webp""#)[0].path,
            "dir/my pic.webp"
        );
        assert_eq!(
            detect_relative_image_path_candidates(r#""see dir/a.png here""#)[0].path,
            "dir/a.png"
        );
        // A quote opens its own candidate wherever it stands, including hard against the word in
        // front of it — the shape every option assignment prints.
        for quoted_after_a_word in [
            r#"--input="./my pic.png""#,
            r#"src="dir/my pic.png""#,
            r#"abc"dir/my pic.png""#,
        ] {
            assert_eq!(
                detect_relative_image_path_candidates(quoted_after_a_word)
                    .into_iter()
                    .map(|candidate| candidate.path)
                    .collect::<Vec<_>>(),
                vec![quoted_after_a_word.split('"').nth(1).unwrap().to_owned()],
                "{quoted_after_a_word:?}"
            );
        }
    }

    /// PIN (relative path widening, 2026-08-03): the separator is the whole boundary between a
    /// bare reference and prose, and the character classes alone — never a URL sniff — keep a bare
    /// candidate from opening inside somebody else's text.
    ///
    /// RED CHECK: drop the `candidate.contains(['/', '\\'])` clause from
    /// `is_relative_image_reference` and every single-segment case below turns red at once.
    #[test]
    fn bare_relative_candidates_need_a_separator_and_never_open_inside_a_url() {
        for rejected in [
            // One word with a dot in it is prose. This is the ruling's ambiguity boundary.
            "readme.png",
            "x.png",
            "see readme.png here",
            "见 readme.png 图",
            "\"readme.png\"",
            // A scheme's authority is not a place on this disk, and the `//` it leaves behind
            // opens with a separator.
            "https://a.b/x.png",
            "see https://example.test/img/x.png here",
            "http://a.b/x.png",
            "file:///D:/x.png",
            "file://localhost/D:/x.png",
            // The tail behind a port colon is a well-formed relative name and is refused all the
            // same: a colon binds leftward.
            "https://host:8080/img/x.png",
            // Rooted, not relative: joining it to a working directory would invent a place.
            "/usr/share/pixmaps/x.png",
            r"\\server\share\x.png",
            r"\tmp\x.png",
            // Drive-rooted text is the native scan's, quoted or not.
            r"D:\dir\x.png",
            "D:/dir/x.png",
            r#""D:\dir\x.png""#,
        ] {
            assert!(
                detect_relative_image_path_candidates(rejected).is_empty(),
                "unexpected relative candidate in {rejected:?}"
            );
        }
        // The refusals are boundary decisions, not judgements about the text around them: the same
        // line that carries a URL still yields the bare reference printed beside it.
        let text = "see https://a.b/x.png and local-images/sunset.svg";
        assert_eq!(
            detect_relative_image_path_candidates(text)
                .into_iter()
                .map(|candidate| candidate.path)
                .collect::<Vec<_>>(),
            vec!["local-images/sunset.svg".to_owned()]
        );
    }

    /// PIN (relative path widening, 2026-08-03): the widened scan is linear in the line it reads.
    ///
    /// A bare reference has no prefix to be recognized by, so unlike the absolute scan this one
    /// considers an opening at nearly every character of a line carrying no whitespace and no
    /// closing delimiter — `,` and `:` are neither path characters nor token terminators, so the
    /// whole line is one token that opens a candidate every few characters. Such a line reaches
    /// this scan whole: a wrapped logical line is joined before it is read.
    ///
    /// Two things keep it linear, and dropping either one leaves this test running for hours: the
    /// token end is found once per token rather than once per opening, and the bare opening test —
    /// which stops at the first non-path character, and every opening has one in front of it, so
    /// no two openings read the same stretch — is asked before the tests that read the whole
    /// candidate.
    #[test]
    fn a_long_line_without_terminators_is_scanned_in_time_proportional_to_its_length() {
        let started = std::time::Instant::now();
        for line in [
            "a:1,b:2,c:3,".repeat(20_000),
            "dir/a,dir/b,dir/c,".repeat(20_000),
            "a.png,b.png,c.png,".repeat(20_000),
        ] {
            assert!(detect_relative_image_path_candidates(&line).is_empty());
        }
        assert!(
            started.elapsed() < std::time::Duration::from_secs(2),
            "three long lines took {:?}",
            started.elapsed()
        );
    }

    /// PIN (relative path widening, 2026-08-03): no text is claimed twice. A line carrying all
    /// three shapes at once yields exactly one candidate per printed reference, and their spans do
    /// not overlap — the widened bare scan reaches across the native scan's paths and the URI
    /// scan's URIs without touching either.
    #[test]
    fn overlapping_scans_never_claim_the_same_text_twice() {
        let cwd = PathBuf::from(rooted("work"));
        let (absolute, uri) = (rooted("abs.png"), rooted_uri("uri.png"));
        let text = format!(
            "{absolute} {uri} local-images/sunset.svg ./a.png \
             https://a.b/x.png"
        );
        let text = text.as_str();
        let candidates = detect_peek_image_candidates(text, Some(&cwd));
        let (sunset, near) = (rooted("work/local-images/sunset.svg"), rooted("work/a.png"));
        let (uri_path, absolute_path) = (rooted("uri.png"), absolute.clone());
        assert_eq!(
            candidates
                .iter()
                .map(|candidate| (
                    &text[candidate.byte_start..candidate.byte_end],
                    candidate.path.as_str()
                ))
                .collect::<std::collections::BTreeSet<_>>(),
            [
                (absolute.as_str(), absolute_path.as_str()),
                (uri.as_str(), uri_path.as_str()),
                ("local-images/sunset.svg", sunset.as_str()),
                ("./a.png", near.as_str()),
            ]
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>()
        );
        assert_eq!(candidates.len(), 4, "one candidate per printed reference");
        let mut spans = candidates
            .iter()
            .map(|candidate| (candidate.byte_start, candidate.byte_end))
            .collect::<Vec<_>>();
        spans.sort_unstable();
        assert!(
            spans.windows(2).all(|pair| pair[0].1 <= pair[1].0),
            "no two candidates overlap: {spans:?}"
        );
    }

    /// PIN (relative path ruling, 2026-08-03): resolution is a lexical join — no filesystem call,
    /// `..` popping the component to its left — followed by the same admission gate every other
    /// shape meets. A climb past the drive root names nothing.
    #[test]
    fn relative_candidates_resolve_lexically_against_a_working_directory() {
        let cwd = PathBuf::from(rooted("a/b"));
        for (relative, expected) in [
            ("./x.png", rooted("a/b/x.png")),
            ("./sub/x.png", rooted("a/b/sub/x.png")),
            ("../y.svg", rooted("a/y.svg")),
            ("../../z.PNG", rooted("z.PNG")),
            ("../b/./x.png", rooted("a/b/x.png")),
        ] {
            assert_eq!(
                resolve_relative_image_path(&cwd, relative),
                Some(PathBuf::from(expected)),
                "{relative:?}"
            );
        }
        // `.\x.png` is anchored where `\` separates names (Windows); elsewhere it is one name, the
        // file `.\x.png` in the working directory itself.
        assert_eq!(
            resolve_relative_image_path(&cwd, r".\x.png"),
            Some(PathBuf::from(if DRIVE_ROOTED {
                rooted("a/b/x.png")
            } else {
                rooted(r"a/b/.\x.png")
            }))
        );
        assert_eq!(
            resolve_relative_image_path(Path::new(&rooted("")), "./x.png"),
            Some(PathBuf::from(rooted("x.png")))
        );
        for rejected in [
            // Above the drive root there is no path to name.
            "../../../x.png",
            // The extension allowlist, applied to the result exactly as to printed text.
            "./notes.txt",
        ] {
            assert_eq!(
                resolve_relative_image_path(&cwd, rejected),
                None,
                "{rejected:?}"
            );
        }
        // A directory that is not itself a drive-rooted local path is no authority at all.
        assert_eq!(
            resolve_relative_image_path(Path::new(r"\\server\share"), "./x.png"),
            None
        );
    }

    /// PIN (relative path ruling, 2026-08-03 (d), the honest-degradation pin): with no working
    /// directory, relative text yields no candidate through any union layer. The same text with a
    /// directory yields the resolved absolute path under the span of the relative text.
    #[test]
    fn relative_text_is_no_candidate_at_all_without_a_working_directory() {
        let text = format!(
            "see ./a.png and {} and {}",
            rooted("abs.png"),
            rooted_uri("uri.png")
        );
        let text = text.as_str();
        let without = detect_peek_image_candidates(text, None);
        assert_eq!(
            without
                .iter()
                .map(|candidate| candidate.path.as_str())
                .collect::<Vec<_>>(),
            vec![rooted("abs.png"), rooted("uri.png")],
            "no directory, no relative candidate — and every other shape is untouched"
        );
        assert!(
            detect_inline_image_candidates(text, None)
                .iter()
                .all(|candidate| candidate.path != "./a.png")
        );

        let cwd = PathBuf::from(rooted("work"));
        let with = detect_inline_image_candidates(text, Some(&cwd));
        assert_eq!(
            with.iter()
                .map(|candidate| candidate.path.as_str())
                .collect::<Vec<_>>(),
            vec![rooted("abs.png"), rooted("work/a.png")],
            "inline admission reads the native path and the resolved relative one"
        );
        let relative = with
            .iter()
            .find(|candidate| candidate.path == rooted("work/a.png"))
            .unwrap();
        assert_eq!(
            &text[relative.byte_start..relative.byte_end],
            "./a.png",
            "the span covers the printed reference, the path is where it resolves"
        );
        assert_eq!(
            detect_peek_image_candidates(text, Some(&cwd)).len(),
            3,
            "the peek reads the line once through all three shapes"
        );
    }

    /// RED (CC-7) — **an SVG payload is rasterized by the codec the host installed, on both
    /// roads a picture arrives by**, at the size and in the pixels that codec answers; and bytes
    /// the codec does not take for a document are an unsupported format.
    ///
    /// This crate's unit tests install `test_svg_rasterizer` in the reader (`host::svg_rasterizer`),
    /// which parses nothing: a 3x2 raster of `TEST_SVG_PIXEL` can only have come from it.
    ///
    /// MUTATION ①: drop the reader's `#[cfg(test)]` install — red: the decode panics with "the SVG
    /// rasterizer read before the host installed it". MUTATION ②: map the codec's `Parse` to
    /// `InvalidDimensions` in `decode_svg_bytes` — the last assertion goes red.
    #[test]
    fn an_svg_payload_decodes_through_the_installed_codec() {
        let directory = bt_testpath::temp_path("betterterminal-inline-svg");
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("probe-\u{e9}t\u{e9}.svg");
        std::fs::write(&path, crate::TEST_SVG_DOCUMENT).unwrap();

        let mut decoder = InlineImageDecoder::default();
        let from_file = decoder
            .decode(InlineImageTask {
                occurrence_id: 71,
                source: InlineImageSource::LocalPath(path.clone()),
            })
            .unwrap();
        let printed = decode_inline_image(InlineImageTask {
            occurrence_id: 72,
            source: InlineImageSource::Osc1337(
                STANDARD.encode(crate::TEST_SVG_DOCUMENT).into_bytes(),
            ),
        })
        .unwrap();
        for decoded in [&from_file, &printed] {
            assert_eq!((decoded.width_px, decoded.height_px), (3, 2));
            assert!(!decoded.animated);
            assert!(
                decoded
                    .rgba
                    .chunks_exact(4)
                    .all(|pixel| pixel == crate::TEST_SVG_PIXEL),
                "the installed codec's pixels, straight alpha as it answered them"
            );
            assert!(decoded.key.starts_with("image:"));
        }
        assert_eq!(from_file.key, printed.key, "one document, one content key");

        let not_a_document = decode_inline_image(InlineImageTask {
            occurrence_id: 73,
            source: InlineImageSource::Osc1337(
                STANDARD
                    .encode("<svg>\u{3b1}\u{e9} not the codec's document</svg>")
                    .into_bytes(),
            ),
        });
        assert_eq!(
            not_a_document,
            Err(InlineImageDecodeError::UnsupportedFormat)
        );

        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&directory).unwrap();
    }

    /// A PNG of a stated size, written by the same crate that reads it back.
    fn png_of(width: u32, height: u32, colour: [u8; 4]) -> Vec<u8> {
        let picture = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            width,
            height,
            image::Rgba(colour),
        ));
        let mut bytes = Cursor::new(Vec::new());
        picture
            .write_to(&mut bytes, ImageFormat::Png)
            .expect("a PNG this crate wrote");
        bytes.into_inner()
    }

    /// RED — **a picture replaced under its own name is a different picture**
    /// (user report 2026-08-31, `dist\folio-*.exe`).
    ///
    /// The reported gesture, exactly: a 1037×735 PNG open in a preview pane,
    /// and a `mv` in another shell putting a 1242×1656 one at the same path.
    /// `mv` over an existing file is `MoveFileEx` with `REPLACE_EXISTING` — a
    /// **rename**, not a write — so the bytes at that path are a wholly
    /// different file with the same name, and this memo, keyed by the name
    /// alone, went on serving the old pixels for the rest of the session.
    /// Closing the pane and opening the very same file again showed the old
    /// picture, which is the sentence that names the cause: nothing here was
    /// ever going to look at the disk again.
    ///
    /// The memo is still a memo — the second decode of an untouched file is the
    /// same allocation, and that is what `Arc::ptr_eq` says — but its key is now
    /// the name **and** what the file at it looked like.
    ///
    /// MUTATIONS: drop the `cached.stamp == stamp` guard and the replaced
    /// picture keeps the old size — the report, reproduced. Take the stamp
    /// *after* the read instead of before and this stays green while the race
    /// it papers over gets worse. Delete the memo altogether and the
    /// `Arc::ptr_eq` line goes red: a screenful of one picture would be a
    /// screenful of reads.
    #[test]
    fn local_decoder_reads_once_but_never_serves_a_file_that_has_been_replaced() {
        let directory = bt_testpath::temp_path("betterterminal-inline-path");
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("card-3.png");
        std::fs::write(&path, png_of(4, 2, [255, 0, 0, 255])).unwrap();

        let mut decoder = InlineImageDecoder::default();
        let ask = |decoder: &mut InlineImageDecoder, occurrence| {
            decoder.decode(InlineImageTask {
                occurrence_id: occurrence,
                source: InlineImageSource::LocalPath(path.clone()),
            })
        };
        let first = ask(&mut decoder, 31).unwrap();
        assert_eq!((first.width_px, first.height_px), (4, 2));

        // The same file again, untouched: one read, one artifact, one identity.
        let second = ask(&mut decoder, 32).unwrap();
        assert_eq!(first.key, second.key);
        assert!(
            Arc::ptr_eq(&first.rgba, &second.rgba),
            "a second occurrence of an unchanged file is the memo, not a read"
        );
        assert_eq!(second.occurrence_id, 32);

        // And now the report: a *rename* puts a different file at that name.
        let replacement = directory.join("card-3.new.png");
        std::fs::write(&replacement, png_of(6, 5, [0, 0, 255, 255])).unwrap();
        std::fs::rename(&replacement, &path).unwrap();
        let after = ask(&mut decoder, 33).unwrap();
        assert_eq!(
            (after.width_px, after.height_px),
            (6, 5),
            "the name is the same file to a filesystem and a different picture to a reader"
        );
        assert_ne!(
            first.key, after.key,
            "and the content identity moved with the bytes, so nothing downstream \
             can serve the old raster for the new file"
        );
        assert_eq!(&after.rgba[..4], &[0, 0, 255, 255]);

        // A file that goes away is not remembered as though it were still there,
        // and one that comes back is read again.
        std::fs::remove_file(&path).unwrap();
        assert!(
            ask(&mut decoder, 34).is_err(),
            "a memo does not outlive the file it is a memo of"
        );
        std::fs::write(&path, png_of(3, 7, [0, 255, 0, 255])).unwrap();
        let returned = ask(&mut decoder, 35).unwrap();
        assert_eq!((returned.width_px, returned.height_px), (3, 7));

        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&directory).unwrap();
    }

    #[test]
    fn local_decoder_quietly_rejects_non_images_and_files_over_its_length_cap() {
        let directory = a_scratch_directory("inline-path-reject");
        let fake = directory.join("not-an-image.png");
        std::fs::write(&fake, b"plain terminal text").unwrap();
        let oversized = directory.join("oversized.webp");
        let file = std::fs::File::create(&oversized).unwrap();
        // **The picture lane's cap and no longer the terminal's** (owner's
        // ruling 2026-09-12): `MAX_INLINE_IMAGE_BYTES` is what an `OSC 1337`
        // payload may weigh, and this is a file somebody opened.
        file.set_len(MAX_LOCAL_IMAGE_FILE_BYTES + 1).unwrap();

        let mut decoder = InlineImageDecoder::default();
        assert_eq!(
            decoder.decode(InlineImageTask {
                occurrence_id: 41,
                source: InlineImageSource::LocalPath(fake.clone()),
            }),
            Err(InlineImageDecodeError::UnsupportedFormat)
        );
        assert_eq!(
            decoder.decode(InlineImageTask {
                occurrence_id: 42,
                source: InlineImageSource::LocalPath(oversized.clone()),
            }),
            Err(InlineImageDecodeError::FileTooLarge {
                bytes: MAX_LOCAL_IMAGE_FILE_BYTES + 1,
                limit: MAX_LOCAL_IMAGE_FILE_BYTES,
            })
        );

        std::fs::remove_file(fake).unwrap();
        std::fs::remove_file(oversized).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }

    /// A directory of this test module's own, named so that two of these
    /// running at once cannot meet in it.
    fn a_scratch_directory(what: &str) -> PathBuf {
        let directory = bt_testpath::temp_path(&format!("betterterminal-{what}"));
        std::fs::create_dir(&directory).unwrap();
        directory
    }

    /// A PNG of a stated size whose bytes **do not compress**, so that the file
    /// on disk is about as long as the pixels in it.
    ///
    /// A flat colour is the wrong fixture for every question about a picture's
    /// *length*: `png_of(2000, 2000, …)` is nine kilobytes. The noise is a plain
    /// xorshift rather than a crate, because the only property asked of it is
    /// that deflate cannot find a pattern in it, and a test that generated a
    /// different picture on every run would be a test whose file length is a
    /// different number on every run.
    fn incompressible_png_of(width: u32, height: u32) -> Vec<u8> {
        let mut state = 0x2545_f491_4f6c_dd1d_u64;
        let mut pixels = Vec::with_capacity(width as usize * height as usize * 3);
        for _ in 0..width as usize * height as usize * 3 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            pixels.push((state >> 24) as u8);
        }
        let picture = image::DynamicImage::ImageRgb8(
            image::RgbImage::from_raw(width, height, pixels).expect("the buffer is the right size"),
        );
        let mut bytes = Cursor::new(Vec::new());
        picture
            .write_to(&mut bytes, ImageFormat::Png)
            .expect("a PNG this crate wrote");
        bytes.into_inner()
    }

    /// The first chunks of a PNG, **declaring** a size without carrying it.
    ///
    /// The fixture for a picture past the transient bound, and the only one
    /// there can be: 192 megapixels of real pixels is 768 MiB of memory to write
    /// the file and as much again to read it, which is not a test, it is an
    /// outage. A decoder answers "how many pixels does this file claim" out of
    /// `IHDR` and nothing else, which is exactly the question the refusal under
    /// test asks — so the fixture is `IHDR`, an `IDAT` header the reader stops
    /// at, and `IEND`.
    fn png_header_declaring(width: u32, height: u32) -> Vec<u8> {
        fn crc32(bytes: &[u8]) -> u32 {
            let mut crc = 0xffff_ffff_u32;
            for byte in bytes {
                crc ^= u32::from(*byte);
                for _ in 0..8 {
                    crc = if crc & 1 == 1 {
                        (crc >> 1) ^ 0xedb8_8320
                    } else {
                        crc >> 1
                    };
                }
            }
            !crc
        }
        fn chunk(bytes: &mut Vec<u8>, kind: &[u8; 4], body: &[u8]) {
            bytes.extend_from_slice(&(body.len() as u32).to_be_bytes());
            let start = bytes.len();
            bytes.extend_from_slice(kind);
            bytes.extend_from_slice(body);
            let crc = crc32(&bytes[start..]);
            bytes.extend_from_slice(&crc.to_be_bytes());
        }
        let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        let mut header = Vec::new();
        header.extend_from_slice(&width.to_be_bytes());
        header.extend_from_slice(&height.to_be_bytes());
        // Eight bits a channel, truecolour, no interlace — the ordinary PNG.
        header.extend_from_slice(&[8, 2, 0, 0, 0]);
        chunk(&mut bytes, b"IHDR", &header);
        chunk(&mut bytes, b"IDAT", &[0x78, 0x9c, 0x01]);
        chunk(&mut bytes, b"IEND", &[]);
        bytes
    }

    /// RED — **a picture file of an ordinary modern size opens** (owner's ruling
    /// 2026-09-12).
    ///
    /// A phone photograph or a 4K screenshot is five to fifteen megabytes, and
    /// the local-file lane read behind `MAX_INLINE_IMAGE_BYTES` — the eight
    /// megabytes an `OSC 1337` payload gets, because a picture pasted into a
    /// scrollback arrives unasked and may arrive a hundred times in a screenful.
    /// A file in the files column is none of those things, and the pane said
    /// "Preview failed: inline image exceeds its decode limit" about a file
    /// nothing was wrong with.
    ///
    /// RED GATE: put `MAX_INLINE_IMAGE_BYTES` back on the file read and this
    /// fails at the decode, `TooLarge` where a picture should be.
    #[test]
    fn a_local_picture_over_eight_megabytes_opens() {
        let directory = a_scratch_directory("inline-big-picture");
        let path = directory.join("screenshot.png");
        let bytes = incompressible_png_of(2000, 2000);
        assert!(
            bytes.len() > MAX_INLINE_IMAGE_BYTES,
            "the fixture must be past the terminal's allowance to mean anything: {}",
            bytes.len()
        );
        assert!(
            (bytes.len() as u64) < MAX_LOCAL_IMAGE_FILE_BYTES,
            "and inside the picture lane's: {}",
            bytes.len()
        );
        std::fs::write(&path, &bytes).unwrap();

        let decoded = InlineImageDecoder::default()
            .decode(InlineImageTask {
                occurrence_id: 1,
                source: InlineImageSource::LocalPath(path.clone()),
            })
            .expect("a twelve megabyte screenshot is a picture, not a mistake");
        assert_eq!((decoded.width_px, decoded.height_px), (2000, 2000));
        assert_eq!(
            decoded.native_size, None,
            "sixteen megabytes of pixels is inside the budget, so nothing was reduced"
        );

        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&directory).unwrap();
    }

    /// RED — **and one past the picture lane's own length says so honestly**
    /// (owner's ruling 2026-09-12).
    ///
    /// The refusal carries both numbers for [`BackgroundImageError::TooLarge`]'s
    /// reason: a sentence that says only "too large" leaves the reader with no
    /// way to tell a 70 MB file from a 700 MB one. And it is a variant of its
    /// own, so that the window can say it in either language without parsing a
    /// string — see `bt_app::i18n::picture_refused`.
    ///
    /// RED GATE: answer this with `TooLarge` again and both the variant and the
    /// sentence go red; the sentence is the half that matters, because "inline
    /// image exceeds its decode limit" names a mechanism this reader has never
    /// met.
    #[test]
    fn a_local_picture_over_sixty_four_megabytes_is_refused_by_length_with_the_honest_sentence() {
        let directory = a_scratch_directory("inline-huge-file");
        let path = directory.join("scan.png");
        let file = std::fs::File::create(&path).unwrap();
        let length = MAX_LOCAL_IMAGE_FILE_BYTES + 1;
        file.set_len(length).unwrap();
        drop(file);

        let refusal = InlineImageDecoder::default()
            .decode(InlineImageTask {
                occurrence_id: 2,
                source: InlineImageSource::LocalPath(path.clone()),
            })
            .expect_err("past the length cap");
        assert_eq!(
            refusal,
            InlineImageDecodeError::FileTooLarge {
                bytes: length,
                limit: MAX_LOCAL_IMAGE_FILE_BYTES,
            }
        );
        assert_eq!(
            refusal.to_string(),
            "picture file is 64 MB and this window opens up to 64 MB",
            "the sentence names what was asked of the file and never an inline image"
        );

        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&directory).unwrap();
    }

    /// RED — **the terminal's own cap did not move** (owner's ruling
    /// 2026-09-12).
    ///
    /// The ruling raised the allowance for a *file somebody opened* and said in
    /// the same breath why the stream's stays: an `OSC 1337` payload is bytes
    /// arriving from the far end of a pipe, unasked, as many times as the
    /// program on the other end likes. The base64 bound follows that one and not
    /// the new one.
    ///
    /// RED GATE: point `decode_osc_payload` at `MAX_LOCAL_IMAGE_FILE_BYTES` and
    /// this goes red — an eight-megabyte-and-one payload is admitted instead of
    /// being refused.
    #[test]
    fn an_inline_osc_1337_picture_still_stops_at_eight_megabytes() {
        assert_eq!(
            MAX_INLINE_IMAGE_BYTES as u64,
            8 * 1024 * 1024,
            "the number the terminal stream is held to"
        );
        assert_eq!(
            MAX_INLINE_IMAGE_BASE64_BYTES,
            MAX_INLINE_IMAGE_BYTES.div_ceil(3) * 4,
            "and the encoded bound follows it, not the picture lane's"
        );
        let encoded = STANDARD.encode(vec![0_u8; MAX_INLINE_IMAGE_BYTES + 1]);
        assert_eq!(
            decode_inline_image(InlineImageTask {
                occurrence_id: 3,
                source: InlineImageSource::Osc1337(encoded.into_bytes()),
            }),
            Err(InlineImageDecodeError::TooLarge)
        );
    }

    /// RED — **a picture with more pixels than this program holds is shown
    /// reduced, and what the file holds is recorded beside it** (owner's ruling
    /// 2026-09-12).
    ///
    /// `MAX_INLINE_IMAGE_RGBA_BYTES` is the right ceiling on what is *held* — a
    /// decode is a texture, a memo entry and a share of a window's peek cache —
    /// and it was the wrong answer to a picture over it. A viewer does not need
    /// the native pixels of a 24 megapixel photograph; it needs the picture.
    ///
    /// The assertions are the three halves of the ruling: the pixels fit the
    /// budget, the shape is the file's own, and the file's own size is recorded
    /// beside them so the pane's foot can say both — `bt_app`'s test of the same
    /// name is where that sentence is pinned.
    ///
    /// RED GATE: send the file lane back through `decode_image_bytes` and the
    /// decode is `Err(TooManyPixels)` where a picture should be.
    #[test]
    fn a_picture_over_the_pixel_budget_is_reduced_to_fit_it_and_says_so() {
        let directory = a_scratch_directory("inline-reduced");
        let path = directory.join("photo.png");
        // 24 megapixels: 96 MiB of RGBA against a 64 MiB budget. Flat colour,
        // because this test is about the pixel count and not the file length.
        std::fs::write(&path, png_of(6000, 4000, [10, 20, 30, 255])).unwrap();

        let decoded = InlineImageDecoder::default()
            .decode(InlineImageTask {
                occurrence_id: 4,
                source: InlineImageSource::LocalPath(path.clone()),
            })
            .expect("a 24 megapixel photograph is a picture, not a refusal");
        let held = u64::from(decoded.width_px) * u64::from(decoded.height_px) * 4;
        assert!(
            held <= MAX_INLINE_IMAGE_RGBA_BYTES,
            "the picture that is held fits the budget: {held}"
        );
        assert_eq!(
            decoded.rgba.len() as u64,
            held,
            "and the pixels are the ones it says it has"
        );
        // The largest box under the budget with 6000:4000 kept — one scale for
        // both axes, floored.
        assert_eq!(
            (decoded.width_px, decoded.height_px),
            size_within_rgba_budget((6000, 4000), MAX_INLINE_IMAGE_RGBA_BYTES).unwrap()
        );
        assert_eq!(
            decoded.native_size,
            Some((6000, 4000)),
            "and what the file holds is recorded beside what this window does"
        );
        assert_eq!(
            &decoded.rgba[..4],
            &[10, 20, 30, 255],
            "a flat picture resampled is the same flat picture"
        );

        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&directory).unwrap();
    }

    /// RED — **the transient decode has a bound of its own, and past it the
    /// sentence is about pixels** (owner's ruling 2026-09-12).
    ///
    /// Reducing a picture means decoding it whole first, so the moment that has
    /// to be bounded is that one — `MAX_BACKGROUND_IMAGE_RGBA_BYTES`, already
    /// the allowance the background lane trusts on a worker for exactly this
    /// shape of transient. Above it there is nothing to reduce *from*, and the
    /// refusal says the thing that is true of the file rather than naming an
    /// inline image nobody sent.
    ///
    /// RED GATE: drop the header gate and this comes back `Decode(..)` carrying
    /// the `image` crate's own words about a memory limit.
    #[test]
    fn a_picture_over_the_transient_bound_is_refused_as_too_many_pixels() {
        let directory = a_scratch_directory("inline-too-many-pixels");
        let path = directory.join("enormous.png");
        // 16384 × 16384 is 268 megapixels — 1 GiB of RGBA, past the 768 MiB a
        // transient decode is allowed.
        std::fs::write(&path, png_header_declaring(16384, 16384)).unwrap();

        let refusal = InlineImageDecoder::default()
            .decode(InlineImageTask {
                occurrence_id: 5,
                source: InlineImageSource::LocalPath(path.clone()),
            })
            .expect_err("past the transient bound");
        assert_eq!(refusal, InlineImageDecodeError::TooManyPixels);
        assert_eq!(
            refusal.to_string(),
            "picture has more pixels than this build will decode"
        );

        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&directory).unwrap();
    }

    /// The budget arithmetic on its own: the aspect ratio kept, the answer
    /// always inside the budget, and never a pass that produces the bytes it
    /// started from.
    #[test]
    fn the_reduced_size_is_the_largest_one_that_fits() {
        const BUDGET: u64 = 64 * 1024 * 1024;
        assert_eq!(
            size_within_rgba_budget((4000, 3000), BUDGET),
            None,
            "a picture already inside the budget is not resampled into itself"
        );
        // **A picture one pixel tall is the one shape whose proportions cannot
        // survive**: 4 294 967 295 × 1 scaled to fit is a row of pixels and a
        // fraction of a row, and there is no such thing. The floors put a pixel
        // back on the short axis and the long one is cut to the budget against
        // it, so the answer is inside the bound and has a picture in it — which
        // is the whole of what can be promised here.
        let (width, height) = size_within_rgba_budget((u32::MAX, 1), BUDGET).unwrap();
        assert_eq!((width, height), ((BUDGET / 4) as u32, 1));
        for size in [
            (6000_u32, 4000_u32),
            (12000, 2000),
            (2000, 12000),
            (9000, 9000),
        ] {
            let (width, height) =
                size_within_rgba_budget(size, BUDGET).expect("this one is over the budget");
            assert!(
                u64::from(width) * u64::from(height) * 4 <= BUDGET,
                "{size:?} came back {width}x{height}, which is still over"
            );
            let before = f64::from(size.0) / f64::from(size.1);
            let after = f64::from(width) / f64::from(height);
            assert!(
                (after / before - 1.0).abs() < 0.01,
                "{size:?} came back {width}x{height}, which is a different shape"
            );
        }
    }

    /// RED — **the decoder's memo has a ceiling** (review row R1-8, adversarial
    /// review 2026-09-08).
    ///
    /// RED EVIDENCE (2026-09-08), before the budget:
    ///
    /// ```text
    /// the memo is bounded: it is holding 167777280 bytes
    /// ```
    ///
    /// `local_path_cache` was a `HashMap` with one door in and none out, and the
    /// comment above it said so — the invalidation it grew in August answers
    /// whether an entry is *stale*, never whether there are too many of them. A
    /// pane printing the screenshots in a folder, one `ls` at a time, filed every
    /// one of them and kept it for the life of the process.
    ///
    /// Forty pictures of four megabytes each is a hundred and sixty megabytes of
    /// decoded pixels through a memo allowed a hundred and twenty-eight, and the
    /// picture asked for last is the one still in it.
    ///
    /// MUTATION: give the cache no budget and the first assertion goes red with
    /// everything ever decoded still held.
    #[test]
    fn the_local_decode_memo_is_bounded_and_keeps_what_was_asked_for_last() {
        let directory = bt_testpath::temp_path("betterterminal-inline-memo");
        std::fs::create_dir(&directory).unwrap();
        // One megapixel each, so four megabytes of RGBA a picture; forty of them
        // is well past the memo's own ceiling.
        let mut decoder = InlineImageDecoder::default();
        let mut paths = Vec::new();
        for index in 0..40_u8 {
            let path = directory.join(format!("shot-{index}.png"));
            std::fs::write(&path, png_of(1024, 1024, [index, 20, 30, 255])).unwrap();
            decoder
                .decode(InlineImageTask {
                    occurrence_id: u64::from(index),
                    source: InlineImageSource::LocalPath(path.clone()),
                })
                .expect("a PNG this crate wrote decodes");
            paths.push(path);
        }
        assert!(
            decoder.bytes_held() <= MAX_LOCAL_IMAGE_MEMO_BYTES,
            "the memo is bounded: it is holding {} bytes",
            decoder.bytes_held(),
        );
        assert!(
            decoder.local_path_cache.len() < 40,
            "and it let go of the oldest to get there: {} entries",
            decoder.local_path_cache.len(),
        );
        assert!(
            decoder
                .local_path_cache
                .contains_key(&normalized_local_path_key(&paths[39])),
            "the picture asked for last is the one it kept",
        );

        for path in paths {
            std::fs::remove_file(path).unwrap();
        }
        std::fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn osc_1337_file_reassembles_across_chunks_and_preserves_surrounding_bytes() {
        let mut scanner = Osc1337Scanner::default();
        let mut actions = Vec::new();
        for chunk in [
            b"before\x1b]13".as_slice(),
            b"37;File=name=eA==;in".as_slice(),
            b"line=1:YWJj".as_slice(),
            b"ZA==\x1b\\after".as_slice(),
        ] {
            actions.extend(scanner.scan(chunk));
        }
        assert_eq!(
            actions,
            vec![
                InlineImageStreamAction::Bytes(b"before".to_vec()),
                InlineImageStreamAction::Image(b"YWJjZA==".to_vec()),
                InlineImageStreamAction::Bytes(b"after".to_vec()),
            ]
        );
    }

    #[test]
    fn osc_133_markers_reassemble_across_chunks_and_accept_standard_parameters() {
        let mut scanner = Osc1337Scanner::default();
        let mut actions = Vec::new();
        for chunk in [
            b"before\x1b]13".as_slice(),
            b"3;A\x07\x1b]133;B\x1b".as_slice(),
            b"\\command\x1b]133;C\x07output\x1b]133;D;17\x1b\\after".as_slice(),
        ] {
            actions.extend(scanner.scan(chunk));
        }
        assert_eq!(
            actions,
            vec![
                InlineImageStreamAction::Bytes(b"before".to_vec()),
                InlineImageStreamAction::ShellIntegration(ShellIntegrationMarker::PromptStart),
                InlineImageStreamAction::ShellIntegration(ShellIntegrationMarker::CommandStart),
                InlineImageStreamAction::Bytes(b"command".to_vec()),
                InlineImageStreamAction::ShellIntegration(
                    ShellIntegrationMarker::CommandExecuted { number: None }
                ),
                InlineImageStreamAction::Bytes(b"output".to_vec()),
                InlineImageStreamAction::ShellIntegration(
                    ShellIntegrationMarker::CommandFinished {
                        exit_code: Some(17),
                    },
                ),
                InlineImageStreamAction::Bytes(b"after".to_vec()),
            ]
        );
    }

    #[test]
    fn malformed_and_nested_osc_133_recover_without_manufacturing_markers() {
        let mut scanner = Osc1337Scanner::default();
        assert_eq!(
            scanner.scan(b"x\x1b]133;Bbogus\x07y\x1b]133;B\x1b]133;C\x07z"),
            vec![
                InlineImageStreamAction::Bytes(b"x".to_vec()),
                InlineImageStreamAction::Bytes(b"y".to_vec()),
                InlineImageStreamAction::ShellIntegration(
                    ShellIntegrationMarker::CommandExecuted { number: None }
                ),
                InlineImageStreamAction::Bytes(b"z".to_vec()),
            ]
        );
    }

    /// RED (C1; the session-identity note's §2.6) — **a `C` carries the number Folio's shell
    /// integration gave its command**, in its `folio=` option among any others, and only a
    /// number its scripts write: one option, plain decimal digits, from 1. Anything else is a
    /// `C` with no number, which still opens the command's region.
    ///
    /// MUTATION: `folio_command_number` answering `None` always — the first case goes red.
    #[test]
    fn a_command_marks_folio_option_names_its_number() {
        let number = |stream: &[u8]| {
            Osc1337Scanner::default()
                .scan(stream)
                .into_iter()
                .find_map(|action| match action {
                    InlineImageStreamAction::ShellIntegration(
                        ShellIntegrationMarker::CommandExecuted { number },
                    ) => Some(number),
                    _ => None,
                })
                .expect("the C is a command mark whatever its options say")
        };
        assert_eq!(number(b"\x1b]133;C;folio=7\x07"), Some(7));
        assert_eq!(number(b"\x1b]133;C;cmdline=ls;folio=12\x1b\\"), Some(12));
        assert_eq!(
            number(b"\x1b]133;C;folio=18446744073709551615\x07"),
            Some(u64::MAX)
        );
        for refused in [
            b"\x1b]133;C\x07".as_slice(),
            b"\x1b]133;C;folio=\x07",
            b"\x1b]133;C;folio=0\x07",
            b"\x1b]133;C;folio=+3\x07",
            b"\x1b]133;C;folio= 3\x07",
            b"\x1b]133;C;folio=3x\x07",
            b"\x1b]133;C;folio=18446744073709551616\x07",
            b"\x1b]133;C;folio=3;folio=4\x07",
        ] {
            assert_eq!(
                number(refused),
                None,
                "{}",
                String::from_utf8_lossy(refused)
            );
        }
    }

    #[test]
    fn osc_133_decisions_are_invariant_at_every_chunk_boundary() {
        let stream = b"pre\x1b]7;file:///D:/w\x07\x1b]133;A\x07\x1b]133;B\x1b\\cmd\x1b]133;C\x07out\x1b]133;D;0\x1b\\post";
        type Normalized = (Vec<u8>, Vec<ShellIntegrationMarker>, Vec<Vec<u8>>);
        fn normalized(chunks: &[&[u8]]) -> Normalized {
            let mut scanner = Osc1337Scanner::default();
            let mut bytes = Vec::new();
            let mut markers = Vec::new();
            let mut directories = Vec::new();
            for chunk in chunks {
                for action in scanner.scan(chunk) {
                    match action {
                        InlineImageStreamAction::Bytes(part) => bytes.extend(part),
                        InlineImageStreamAction::ShellIntegration(marker) => markers.push(marker),
                        InlineImageStreamAction::WorkingDirectory(uri) => directories.push(uri),
                        InlineImageStreamAction::Image(_)
                        | InlineImageStreamAction::Progress(_)
                        | InlineImageStreamAction::Notification(_)
                        | InlineImageStreamAction::AttentionRequest(_)
                        | InlineImageStreamAction::ForeignLineEditor(_)
                        | InlineImageStreamAction::TooLarge => {
                            panic!("fixture contains no image")
                        }
                    }
                }
            }
            (bytes, markers, directories)
        }
        let whole = normalized(&[stream]);
        for split in 0..=stream.len() {
            assert_eq!(
                normalized(&[&stream[..split], &stream[split..]]),
                whole,
                "split at byte {split}"
            );
        }
        let bytewise = stream.iter().map(std::slice::from_ref).collect::<Vec<_>>();
        assert_eq!(normalized(&bytewise), whole);
    }

    /// PIN — **`1337;` is a shared prefix, and the split is made at the first `=`.**
    ///
    /// `File=` and `RequestAttention=` are two unrelated payloads iTerm2 hung on one number, and
    /// until this they went down one path: everything after `1337;` was read as a file header. So
    /// the red gate is the second line of this test — before the split, `RequestAttention=yes` was
    /// a header that never began `File=`, and it finished as silence.
    ///
    /// The first line is the other half and it is the regression this change had to not cause: the
    /// image path is byte-for-byte what it was, including the `name=`/`inline=` arguments that come
    /// *after* the key.
    #[test]
    fn osc_1337_splits_file_from_request_attention_at_the_first_equals() {
        let mut scanner = Osc1337Scanner::default();
        assert_eq!(
            scanner.scan(b"\x1b]1337;File=name=YQ==;inline=1:QUJD\x07"),
            vec![InlineImageStreamAction::Image(b"QUJD".to_vec())],
            "the file arm is untouched, arguments after the key included"
        );
        assert_eq!(
            scanner.scan(b"before\x1b]1337;RequestAttention=yes\x07after"),
            vec![
                InlineImageStreamAction::Bytes(b"before".to_vec()),
                InlineImageStreamAction::AttentionRequest(crate::session::AttentionRequest::Yes),
                InlineImageStreamAction::Bytes(b"after".to_vec()),
            ],
            "the request is a fact of its own and takes no surrounding byte with it"
        );
    }

    /// PIN — **the three values this terminal implements, and the two it deliberately does not.**
    ///
    /// `fireworks` is iTerm2's fourth value and this terminal has no such animation; an unknown
    /// value is a value from a dialect nobody here speaks. Both are dropped *whole* — no action, no
    /// bytes on the grid — because the alternative to dropping is inventing: a `fireworks` read as
    /// "some kind of attention" would enter the ledger as a request the program never made, and an
    /// unknown value printed to the grid would put `RequestAttention=maybe` in the user's
    /// scrollback.
    ///
    /// Case is not folded: iTerm2's vocabulary is lower case throughout, and a terminal that
    /// accepted `YES` would be teaching programs a spelling no other terminal reads.
    #[test]
    fn request_attention_reads_three_values_and_drops_every_other_whole() {
        for (payload, expected) in [
            (
                &b"\x1b]1337;RequestAttention=yes\x07"[..],
                Some(crate::session::AttentionRequest::Yes),
            ),
            (
                &b"\x1b]1337;RequestAttention=no\x07"[..],
                Some(crate::session::AttentionRequest::No),
            ),
            (
                &b"\x1b]1337;RequestAttention=once\x07"[..],
                Some(crate::session::AttentionRequest::Once),
            ),
            (&b"\x1b]1337;RequestAttention=fireworks\x07"[..], None),
            (&b"\x1b]1337;RequestAttention=maybe\x07"[..], None),
            (&b"\x1b]1337;RequestAttention=YES\x07"[..], None),
            (&b"\x1b]1337;RequestAttention=\x07"[..], None),
        ] {
            let mut scanner = Osc1337Scanner::default();
            let expected = expected
                .map(InlineImageStreamAction::AttentionRequest)
                .into_iter()
                .collect::<Vec<_>>();
            assert_eq!(scanner.scan(payload), expected, "{payload:?}");
        }
    }

    /// PIN — **the sequence that cancelled an intercepted OSC still reaches the
    /// screen** (review row R3-18).
    ///
    /// An `ESC` inside one of the four text payloads either ends it (`ESC \`)
    /// or begins a sequence of its own, and the commonest of those is `ESC [` —
    /// a program setting a colour on the row after a mark. The payload is
    /// dropped, because a mark that was never terminated is not a mark; the two
    /// bytes that cancelled it belong to the next sequence, and swallowing them
    /// printed the rest of it as text. The OSC 1337 twin has always re-emitted
    /// them, which is what makes this a difference rather than a rule.
    ///
    /// MUTATION: fall to `Ground` without re-emitting and `0m` is printed on the
    /// screen where a colour should have been set.
    #[test]
    fn a_sequence_that_cancels_an_intercepted_osc_is_not_swallowed_with_it() {
        for opener in [
            &b"]133;A"[..],
            &b"]7;file:///D:/src"[..],
            &b"]9;hello"[..],
            &b"]777;notify;a"[..],
        ] {
            let mut stream = opener.to_vec();
            stream.extend_from_slice(b"[0m!");
            let mut scanner = Osc1337Scanner::default();
            assert_eq!(
                scanner.scan(&stream),
                vec![InlineImageStreamAction::Bytes(b"[0m!".to_vec())],
                "{opener:?} was cancelled by a CSI, which is still the screen's"
            );
        }
        // The 1337 payload's own arm, which is the one this now agrees with.
        let mut scanner = Osc1337Scanner::default();
        assert_eq!(
            scanner.scan(b"]1337;File=inline=1:[0m!"),
            vec![InlineImageStreamAction::Bytes(b"[0m!".to_vec())]
        );
    }

    /// PIN — **both terminators, and a value too long to be one of the four.**
    ///
    /// `ST` and `BEL` end the same sequence, which is the rule every other payload in this scanner
    /// already follows. The bound is the third case and it is not a truncation: a value that
    /// reaches it cannot equal any of the four words, so the honest answer is the same one an
    /// unknown value gets.
    #[test]
    fn request_attention_ends_at_either_terminator_and_is_bounded() {
        let mut scanner = Osc1337Scanner::default();
        assert_eq!(
            scanner.scan(b"\x1b]1337;RequestAttention=yes\x1b\\"),
            vec![InlineImageStreamAction::AttentionRequest(
                crate::session::AttentionRequest::Yes
            )],
            "ST terminates it"
        );
        let oversized = format!(
            "\x1b]1337;RequestAttention={}\x07",
            "y".repeat(MAX_OSC_1337_ATTENTION_VALUE_BYTES + 8)
        );
        let mut scanner = Osc1337Scanner::default();
        assert!(
            scanner.scan(oversized.as_bytes()).is_empty(),
            "a value past the bound is not one of the four"
        );
    }

    /// PIN — **one request survives being cut anywhere.**
    ///
    /// The same property the file payload and the shell-integration markers are pinned on, applied
    /// to the new arm: a sequence split across reads is one sequence. The split that matters most
    /// is the one inside the key, because the key is what the whole dispatch now turns on.
    #[test]
    fn request_attention_reassembles_across_every_chunk_boundary() {
        let stream = b"a\x1b]1337;RequestAttention=yes\x07b";
        for split in 0..=stream.len() {
            let mut scanner = Osc1337Scanner::default();
            let mut actions = scanner.scan(&stream[..split]);
            actions.extend(scanner.scan(&stream[split..]));
            let requests = actions
                .iter()
                .filter(|action| matches!(action, InlineImageStreamAction::AttentionRequest(_)))
                .count();
            let bytes = actions
                .into_iter()
                .filter_map(|action| match action {
                    InlineImageStreamAction::Bytes(part) => Some(part),
                    _ => None,
                })
                .flatten()
                .collect::<Vec<_>>();
            assert_eq!(requests, 1, "split at byte {split}");
            assert_eq!(bytes, b"ab".to_vec(), "split at byte {split}");
        }
    }

    /// PIN — **a `1337` key this terminal has no name for is still swallowed whole.**
    ///
    /// `SetMark`, `CurrentDir`, `StealFocus` and their siblings have never been printed to the
    /// grid, and the split at the first `=` must not begin printing them. This is the regression
    /// the new dispatch could most easily have caused, because "not a file" and "not recognised"
    /// used to be the same branch and are now two.
    #[test]
    fn unknown_osc_1337_keys_stay_swallowed() {
        let mut scanner = Osc1337Scanner::default();
        assert!(scanner.scan(b"\x1b]1337;SetMark\x07").is_empty());
        assert!(scanner.scan(b"\x1b]1337;CurrentDir=/tmp\x07").is_empty());
        assert!(scanner.scan(b"\x1b]1337;\x07").is_empty());
    }

    #[test]
    fn inline_zero_and_other_osc_are_not_reported_as_images() {
        let mut scanner = Osc1337Scanner::default();
        assert!(scanner.scan(b"\x1b]1337;File=inline=0:YWJj\x07").is_empty());
        assert_eq!(
            scanner.scan(b"\x1b]8;;https://example.test\x1b\\x"),
            vec![InlineImageStreamAction::Bytes(
                b"\x1b]8;;https://example.test\x1b\\x".to_vec()
            )]
        );
    }

    #[test]
    fn encoded_limit_stops_retaining_payload_before_terminator() {
        let mut scanner = Osc1337Scanner {
            state: StreamState::Ground,
            encoded_limit: 8,
        };
        assert_eq!(
            scanner.scan(b"\x1b]1337;File=inline=1:QUJDREVGRw==\x07"),
            vec![InlineImageStreamAction::TooLarge]
        );
    }
    /// PIN (user report 2026-08-18) — **the background picture is decoded
    /// against its own budget, not the inline image's.**
    ///
    /// The report was a 24 MP camera JPEG chosen from the Appearance page and
    /// refused with "inline image exceeds its decode limit". The gate that
    /// refused it was honest about an inline image and wrong about a wallpaper:
    /// one picture, chosen by hand, uploaded once.
    ///
    /// The probe is a 4200x4200 greyscale PNG — a few kilobytes of file and
    /// 70.6 MiB of RGBA, so it clears every file-size gate in the module and is
    /// stopped only by the pixel budget.
    ///
    /// **Both lanes take it now, and to two different sizes** (owner's ruling
    /// 2026-09-12). This test used to read "the inline decoder refuses it", and
    /// that half retired with the ruling that a picture over the pixel budget is
    /// reduced rather than refused — but what it was pinning did not: two lanes,
    /// two budgets, and neither borrowing the other's. The picture lane cuts to
    /// what this program *holds* ([`MAX_INLINE_IMAGE_RGBA_BYTES`]); the ground
    /// cuts to the largest monitor it was handed.
    ///
    /// Red gate: point `decode_background_image` at
    /// `MAX_INLINE_IMAGE_RGBA_BYTES` and the second half goes red.
    #[test]
    fn a_background_picture_clears_the_pixel_budget_that_stops_an_inline_image() {
        const SIDE: u32 = 4200;
        assert!(
            u64::from(SIDE) * u64::from(SIDE) * 4 > MAX_INLINE_IMAGE_RGBA_BYTES,
            "the probe has to be past the inline budget or it proves nothing"
        );
        assert!(
            u64::from(SIDE) * u64::from(SIDE) * 4 < MAX_BACKGROUND_IMAGE_RGBA_BYTES,
            "and inside the background's, or it proves the wrong thing"
        );
        let directory = bt_testpath::temp_path("betterterminal-background-budget");
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("wallpaper.png");
        {
            // Greyscale on the way in, so the file this test writes is 17 MiB of
            // zeroes and not 70; the decode still expands to RGBA, which is the
            // side the budget is stated on.
            let plane: image::ImageBuffer<image::Luma<u8>, Vec<u8>> =
                image::ImageBuffer::new(SIDE, SIDE);
            plane.save_with_format(&path, ImageFormat::Png).unwrap();
        }

        let inline = decode_inline_image(InlineImageTask {
            occurrence_id: 0,
            source: InlineImageSource::LocalPath(path.clone()),
        })
        .expect("the picture lane reduces a picture of this size rather than refusing it");
        assert_eq!(
            (inline.width_px, inline.height_px),
            size_within_rgba_budget((SIDE, SIDE), MAX_INLINE_IMAGE_RGBA_BYTES).unwrap(),
            "the picture lane cuts to what this program holds"
        );
        assert_eq!(
            inline.native_size,
            Some((SIDE, SIDE)),
            "and says so, which is the gate the background was borrowing"
        );

        let ground = decode_background_image(&path, (3840, 2160)).unwrap();
        assert_eq!(
            (ground.width_px, ground.height_px),
            (2160, 2160),
            "and the background takes it, cut to the ceiling it was given"
        );
        assert!(
            ground.key.ends_with("@2160x2160"),
            "the resample target is part of the texture identity: {}",
            ground.key
        );
        assert_eq!(ground.rgba.len(), 2160 * 2160 * 4);

        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&directory).unwrap();
    }

    /// RED on Windows (T-ANSWER-AFTER-THE-FILE-IS-CLOSED; on Unix an unlocked
    /// descriptor is not seen by `bt_testpath::nobody_holds`, so there the
    /// release is stated, not proven) — **a background picture is decoded from
    /// a file already closed when the picture comes back**: the
    /// `background-picture` worker hands the window what this returns, and at
    /// that moment nothing holds the file (`bt_testpath::nobody_holds`).
    ///
    /// MUTATION: leak a handle on the file in `decode_background_image`
    /// (`std::mem::forget(std::fs::File::open(path))`) — the picture comes back
    /// while the file is held, and the exclusive open is refused.
    #[test]
    fn a_background_picture_comes_back_with_its_file_closed() {
        let directory = bt_testpath::temp_path("betterterminal-background-closed");
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("壁纸 wallpaper.png");
        let plane: image::ImageBuffer<image::Luma<u8>, Vec<u8>> = image::ImageBuffer::new(8, 8);
        plane.save_with_format(&path, ImageFormat::Png).unwrap();
        let ground = decode_background_image(&path, (64, 64));
        let free = bt_testpath::nobody_holds(&path);
        let _ = std::fs::remove_dir_all(&directory);
        assert!(ground.is_ok(), "the picture decodes");
        assert!(free, "and nothing holds its file when it comes back");
    }

    /// RED on Windows (T-DECODE-UNSTARTED-FILED-AS-A-DECODE-FAILURE) — **a picture file another
    /// program holds is `HeldElsewhere`, not a refusal of the disk, and the same file decodes once the
    /// holder lets go.** The holder is this test's own handle, opened sharing nothing, so the
    /// decoder's open meets the sharing violation a program holding the file exclusively gives;
    /// a file that is not there stays `Io`.
    ///
    /// MUTATION: have `read_refused` answer `Io` for every error — the held read is filed as a
    /// refusal again; the first assertion goes red. Or let the decoder's memo remember a `HeldElsewhere` —
    /// the unchanged file's next ask answers the remembered `HeldElsewhere` without reading; the second
    /// assertion goes red.
    #[cfg(windows)]
    #[test]
    fn a_picture_another_program_holds_is_held_and_decodes_once_it_is_let_go() {
        use std::os::windows::fs::OpenOptionsExt;
        let directory = bt_testpath::temp_path("betterterminal-inline-held");
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("被占用 held.png");
        std::fs::write(&path, png_of(3, 2, [0, 255, 0, 255])).unwrap();
        let mut decoder = InlineImageDecoder::default();
        let mut ask = |path: &Path| {
            decoder.decode_in_lane(
                InlineImageTask {
                    occurrence_id: 0,
                    source: InlineImageSource::LocalPath(path.to_owned()),
                },
                bt_effects::file_reads::Lane::Peek,
            )
        };
        let holder = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        let held = ask(&path);
        drop(holder);
        let let_go = ask(&path);
        let missing = ask(&directory.join("不在 missing.png"));
        let _ = std::fs::remove_dir_all(&directory);
        assert!(
            matches!(held, Err(InlineImageDecodeError::HeldElsewhere(_))),
            "a file held by another handle is held: {held:?}"
        );
        assert!(let_go.is_ok(), "and decodes once let go: {let_go:?}");
        assert!(
            matches!(missing, Err(InlineImageDecodeError::Io(_))),
            "a file that is not there stays a refusal: {missing:?}"
        );
    }

    /// RED — **a background picture another program holds is held, not unreadable**
    /// (T-HELD-FILE-IN-THE-OTHER-PICTURE-LANES): the ground's own open meets the sharing violation
    /// a program holding the file exclusively gives, and answers `HeldElsewhere`; once the holder
    /// lets go the same file decodes; a file that is not there stays `Io`.
    ///
    /// MUTATION: have `background_read_refused` answer `Io` for every error — the held read is filed
    /// as the disk's refusal again; the first assertion goes red.
    #[cfg(windows)]
    #[test]
    fn a_background_picture_another_program_holds_is_held_and_decodes_once_it_is_let_go() {
        use std::os::windows::fs::OpenOptionsExt;
        let directory = bt_testpath::temp_path("betterterminal-background-held");
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("被占用 ground.png");
        std::fs::write(&path, png_of(3, 2, [0, 0, 255, 255])).unwrap();
        let holder = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        let held = decode_background_image(&path, (64, 64));
        drop(holder);
        let let_go = decode_background_image(&path, (64, 64));
        let missing = decode_background_image(&directory.join("不在 missing.png"), (64, 64));
        let _ = std::fs::remove_dir_all(&directory);
        assert!(
            matches!(held, Err(BackgroundImageError::HeldElsewhere(_))),
            "a ground held by another handle is held: {held:?}"
        );
        assert!(let_go.is_ok(), "and decodes once let go: {let_go:?}");
        assert!(
            matches!(missing, Err(BackgroundImageError::Io(_))),
            "a file that is not there stays a refusal: {missing:?}"
        );
    }

    /// PIN — **the resample target is the largest monitor, one scale on both
    /// axes, and never an upscale.**
    #[test]
    fn a_background_picture_is_cut_to_the_ceiling_and_never_stretched_to_it() {
        // Smaller than the ceiling on both axes: untouched, because upsampling
        // on the CPU produces what the sampler would have produced anyway.
        assert_eq!(background_target_size((800, 600), (3840, 2160)), (800, 600));
        assert_eq!(
            background_target_size((3840, 2160), (3840, 2160)),
            (3840, 2160)
        );
        // Over on one axis: one scale, taken from the axis that is furthest
        // over, so the aspect ratio is the picture's own.
        assert_eq!(
            background_target_size((6000, 4000), (3840, 2160)),
            (3240, 2160)
        );
        assert_eq!(
            background_target_size((6000, 1000), (3840, 2160)),
            (3840, 640)
        );
        // A shape so extreme the short side rounds to nothing still has a pixel
        // on it: a zero-sided texture is not a smaller texture, it is no
        // texture.
        assert_eq!(
            background_target_size((100_000, 3), (3840, 2160)),
            (3840, 1)
        );
        // No ceiling to speak of is no resample: the caller could not name a
        // monitor, and inventing one here would be this module deciding how big
        // a screen is.
        assert_eq!(background_target_size((6000, 4000), (0, 0)), (6000, 4000));
    }

    /// PIN (user report 2026-08-18) — **a refused background picture says what
    /// happened to *this file*, in words a settings row can carry.**
    ///
    /// The reported sentence was "inline image exceeds its decode limit", which
    /// names a mechanism the reader of the Appearance page has never met and a
    /// limit that is not the one that was applied. Every sentence this type
    /// says is about the file the chooser just returned.
    #[test]
    fn a_refused_background_picture_never_speaks_of_inline_images() {
        for error in [
            BackgroundImageError::InvalidPath,
            BackgroundImageError::Io("access is denied".to_owned()),
            BackgroundImageError::HeldElsewhere("being used by another process".to_owned()),
            BackgroundImageError::TooLarge {
                bytes: 200 * 1024 * 1024,
                limit: MAX_BACKGROUND_IMAGE_BYTES,
            },
            BackgroundImageError::UnsupportedFormat,
            BackgroundImageError::Decode("truncated stream".to_owned()),
            BackgroundImageError::InvalidDimensions,
        ] {
            let sentence = error.to_string();
            assert!(
                !sentence.contains("inline"),
                "{error:?} leaks the inline vocabulary: {sentence}"
            );
            assert!(!sentence.is_empty());
        }
        assert_eq!(
            BackgroundImageError::TooLarge {
                bytes: 200 * 1024 * 1024,
                limit: MAX_BACKGROUND_IMAGE_BYTES,
            }
            .to_string(),
            "is 200 MB and a background picture may be up to 64 MB",
            "the sentence names both numbers, because \"too large\" alone \
             leaves a 70 MB file and a 700 MB one indistinguishable"
        );
    }
}
