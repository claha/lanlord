//! Vendor identification from a MAC address's OUI: the first three bytes.
//!
//! The IEEE MA-L registry ships in the binary as `vendor/oui.tsv`, so a lookup
//! needs no network request, no external file on the host, and no build-time
//! code generation. The file is sorted by prefix so lookups binary search it.

use std::sync::OnceLock;

/// The IEEE MA-L registry: one `prefix<TAB>organization` line per 3-byte
/// assignment, sorted by prefix.
const REGISTRY: &str = include_str!("../vendor/oui.tsv");

/// What the registry knows about a MAC address's prefix.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Identity {
    /// The prefix is assigned to this organization.
    Vendor(&'static str),
    /// The locally administered bit is set, so no assignment can apply: the
    /// address was assigned by software, typically a randomised privacy MAC.
    LocallyAdministered,
    /// A universally administered prefix with no registry entry.
    Unregistered,
}

/// Identify the organization behind `mac` from its first three bytes.
///
/// The MAC may be written with colons, hyphens or dots as separators; anything
/// that does not begin with six hexadecimal digits is [`Identity::Unregistered`].
pub fn identify(mac: &str) -> Identity {
    let Some(prefix) = prefix_of(mac) else {
        return Identity::Unregistered;
    };
    if prefix[0] & 0x02 != 0 {
        return Identity::LocallyAdministered;
    }
    let key = format!("{:02X}{:02X}{:02X}", prefix[0], prefix[1], prefix[2]);
    let entries = registry();
    match entries.binary_search_by(|line| line[..6].cmp(key.as_str())) {
        Ok(index) => Identity::Vendor(entries[index][7..].trim()),
        Err(_) => Identity::Unregistered,
    }
}

/// The first three octets of `mac`, or `None` when it is not six hex digits
/// once separators are removed.
fn prefix_of(mac: &str) -> Option<[u8; 3]> {
    let mut digits = mac
        .chars()
        .filter(|char| *char != ':' && *char != '-' && *char != '.')
        .map(|char| char.to_digit(16));
    let mut octets = [0u8; 3];
    for octet in &mut octets {
        let high = digits.next()??;
        let low = digits.next()??;
        *octet = (high * 16 + low) as u8;
    }
    Some(octets)
}

/// The registry entries, sorted by prefix. Parsed once on first lookup.
fn registry() -> &'static [&'static str] {
    static ENTRIES: OnceLock<Vec<&'static str>> = OnceLock::new();
    ENTRIES.get_or_init(|| {
        let mut entries: Vec<&'static str> = REGISTRY
            .lines()
            .filter(|line| !line.starts_with('#') && line.len() > 7)
            .collect();
        entries.sort_unstable_by_key(|line| &line[..6]);
        entries
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_registered_prefix_names_its_vendor() {
        // 00:15:6D is assigned to Ubiquiti Inc in the MA-L registry.
        assert_eq!(
            identify("00:15:6d:aa:bb:cc"),
            Identity::Vendor("Ubiquiti Inc")
        );
    }

    #[test]
    fn a_locally_administered_prefix_belongs_to_no_vendor() {
        // The 0x02 bit is set: a software-assigned (randomised) address.
        assert_eq!(identify("02:15:6d:aa:bb:cc"), Identity::LocallyAdministered);
    }

    #[test]
    fn an_unassigned_prefix_is_unregistered() {
        assert_eq!(identify("f0:00:00:00:00:01"), Identity::Unregistered);
    }

    #[test]
    fn malformed_input_is_unregistered() {
        assert_eq!(identify("not a mac"), Identity::Unregistered);
        assert_eq!(identify(""), Identity::Unregistered);
    }

    #[test]
    fn separators_do_not_change_the_prefix() {
        assert_eq!(identify("0015.6daa.bbcc"), identify("00-15-6d-aa-bb-cc"));
    }
}
