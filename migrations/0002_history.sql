-- Response history: what each Scan saw, and how quickly each Device answered.
-- Applied in a transaction on every start; safe to re-run.

-- One row per completed Scan. The scan timeline is what makes an absent Device
-- legible: a gap in responses is only meaningful next to the Scans that ran.
CREATE TABLE IF NOT EXISTS scans (
    started_at  INTEGER NOT NULL PRIMARY KEY, -- UTC epoch seconds
    duration_ms INTEGER NOT NULL              -- how long the Scan took
);

-- One row per Device per Scan it answered. rtt_us is the round-trip time of
-- that Device's ARP reply, measured from the request sent to that address;
-- NULL when the reply matched no request we sent (a gratuitous ARP, say).
CREATE TABLE IF NOT EXISTS responses (
    mac     TEXT NOT NULL,
    seen_at INTEGER NOT NULL, -- UTC epoch seconds, the Scan's start
    rtt_us  INTEGER,
    PRIMARY KEY (mac, seen_at)
);

CREATE INDEX IF NOT EXISTS responses_seen_at ON responses (seen_at);
