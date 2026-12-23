//! Parsing of the `cardano-node run` command line

use std::fmt::{self, Display, Formatter};

/// Options of a `cardano-node run` command line relevant to the discovery
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct NodeCommandLine {
    pub socket_path: Option<String>,
    pub database_path: Option<String>,
    pub config: Option<String>,
    pub topology: Option<String>,
    pub kes_key: Option<String>,
    pub kes_agent_socket: Option<String>,
    pub operational_certificate: Option<String>,
    pub bulk_credentials_file: Option<String>,
    pub host_addr: Option<String>,
    pub start_as_non_producing_node: bool,
}

impl NodeCommandLine {
    /// Parse the arguments (without the program name) of a `cardano-node` process
    ///
    /// Supports both the `--option value` and `--option=value` forms, unknown arguments are ignored.
    pub fn parse(args: &[String]) -> Self {
        let mut command_line = Self::default();
        let mut args = args.iter().peekable();

        while let Some(arg) = args.next() {
            let Some(option) = arg.strip_prefix("--") else {
                continue;
            };
            if NON_PRODUCING_NODE_FLAGS.contains(&option) {
                command_line.start_as_non_producing_node = true;
                continue;
            }
            let (name, value) = match option.split_once('=') {
                Some((name, value)) => (name, Some(value.to_string())),
                None => (
                    option,
                    args.next_if(|next| !next.starts_with("--")).cloned(),
                ),
            };

            let field = match name {
                "socket-path" => &mut command_line.socket_path,
                "database-path" => &mut command_line.database_path,
                "config" => &mut command_line.config,
                "topology" => &mut command_line.topology,
                "shelley-kes-key" => &mut command_line.kes_key,
                "shelley-operational-certificate" => &mut command_line.operational_certificate,
                "shelley-kes-agent-socket" => &mut command_line.kes_agent_socket,
                "bulk-credentials-file" => &mut command_line.bulk_credentials_file,
                "host-addr" => &mut command_line.host_addr,
                _ => continue,
            };
            if value.is_some() {
                *field = value;
            }
        }

        command_line
    }

    /// A block producer is started with its credentials, and not as a non-producing node
    ///
    /// The credentials are either a KES key with an operational certificate, a KES agent socket
    /// (the agent provides both), or a bulk credentials file.
    pub fn is_block_producer(&self) -> bool {
        let has_credentials = self.has_kes_key_and_operational_certificate()
            || self.kes_agent_socket.is_some()
            || self.bulk_credentials_file.is_some();

        has_credentials && !self.start_as_non_producing_node
    }

    /// Check if the node is started as a non-producing node
    pub fn is_a_non_producing_node(&self) -> bool {
        self.start_as_non_producing_node
    }

    /// Check if the node is using a KES agent
    pub fn is_using_kes_agent(&self) -> bool {
        self.kes_agent_socket.is_some()
    }

    /// Check if the node gets its credentials from a bulk credentials file only
    ///
    /// A node also given a KES key and an operational certificate uses them instead.
    pub fn is_using_bulk_credentials(&self) -> bool {
        self.bulk_credentials_file.is_some() && !self.has_kes_key_and_operational_certificate()
    }

    pub fn has_kes_key_and_operational_certificate(&self) -> bool {
        self.kes_key.is_some() && self.operational_certificate.is_some()
    }
}

/// Shows the parsed options as `cardano-node` options, in the order of the fields
///
/// Only the options found on the command line are shown, the unknown arguments are not kept by
/// the parsing so they are not shown.
impl Display for NodeCommandLine {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let options = [
            ("socket-path", &self.socket_path),
            ("database-path", &self.database_path),
            ("config", &self.config),
            ("topology", &self.topology),
            ("shelley-kes-key", &self.kes_key),
            ("shelley-kes-agent-socket", &self.kes_agent_socket),
            (
                "shelley-operational-certificate",
                &self.operational_certificate,
            ),
            ("bulk-credentials-file", &self.bulk_credentials_file),
            ("host-addr", &self.host_addr),
        ];
        let mut parts: Vec<String> = options
            .into_iter()
            .filter_map(|(name, value)| value.as_ref().map(|value| format!("--{name} {value}")))
            .collect();
        if self.start_as_non_producing_node {
            parts.push(format!("--{}", NON_PRODUCING_NODE_FLAGS[0]));
        }

        write!(f, "{}", parts.join(" "))
    }
}

