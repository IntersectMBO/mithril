use super::helpers::*;

/// First lines of every env file
const ENV_FILE_HEADER: &str = "# Written by mithril-signer-setup.sh, rewritten on each install: edit the values at the\n\
             # top of the script, then run it again\n";

#[test]
fn the_env_file_escapes_the_values_for_systemd() {
    let mut store = full_store();
    store.set(DB_DIRECTORY, "/cardano/my db", Origin::User);
    store.set(KES_SECRET_KEY_PATH, r"/keys/$HOME/kes\skey", Origin::User);
    store.set(
        AGGREGATOR_ENDPOINT,
        "https://aggregator.example.com/100%25#top",
        Origin::User,
    );
    store.set(
        OPERATIONAL_CERTIFICATE_PATH,
        r#"/keys/it's "the" `cert`"#,
        Origin::User,
    );
    let script_path = write_script(&test_dir!(), &script(&store));

    let output = run_sourced(
        &script_path,
        "env_file DB_DIRECTORY KES_SECRET_KEY_PATH AGGREGATOR_ENDPOINT \
                 OPERATIONAL_CERTIFICATE_PATH ERA_READER_ADAPTER_PARAMS RELAY_ENDPOINT",
    );

    if let Some(output) = output {
        assert_eq!(
            format!(
                "{ENV_FILE_HEADER}{}",
                concat!(
                    "DB_DIRECTORY=\"/cardano/my db\"\n",
                    r#"KES_SECRET_KEY_PATH="/keys/\$HOME/kes\\skey""#,
                    "\n",
                    "AGGREGATOR_ENDPOINT=\"https://aggregator.example.com/100%25#top\"\n",
                    r#"OPERATIONAL_CERTIFICATE_PATH="/keys/it's \"the\" \`cert\`""#,
                    "\n",
                    r#"ERA_READER_ADAPTER_PARAMS="{\"address\":\"addr_test1era\",\"verification_key\":\"5b_era\"}""#,
                    "\n",
                )
            ),
            output
        );
    }
}

#[test]
fn the_env_file_holds_every_non_empty_value_passed_to_the_signer() {
    let mut store = full_store();
    store.unset(METRICS_SERVER_PORT);
    let script_path = write_script(&test_dir!(), &script(&store));

    let output = run_sourced(
        &script_path,
        "signer_render_env_file\nprintf '%s\\n' \"$SIGNER_ENV_FILE\"",
    );

    if let Some(output) = output {
        assert_eq!(
            format!(
                "{ENV_FILE_HEADER}{}",
                concat!(
                    "CARDANO_NODE_SOCKET_PATH=\"/cardano/ipc/node.socket\"\n",
                    "DB_DIRECTORY=\"/cardano/db\"\n",
                    "NETWORK=\"preprod\"\n",
                    "NETWORK_MAGIC=\"1\"\n",
                    "CARDANO_CLI_PATH=\"cardano-cli\"\n",
                    "KES_SECRET_KEY_PATH=\"/cardano/keys/kes.skey\"\n",
                    "OPERATIONAL_CERTIFICATE_PATH=\"/cardano/keys/node.cert\"\n",
                    "AGGREGATOR_ENDPOINT=\"https://aggregator.release-preprod.api.mithril.network/aggregator\"\n",
                    "ERA_READER_ADAPTER_TYPE=\"cardano-chain\"\n",
                    r#"ERA_READER_ADAPTER_PARAMS="{\"address\":\"addr_test1era\",\"verification_key\":\"5b_era\"}""#,
                    "\n",
                    r#"PROTOCOL_CONFIGURATION_READER_ADAPTER_CONFIG="{\"type\":\"cardano-chain\",\"address\":\"addr_test1pc\",\"verification_key\":\"5b_pc\"}""#,
                    "\n",
                    "DATA_STORES_DIRECTORY=\"/opt/mithril/stores\"\n",
                    "STORE_RETENTION_LIMIT=\"5\"\n",
                    "RUN_INTERVAL=\"60000\"\n",
                    "ENABLE_METRICS_SERVER=\"true\"\n",
                    "METRICS_SERVER_IP=\"0.0.0.0\"\n",
                    "DMQ_NODE_SOCKET_PATH=\"/dmq/ipc/node.socket\"\n",
                    "DMQ_NETWORK_MAGIC=\"2147483649\"\n",
                )
            ),
            output
        );
    }
}

