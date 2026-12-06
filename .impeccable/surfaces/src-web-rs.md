---
version: 1
slug: "src-web-rs"
primary_target: "src/web.rs"
related_targets: []
---

# Surface brief: lanlord device screen (`/`)

Scope: the single read-only inventory page and its HTMX table fragment
(`/table`). Mode: **Operate**.

## Audience and job

The homelab operator, technical, self-hosting, visiting briefly. Their
question, confirmed in the ask round: **what changed since I last looked** —
arrivals, departures, and how stale each fact is. Secondary: the full
MAC-keyed record. Action: read, filter, leave. No destructive actions exist.
Constraints: one Rust binary, Maud markup, vendored HTMX only, no external
asset requests, no auth, both OS appearances handled, phone-width readable,
the three integration test files and two unit tests keep their intent.

Proof/content: the persisted inventory itself — hostname, MAC, address,
first seen, last seen, presence derived from the last scan start, and the
24-hour arrival count; the opened row adds the vendor the MAC prefix is
registered to, seven days of per-Scan ARP response times, and the share of
those Scans the device answered. No invented claims; synthetic data only for
review captures.

## Direction contract

**THESIS:** A live departures board for the segment, where last-seen time
leads every row and state is a flap — refusing the dashboard's
summary-cards-plus-table default.

**OWN-WORLD:** Enamel near-black ground, warm off-white cells, amber only for
the clock and the arrival flag; one condensed caps voice for devices, one
tabular mono for times and addresses; hairline seams, no radii, no shadows
except the board's inset edge. Daylight appearance flips ground and cells
and keeps amber. Type: one tracked caps voice for labels, figures and
flaps; device names stay sentence case in the system sans, because
uppercasing data trades clarity for costume; one tabular mono for times,
addresses and MACs.

**STORY:** The operator reads, in one scan, what arrived, what left, and how
stale the information is; departure is a place on the page, not a filter
hiding it.

**FIRST VIEWPORT:** Wordmark and segment line left with the amber next-poll
clock right; four inline figures (known, present, departed, arrivals in
24 h); a filter key row; then the register, each row led by its last-seen
time (NOW / 03:14 / 2 D) and closed by a state flap.

**FORM:** Position 1 of 7 ordered directions (Departure Board); seed:
seed:a89f183734ea2ffb.

**FINISH:** unreviewed and undocumented is unfinished; this build ends with
the finish review, the verdict, DESIGN.md, and every shipping raster carrying
its provenance.

## Extension contract: the opened row

**THESIS:** Choosing a row folds that device's own timetable out of the
register in place — vendor, a week of ARP response times and its share of
scans — refusing the second page or the modal that would take the operator
away from the board they were reading.

**OWN-WORLD:** Inherited whole: enamel ground, ivory flaps, hairlines, square
corners, amber only on clock, arrival flag and focus. The band is another
table row inset to the Device column; its chart is ink and dim ink only, on
the same 11px caps / 13px data voice.

**STORY:** The operator learns whether a device is merely present or actually
reliable — how fast it answers, how often it goes quiet, and whose hardware it
is — without losing the row's neighbours or the scan's freshness.

**FIRST VIEWPORT:** The opened row keeps its tint and shows a `−`; beneath it,
three facts (vendor, first seen, last seen) over a stats line, then two
aligned strips: response time on a logarithmic 1–2–5 scale with the range in
the caption, presence beneath, day markers 7 D → NOW along the foot.

**FORM:** Extension of position 1 (Departure Board); seed:
seed:a89f183734ea2ffb, inherited from the page's contract.

**FINISH:** unreviewed and undocumented is unfinished; this build ends with
the finish review, the verdict, DESIGN.md, and every shipping raster carrying
its provenance.


## Unresolved

- Whether the light appearance ships as an equal-quality daylight board or as
  a reduced fallback; the build should treat it as equal.
- Copy for a filtered empty state (departed filter with nothing departed) is
  drafted in the build, not yet reviewed by the user.
- Whether the opened row's chart window (seven days, hourly) is the right one
  once a real segment has been scanned for longer than a week.