/// Flags (without value) starting the node as a non-producing node, the second one is deprecated
const NON_PRODUCING_NODE_FLAGS: [&str; 2] = ["start-as-non-producing-node", "non-producing-node"];

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> NodeCommandLine {
        let args: Vec<String> = args.iter().map(|arg| arg.to_string()).collect();
        NodeCommandLine::parse(&args)
    }

    #[test]
    fn displays_the_parsed_options_as_cardano_node_options() {
        let command_line = parse(&[
            "run",
            "--topology",
            "/opt/cardano/topology.json",
            "--port",
            "3001",
            "--socket-path=/ipc/node.socket",
            "--shelley-kes-key",
            "kes.skey",
            "--non-producing-node",
        ]);

        assert_eq!(
            "--socket-path /ipc/node.socket --topology /opt/cardano/topology.json \
             --shelley-kes-key kes.skey --start-as-non-producing-node",
            command_line.to_string()
        );
    }

    #[test]
    fn displays_an_empty_command_line_as_an_empty_text() {
        assert_eq!("", NodeCommandLine::default().to_string());
    }

    #[test]
    fn parses_an_empty_command_line() {
        assert_eq!(NodeCommandLine::default(), parse(&[]));
    }

    #[test]
    fn parses_all_the_options_of_a_block_producer() {
        let command_line = parse(&[
            "run",
            "--topology",
            "/opt/cardano/topology.json",
            "--database-path",
            "/opt/cardano/db",
            "--socket-path",
            "/opt/cardano/node.socket",
            "--config",
            "/opt/cardano/config.json",
            "--shelley-kes-key",
            "/opt/cardano/kes.skey",
            "--shelley-vrf-key",
            "/opt/cardano/vrf.skey",
            "--shelley-operational-certificate",
            "/opt/cardano/node.cert",
        ]);

        assert_eq!(
            NodeCommandLine {
                socket_path: Some("/opt/cardano/node.socket".to_string()),
                database_path: Some("/opt/cardano/db".to_string()),
                config: Some("/opt/cardano/config.json".to_string()),
                topology: Some("/opt/cardano/topology.json".to_string()),
                kes_key: Some("/opt/cardano/kes.skey".to_string()),
                operational_certificate: Some("/opt/cardano/node.cert".to_string()),
                ..NodeCommandLine::default()
            },
            command_line
        );
    }

    #[test]
    fn parses_the_alternative_credentials_and_database_options() {
        let command_line = parse(&[
            "run",
            "--shelley-kes-agent-socket",
            "/run/kes-agent.socket",
            "--bulk-credentials-file",
            "/opt/cardano/bulk.creds",
        ]);

        assert_eq!(
            NodeCommandLine {
                kes_agent_socket: Some("/run/kes-agent.socket".to_string()),
                bulk_credentials_file: Some("/opt/cardano/bulk.creds".to_string()),
                ..NodeCommandLine::default()
            },
            command_line
        );
    }

    #[test]
    fn parses_the_host_address() {
        for args in [
            &["run", "--host-addr", "192.168.1.60", "--port", "3001"][..],
            &["run", "--host-addr=192.168.1.60", "--port=3001"][..],
        ] {
            assert_eq!(
                NodeCommandLine {
                    host_addr: Some("192.168.1.60".to_string()),
                    ..NodeCommandLine::default()
                },
                parse(args),
                "for {args:?}"
            );
        }
    }

    #[test]
    fn parses_the_non_producing_node_flag_and_its_deprecated_alias() {
        assert!(!parse(&["run"]).start_as_non_producing_node);
        assert!(parse(&["run", "--start-as-non-producing-node"]).start_as_non_producing_node);
        assert!(parse(&["run", "--non-producing-node"]).start_as_non_producing_node);
    }

    #[test]
    fn a_value_less_flag_does_not_take_the_next_argument_as_its_value() {
        let command_line = parse(&[
            "--start-as-non-producing-node",
            "run",
            "--topology",
            "/opt/cardano/topology.json",
        ]);

        assert!(command_line.start_as_non_producing_node);
        assert_eq!(
            Some("/opt/cardano/topology.json".to_string()),
            command_line.topology
        );
    }

    #[test]
    fn parses_options_given_with_an_equal_sign() {
        let command_line = parse(&[
            "run",
            "--socket-path=/ipc/node.socket",
            "--topology=/opt/cardano/topology.json",
        ]);

        assert_eq!(
            NodeCommandLine {
                socket_path: Some("/ipc/node.socket".to_string()),
                topology: Some("/opt/cardano/topology.json".to_string()),
                ..NodeCommandLine::default()
            },
            command_line
        );
    }

    #[test]
    fn ignores_unknown_arguments_and_flags() {
        let command_line = parse(&[
            "run",
            "--validate-db",
            "--mempool-capacity-override",
            "1000",
            "--topology",
            "/opt/cardano/topology.json",
        ]);

        assert_eq!(
            NodeCommandLine {
                topology: Some("/opt/cardano/topology.json".to_string()),
                ..NodeCommandLine::default()
            },
            command_line
        );
    }

    #[test]
    fn ignores_an_option_missing_its_value() {
        assert_eq!(NodeCommandLine::default(), parse(&["run", "--topology"]));
    }

    #[test]
    fn a_node_with_a_kes_key_and_an_operational_certificate_is_a_block_producer() {
        let command_line = parse(&[
            "run",
            "--shelley-kes-key",
            "kes.skey",
            "--shelley-operational-certificate",
            "node.cert",
        ]);

        assert!(command_line.is_block_producer());
    }

    #[test]
    fn a_node_without_kes_key_or_operational_certificate_is_not_a_block_producer() {
        assert!(!parse(&["run", "--topology", "file.json"]).is_block_producer());
        assert!(!parse(&["run", "--shelley-kes-key", "kes.skey"]).is_block_producer());
        assert!(
            !parse(&["run", "--shelley-operational-certificate", "node.cert"]).is_block_producer()
        );
    }

    #[test]
    fn a_node_using_a_kes_agent_is_a_block_producer() {
        // The KES agent provides both the KES key and the operational certificate
        let command_line = parse(&["run", "--shelley-kes-agent-socket", "/run/kes-agent.socket"]);

        assert!(command_line.is_block_producer());
    }

    #[test]
    fn a_node_using_a_bulk_credentials_file_is_a_block_producer() {
        let command_line = parse(&["run", "--bulk-credentials-file", "bulk.creds"]);

        assert!(command_line.is_block_producer());
    }

    #[test]
    fn a_node_started_as_non_producing_is_not_a_block_producer_even_with_credentials() {
        let command_line = parse(&[
            "run",
            "--shelley-kes-key",
            "kes.skey",
            "--shelley-operational-certificate",
            "node.cert",
            "--start-as-non-producing-node",
        ]);

        assert!(!command_line.is_block_producer());
    }

    #[test]
    fn a_node_started_with_the_non_producing_flag_or_its_deprecated_alias_is_a_non_producing_node()
    {
        assert!(parse(&["run", "--start-as-non-producing-node"]).is_a_non_producing_node());
        assert!(parse(&["run", "--non-producing-node"]).is_a_non_producing_node());
    }

    #[test]
    fn a_node_started_as_non_producing_is_a_non_producing_node_even_with_credentials() {
        let command_line = parse(&[
            "run",
            "--shelley-kes-key",
            "kes.skey",
            "--shelley-operational-certificate",
            "node.cert",
            "--start-as-non-producing-node",
        ]);

        assert!(command_line.is_a_non_producing_node());
    }

    #[test]
    fn a_node_started_without_the_non_producing_flag_is_not_a_non_producing_node() {
        assert!(!parse(&["run"]).is_a_non_producing_node());
        assert!(
            !parse(&[
                "run",
                "--shelley-kes-key",
                "kes.skey",
                "--shelley-operational-certificate",
                "node.cert",
            ])
            .is_a_non_producing_node()
        );
    }

    #[test]
    fn a_node_using_a_kes_agent_is_detected_as_using_a_kes_agent() {
        let command_line = parse(&["run", "--shelley-kes-agent-socket", "/run/kes-agent.socket"]);

        assert!(command_line.is_using_kes_agent());
    }

    #[test]
    fn a_node_not_using_a_kes_agent_is_detected_as_not_using_a_kes_agent() {
        let command_line = parse(&["run", "--shelley-kes-key", "kes.skey"]);

        assert!(!command_line.is_using_kes_agent());
    }

    #[test]
    fn a_node_using_only_a_bulk_credentials_file_is_detected_as_using_bulk_credentials() {
        let command_line = parse(&["run", "--bulk-credentials-file", "bulk.creds"]);

        assert!(command_line.is_using_bulk_credentials());
    }

    #[test]
    fn a_node_with_a_kes_key_and_an_operational_certificate_is_not_using_bulk_credentials() {
        assert!(
            !parse(&[
                "run",
                "--shelley-kes-key",
                "kes.skey",
                "--shelley-operational-certificate",
                "node.cert",
            ])
            .is_using_bulk_credentials()
        );
        assert!(
            !parse(&[
                "run",
                "--bulk-credentials-file",
                "bulk.creds",
                "--shelley-kes-key",
                "kes.skey",
                "--shelley-operational-certificate",
                "node.cert",
            ])
            .is_using_bulk_credentials()
        );
    }

    #[test]
    fn a_node_with_a_bulk_credentials_file_and_an_incomplete_kes_key_pair_is_using_bulk_credentials()
     {
        let command_line = parse(&[
            "run",
            "--bulk-credentials-file",
            "bulk.creds",
            "--shelley-kes-key",
            "kes.skey",
        ]);

        assert!(command_line.is_using_bulk_credentials());
    }
}