#[test]
fn the_signer_unit_runs_the_signer_as_the_service_user_with_its_env_file() {
    let script_path = write_script(&test_dir!(), &script(&full_store()));

    // The unit is printed instead of being written in the systemd directory
    let output = run_sourced(
        &script_path,
        "install_systemd_unit() { printf '%s\\n' \"$2\"; }\nsigner_install_service",
    );

    if let Some(output) = output {
        assert_eq!(
            concat!(
                "[Unit]\n",
                "Description=Mithril signer service\n",
                "StartLimitIntervalSec=0\n",
                "\n",
                "[Service]\n",
                "Type=simple\n",
                "Restart=always\n",
                "RestartSec=60\n",
                "User=cardano\n",
                "EnvironmentFile=/opt/mithril/mithril-signer.env\n",
                "ExecStart=/opt/mithril/mithril-signer -vvv\n",
                "\n",
                "[Install]\n",
                "WantedBy=multi-user.target\n",
            ),
            output
        );
    }
}

mod env_file_write {
    use super::*;

    /// Render then write the env file of [full_store] in the given directory, as the
    /// Mithril install directory, after the given commands, and return the output
    fn write_env_file(dir: &Path, commands: &str) -> Option<String> {
        let script_path = write_script(dir, &script(&full_store()));
        run_sourced(
            &script_path,
            &format!(
                "MITHRIL_INSTALL_DIR={dir}\n\
                         {commands}\n\
                         signer_render_env_file\n\
                         signer_write_env_file",
                dir = shell_quote(&dir.display().to_string())
            ),
        )
    }

    fn env_file(dir: &Path) -> String {
        std::fs::read_to_string(dir.join("mithril-signer.env")).unwrap()
    }

    #[test]
    fn is_written_in_the_mithril_install_directory_through_sudo() {
        let dir = test_dir!();

        let Some(output) = write_env_file(&dir, "") else {
            return;
        };

        let path = dir.join("mithril-signer.env");
        assert!(
            output.lines().any(|line| line.starts_with("sudo install -m 0644 ")
                && line.ends_with(&format!(" {}.tmp", path.display()))),
            "{output}"
        );
        assert!(
            output.ends_with(&format!(
                "[mithril-signer-setup] Wrote the env file {}\n",
                path.display()
            )),
            "{output}"
        );
        assert!(env_file(&dir).starts_with(ENV_FILE_HEADER));
        assert!(env_file(&dir).contains("DMQ_NODE_SOCKET_PATH=\"/dmq/ipc/node.socket\"\n"));
        assert!(!dir.join("mithril-signer.env.previous").exists());
    }

    #[test]
    fn keeps_a_previous_env_file_with_another_content() {
        let dir = test_dir!();
        let previous = "KES_SECRET_KEY_PATH=/keys/kes.skey\nCUSTOM=value\n";
        std::fs::write(dir.join("mithril-signer.env"), previous).unwrap();

        let Some(output) = write_env_file(&dir, "") else {
            return;
        };

        assert!(
                    output.contains(&format!(
                        "[mithril-signer-setup] Kept the previous env file as {}/mithril-signer.env.previous",
                        dir.display()
                    )),
                    "{output}"
                );
        assert_eq!(
            previous,
            std::fs::read_to_string(dir.join("mithril-signer.env.previous")).unwrap()
        );
        assert!(env_file(&dir).starts_with(ENV_FILE_HEADER));
    }

    #[test]
    fn does_not_keep_a_previous_env_file_with_the_same_content() {
        let dir = test_dir!();
        write_env_file(&dir, "");

        let Some(output) = write_env_file(&dir, "") else {
            return;
        };

        assert!(!output.contains("Kept the previous env file"), "{output}");
        assert!(!dir.join("mithril-signer.env.previous").exists());
    }
}
