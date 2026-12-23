use super::helpers::*;

/// Whether `jq` runs on this host, the DMQ node files are written with it
fn has_jq() -> bool {
    Command::new("jq")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success())
}

/// Source the script generated for [full_store] in the given directory, with the DMQ
/// node installed in that directory, then run the given commands in a subshell, and
/// return their output (standard and error) followed by their exit status, or `None`
/// without bash
fn run_with_dmq(dir: &Path, commands: &str) -> Option<String> {
    let script_path = write_script(dir, &script(&full_store()));
    run_sourced(
        &script_path,
        &format!(
            "DMQ_INSTALL_DIR={}\n\
                     uname() {{ echo x86_64; }}\n\
                     status=0\n\
                     (\n{commands}\n) 2>&1 || status=$?\n\
                     echo \"exit=$status\"",
            shell_quote(&dir.display().to_string())
        ),
    )
}

mod files {
    use super::*;

    #[test]
    fn writes_the_configuration_of_the_dmq_node_of_a_block_producer() {
        if !has_jq() {
            return;
        }
        let dir = test_dir!();

        let Some(output) = run_with_dmq(&dir, "dmq_render_config\ndmq_write_config") else {
            return;
        };

        assert!(output.ends_with("exit=0\n"), "{output}");
        assert_eq!(
            r#"{
  "NetworkMagic": 2147483649,
  "CardanoNetworkMagic": 1,
  "CardanoNodeSocket": "/cardano/ipc/node.socket",
  "ShelleyGenesisFile": "/cardano/config/shelley-genesis.json",
  "PeerSharing": false,
  "PeerSelectionCounters": true,
  "TraceOptions": {
    "": {
      "backends": [
        "Stdout MachineFormat",
        "PrometheusSimple suffix 127.0.0.1 12000"
      ],
      "severity": "Info"
    }
  }
}
"#,
            std::fs::read_to_string(dir.join("config-bp.json")).unwrap()
        );
    }

    #[test]
    fn the_configuration_escapes_the_paths() {
        if !has_jq() {
            return;
        }
        let dir = test_dir!();

        let Some(output) = run_with_dmq(
            &dir,
            r#"CARDANO_SHELLEY_GENESIS_FILE='/cardano/my "genesis".json'
dmq_render_config
dmq_write_config"#,
        ) else {
            return;
        };

        assert!(output.ends_with("exit=0\n"), "{output}");
        let config = std::fs::read_to_string(dir.join("config-bp.json")).unwrap();
        assert!(
            config.contains(r#""ShelleyGenesisFile": "/cardano/my \"genesis\".json","#),
            "{config}"
        );
    }

    #[test]
    fn writes_a_topology_with_the_relay_as_the_only_peer() {
        if !has_jq() {
            return;
        }
        let dir = test_dir!();

        let Some(output) = run_with_dmq(&dir, "dmq_render_topology\ndmq_write_topology") else {
            return;
        };

        assert!(output.ends_with("exit=0\n"), "{output}");
        assert_eq!(
            r#"{
  "bootstrapPeers": [],
  "localRoots": [
    {
      "accessPoints": [
        {
          "address": "192.168.1.30",
          "port": 6161,
          "valency": 1
        }
      ],
      "advertise": false,
      "trustable": false,
      "valency": 2
    }
  ],
  "peerSnapshotFile": null,
  "publicRoots": [
    {
      "accessPoints": [],
      "advertise": false
    }
  ]
}
"#,
            std::fs::read_to_string(dir.join("topology-bp.json")).unwrap()
        );
    }

    #[test]
    fn the_topology_lists_every_relay_in_one_group() {
        if !has_jq() {
            return;
        }
        let dir = test_dir!();

        let Some(output) = run_with_dmq(
            &dir,
            "DMQ_RELAY_PEERS='192.168.1.30:6161,relay2.example.com:6162'\n\
                     dmq_render_topology\n\
                     dmq_write_topology >/dev/null\n\
                     jq -c '.localRoots' \"$DMQ_INSTALL_DIR/topology-bp.json\"",
        ) else {
            return;
        };

        assert_eq!(
            concat!(
                r#"[{"accessPoints":[{"address":"192.168.1.30","port":6161,"valency":1},"#,
                r#"{"address":"relay2.example.com","port":6162,"valency":1}],"#,
                r#""advertise":false,"trustable":false,"valency":2}]"#,
                "\nexit=0\n"
            ),
            output
        );
    }

    #[test]
    fn the_topology_has_no_local_root_without_relay_peers() {
        if !has_jq() {
            return;
        }
        let dir = test_dir!();

        let Some(output) = run_with_dmq(
            &dir,
            "DMQ_RELAY_PEERS=''\n\
                     dmq_render_topology\n\
                     dmq_write_topology >/dev/null\n\
                     jq -c '.localRoots' \"$DMQ_INSTALL_DIR/topology-bp.json\"",
        ) else {
            return;
        };

        assert_eq!("[]\nexit=0\n", output);
    }
}

mod services {
    use super::*;

