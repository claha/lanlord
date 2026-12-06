# Record per-Scan presence and ARP response times

Every Scan now writes one row to `scans` and one `responses` row per Device that answered, holding the round-trip time of that Device's ARP reply in microseconds. The round trip is measured on the exchange the scanner already performs: each ARP request is stamped as it is sent, and the matching reply closes the interval, so the feature adds one `Instant` per target and no packets, no privileges, and no second scan pass. The vendor line on the detail band comes from the IEEE MA-L registry embedded in the binary (`vendor/oui.tsv`, sorted by prefix), so a lookup needs no network access and no file on the host.

Considered and rejected: an ICMP ping sweep for latency, which is new traffic, new failure modes, and often blocked where ARP is not; reading round-trip data from the kernel's neighbour table, which carries no timestamps; and a separate retention job, which would add a second writer for no benefit when the scan transaction can prune history older than seven days at the same time it writes.

The scan timeline exists so absence has a denominator: a Device's share of answered Scans is only meaningful next to the Scans that ran while it was quiet. Seven days bounds the tables at roughly half a million rows for a full `/24` at the default scan interval, and the chart on the detail band reads exactly that window.
