//! Kind of environment of a Mithril network, identified by its name

/// Kind of environment of a Mithril network
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MithrilEnvironment {
    /// A `release-*` Mithril network, ie: `release-mainnet`, `release-preprod`
    Release,

    /// A `pre-release-*` Mithril network, ie: `pre-release-preview`
    PreRelease,

    /// Any other Mithril network, ie: `testing-preview`, `ivc-snark-preview`
    Testing,
}

impl MithrilEnvironment {
    /// Environment of the Mithril network with the given name, identified by its prefix
    ///
    /// A name with an unknown prefix is a test environment, so that a new network is not taken
    /// for a production one.
    pub fn from_mithril_network(name: &str) -> Self {
        if name.starts_with("pre-release-") {
            Self::PreRelease
        } else if name.starts_with("release-") {
            Self::Release
        } else {
            Self::Testing
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifies_the_release_networks() {
        for name in ["release-mainnet", "release-preprod"] {
            assert_eq!(
                MithrilEnvironment::Release,
                MithrilEnvironment::from_mithril_network(name),
                "for {name}"
            );
        }
    }

    #[test]
    fn identifies_the_pre_release_networks() {
        assert_eq!(
            MithrilEnvironment::PreRelease,
            MithrilEnvironment::from_mithril_network("pre-release-preview")
        );
    }

    #[test]
    fn identifies_the_other_networks_as_testing() {
        for name in ["testing-preview", "ivc-snark-preview"] {
            assert_eq!(
                MithrilEnvironment::Testing,
                MithrilEnvironment::from_mithril_network(name),
                "for {name}"
            );
        }
    }

    #[test]
    fn identifies_a_network_with_an_unknown_prefix_as_testing() {
        assert_eq!(
            MithrilEnvironment::Testing,
            MithrilEnvironment::from_mithril_network("new-network-preview")
        );
    }
}