    /// Commands printing the units instead of writing them in the systemd directory
    const PRINT_UNITS: &str = "install_systemd_unit() { printf '%s\\n' \"$2\"; }";

    #[test]
    fn the_dmq_unit_runs_the_dmq_node_of_the_block_producer_as_the_service_user() {
        let dir = test_dir!();

        let Some(output) = run_with_dmq(&dir, &format!("{PRINT_UNITS}\ndmq_install_service"))
        else {
            return;
        };

        assert_eq!(
            format!(
                "[Unit]\n\
                         Description=DMQ block-producer service\n\
                         StartLimitIntervalSec=0\n\
                         \n\
                         [Service]\n\
                         Type=simple\n\
                         Restart=always\n\
                         RestartSec=60\n\
                         User=cardano\n\
                         ExecStart={dir}/dmq-node --configuration-file {dir}/config-bp.json \
                         --topology-file {dir}/topology-bp.json --local-socket /dmq/ipc/node.socket \
                         --host-addr 192.168.1.60 --port 6161\n\
                         \n\
                         [Install]\n\
                         WantedBy=multi-user.target\n\
                         exit=0\n",
                dir = dir.display()
            ),
            output
        );
    }

    #[test]
    fn the_signer_gets_the_dmq_values() {
        let dir = test_dir!();

        let Some(output) = run_with_dmq(
            &dir,
            "signer_render_env_file\nprintf '%s\\n' \"$SIGNER_ENV_FILE\"",
        ) else {
            return;
        };

        assert!(
            output.contains(
                "METRICS_SERVER_PORT=\"9090\"\n\
                         DMQ_NODE_SOCKET_PATH=\"/dmq/ipc/node.socket\"\n\
                         DMQ_NETWORK_MAGIC=\"2147483649\"\n"
            ),
            "{output}"
        );
    }
}

mod checks {
    use super::*;

    /// Run the checks of the DMQ node values after the given assignments, in the given
    /// test directory, and return their output followed by their exit status
    fn check(dir: &Path, assignments: &str) -> Option<String> {
        run_with_dmq(dir, &format!("{assignments}\ndmq_check_variables"))
    }

    fn assert_fails_with(dir: &Path, assignments: &str, message: &str) {
        let Some(output) = check(dir, assignments) else {
            return;
        };

        assert_eq!(
            format!("[mithril-signer-setup] Error: {message}\nexit=1\n"),
            output,
            "for {assignments}"
        );
    }

    #[test]
    fn accept_valid_values() {
        if let Some(output) = check(&test_dir!(), "") {
            assert_eq!("exit=0\n", output);
        }
    }

    #[test]
    fn accept_several_relay_peers() {
        if let Some(output) = check(
            &test_dir!(),
            "DMQ_RELAY_PEERS='192.168.1.30:6161,relay2.example.com:6162'",
        ) {
            assert_eq!("exit=0\n", output);
        }
    }

    #[test]
    fn accept_no_relay_peers() {
        // The relays may not be set up yet, the DMQ node then has no peer
        if let Some(output) = check(&test_dir!(), "DMQ_RELAY_PEERS=''") {
            assert_eq!("exit=0\n", output);
        }
    }

    #[test]
    fn reject_a_whitespace_or_a_percent_in_a_value_of_the_unit() {
        let dir = test_dir!();
        assert_fails_with(
            &dir,
            "DMQ_NODE_SOCKET_PATH='/dmq/my ipc/node.socket'",
            "The value of DMQ_NODE_SOCKET_PATH holds a whitespace or a '%': '/dmq/my ipc/node.socket'",
        );
        assert_fails_with(
            &dir,
            "DMQ_INSTALL_DIR='/opt/%h'",
            "The value of DMQ_INSTALL_DIR holds a whitespace or a '%': '/opt/%h'",
        );
    }

    #[test]
    fn reject_a_value_that_is_not_a_number() {
        let dir = test_dir!();
        assert_fails_with(
            &dir,
            "DMQ_PORT='port'",
            "DMQ_PORT must be a number, not 'port'",
        );
        assert_fails_with(
            &dir,
            "DMQ_NETWORK_MAGIC='-1'",
            "DMQ_NETWORK_MAGIC must be a number, not '-1'",
        );
    }

    #[test]
    fn reject_relay_peers_that_are_not_a_list_of_host_port() {
        let dir = test_dir!();
        for peers in [
            "192.168.1.30",
            "192.168.1.30:6161,",
            "192.168.1.30:6161, 192.168.1.31:6161",
            "192.168.1.30:port",
        ] {
            assert_fails_with(
                &dir,
                &format!("DMQ_RELAY_PEERS='{peers}'"),
                &format!(
                    "DMQ_RELAY_PEERS must be a comma-separated list of host:port, such as '192.168.1.30:6161', not '{peers}'"
                ),
            );
        }
    }

    #[test]
    fn reject_a_host_other_than_x86_64() {
        let dir = test_dir!();
        assert_fails_with(
            &dir,
            "uname() { echo aarch64; }",
            "The DMQ node is released for x86_64 only, not for aarch64: provide its binary \
                     with --dmq-binary-location",
        );
    }

    #[test]
    fn are_always_run_by_check_variables() {
        // The service user of the test store does not exist on the test host
        if let Some(output) = run_with_dmq(
            &test_dir!(),
            "id() { :; }\nDMQ_PORT='port'\ncheck_variables",
        ) {
            assert_eq!(
                "[mithril-signer-setup] Error: DMQ_PORT must be a number, not 'port'\nexit=1\n",
                output
            );
        }
    }

    /// Run `check_variables` on the script generated for [full_store], written in the
    /// given directory, on a x86_64 host where the service user exists, after the given
    /// assignments, as if edited at the top of the script
    fn check_generated_script(dir: &Path, assignments: &str) -> Option<String> {
        let script_path = write_script(dir, &script(&full_store()));

        run_sourced(
            &script_path,
            &format!(
                "id() {{ :; }}\nuname() {{ echo x86_64; }}\n{assignments}\n\
                         status=0\n( check_variables ) 2>&1 || status=$?\necho \"exit=$status\""
            ),
        )
    }

    #[test]
    fn pass_for_the_generated_script() {
        if let Some(output) = check_generated_script(&test_dir!(), "") {
            assert_eq!("exit=0\n", output);
        }
    }

    #[test]
    fn pass_for_the_generated_script_without_relay_peers() {
        if let Some(output) = check_generated_script(&test_dir!(), "DMQ_RELAY_PEERS=''") {
            assert_eq!("exit=0\n", output);
        }
    }

    #[test]
    fn fail_for_the_generated_script_with_a_dmq_value_emptied() {
        let dir = test_dir!();
        for name in ["DMQ_VERSION", "DMQ_HOST_ADDR", "NETWORK_MAGIC"] {
            if let Some(output) = check_generated_script(&dir, &format!("{name}=''")) {
                assert_eq!(
                    format!(
                        "[mithril-signer-setup] Error: {name} is required: set it at the top of the script\nexit=1\n"
                    ),
                    output
                );
            }
        }
    }
}

mod binary {
    use super::*;

    /// Commands building a release tarball of the DMQ node whose binary runs the given
    /// shell command, and stubbing `curl` to download it, and `systemctl` with an active
    /// DMQ node
    fn release_stubs(binary_command: &str) -> String {
        format!(
            "WORK_DIR=\"$DMQ_INSTALL_DIR/work\"\n\
                     release=\"$DMQ_INSTALL_DIR/release\"\n\
                     mkdir -p \"$WORK_DIR\" \"$release/result/bin\"\n\
                     printf '#!/bin/sh\\n{binary_command}\\n' >\"$release/result/bin/dmq-node\"\n\
                     chmod +x \"$release/result/bin/dmq-node\"\n\
                     tar -czf \"$release/dmq-node-linux.tar.gz\" -C \"$release\" result\n\
                     curl() {{ echo \"curl $*\"; cp \"$release/dmq-node-linux.tar.gz\" \"${{@: -1}}\"; }}\n\
                     systemctl() {{ echo \"systemctl $*\"; }}\n"
        )
    }

    #[test]
    fn is_downloaded_and_verified_before_the_running_dmq_node_is_stopped() {
        let dir = test_dir!();

        let Some(output) = run_with_dmq(
            &dir,
            &format!(
                "{}dmq_fetch_binary\ndmq_stop_service\ndmq_install_binary",
                release_stubs("echo \"dmq-node version: 0.8.0.0\"")
            ),
        ) else {
            return;
        };

        assert_eq!(
            format!(
                "[mithril-signer-setup] Downloading the DMQ node 0.8.0.0\n\
                         curl --proto =https --tlsv1.2 --fail -sSL \
                         https://github.com/IntersectMBO/dmq-node/releases/download/0.8.0.0/dmq-node-linux.tar.gz \
                         -o {dir}/work/dmq-node/dmq-node.tar.gz\n\
                         [mithril-signer-setup] Version of the downloaded binary: dmq-node version: 0.8.0.0\n\
                         systemctl is-active --quiet dmq-bp\n\
                         [mithril-signer-setup] Stopping the service dmq-bp\n\
                         sudo systemctl stop dmq-bp\n\
                         systemctl stop dmq-bp\n\
                         sudo install -m 0755 {dir}/work/dmq-node/dmq-node {dir}/dmq-node\n\
                         [mithril-signer-setup] Installed {dir}/dmq-node\n\
                         exit=0\n",
                dir = dir.display()
            ),
            output
        );
        assert!(dir.join("dmq-node").exists());
    }

    #[test]
    fn that_does_not_run_leaves_the_running_dmq_node_untouched() {
        let dir = test_dir!();

        let Some(output) = run_with_dmq(
            &dir,
            &format!("{}dmq_fetch_binary", release_stubs("exit 1")),
        ) else {
            return;
        };

        assert!(
                    output.ends_with(
                        "[mithril-signer-setup] Error: The downloaded DMQ node does not run on this host\nexit=1\n"
                    ),
                    "{output}"
                );
        assert!(!output.contains("systemctl"), "{output}");
        assert!(!dir.join("dmq-node").exists());
    }
}
