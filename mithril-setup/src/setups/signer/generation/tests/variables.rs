use super::helpers::*;

#[test]
fn script_only_values_are_rendered_from_the_store_and_not_passed_to_the_signer() {
    let mut store = full_store();
    store.set(SERVICE_USER, "cnode", Origin::User);
    store.set(MITHRIL_DISTRIBUTION, "unstable", Origin::User);
    store.set(MITHRIL_INSTALL_DIR, "/srv/mithril", Origin::User);

    let script = script(&store);

    assert_eq!(
        Some("SERVICE_USER='cnode'"),
        assignment(&script, "SERVICE_USER")
    );
    assert_eq!(
        Some("MITHRIL_DISTRIBUTION='unstable'"),
        assignment(&script, "MITHRIL_DISTRIBUTION")
    );
    assert_eq!(
        Some("MITHRIL_INSTALL_DIR='/srv/mithril'"),
        assignment(&script, "MITHRIL_INSTALL_DIR")
    );
    let signer_env_vars = signer_env_vars(&script);
    for name in ["SERVICE_USER", "MITHRIL_DISTRIBUTION", "MITHRIL_INSTALL_DIR"] {
        assert!(
            !signer_env_vars.contains(&name.to_string()),
            "{name} must not be passed to the signer"
        );
    }
}

#[test]
fn cardano_cli_path_is_rendered_and_passed_to_the_signer() {
    let script = script(&full_store());

    assert_eq!(
        Some(
            "CARDANO_CLI_PATH='cardano-cli'  # required by the signer configuration, unused with Pallas"
        ),
        assignment(&script, "CARDANO_CLI_PATH")
    );
    assert!(signer_env_vars(&script).contains(&"CARDANO_CLI_PATH".to_string()));
}

#[test]
fn every_signer_env_key_is_rendered_and_passed_to_the_signer() {
    let store = full_store();
    let script = script(&store);
    let signer_env_vars = signer_env_vars(&script);

    for key in SIGNER_ENV_KEYS {
        let name = variable_name(key);
        let value = store.get(key).map(|entry| entry.value.as_str()).unwrap_or_default();
        let line = assignment(&script, &name).unwrap_or_else(|| panic!("{name} is not assigned"));
        assert!(
            line.starts_with(&format!("{name}={}", shell_quote(value))),
            "unexpected assignment: {line}"
        );
        assert!(
            signer_env_vars.contains(&name),
            "{name} must be passed to the signer"
        );
    }
}

#[test]
fn only_the_signer_env_keys_and_cardano_cli_path_are_passed_to_the_signer() {
    let mut expected: Vec<String> = SIGNER_ENV_KEYS.iter().map(|key| variable_name(key)).collect();
    expected.push("CARDANO_CLI_PATH".to_string());
    expected.sort();

    let mut signer_env_vars = signer_env_vars(&script(&full_store()));
    signer_env_vars.sort();

    assert_eq!(expected, signer_env_vars);
}

#[test]
fn an_unset_optional_value_is_rendered_empty_with_its_label() {
    let script = script(&full_store());

    assert_eq!(
        Some("RELAY_ENDPOINT=''  # optional: Relay endpoint"),
        assignment(&script, "RELAY_ENDPOINT")
    );
}

#[test]
fn the_script_has_no_component_switch() {
    let script = script(&full_store());

    for name in ["INSTALL_SIGNER", "INSTALL_DMQ"] {
        assert_eq!(None, assignment(&script, name), "{name}");
    }
    assert!(!script.contains("# -- Components"));
}

#[test]
fn the_variables_passed_to_the_signer_are_the_last_section_of_the_generated_block() {
    let script = script(&full_store());

    let generated: Vec<&str> = script
        .lines()
        .take_while(|line| !line.starts_with("# Do not edit below this line"))
        .filter(|line| !line.is_empty() && !line.starts_with("####"))
        .collect();
    assert_eq!(
        vec![
            "# -- Variables written in the env file of the signer service, when not empty",
            assignment(&script, SIGNER_ENV_VARS).unwrap(),
        ],
        generated[generated.len() - 2..]
    );
}

#[test]
fn the_dmq_values_are_rendered_in_the_order_of_the_schema() {
    let script = script(&full_store());

    let dmq_section: Vec<&str> = script
        .lines()
        .skip_while(|line| !line.starts_with("# -- DMQ node"))
        .take_while(|line| !line.is_empty())
        .collect();
    assert_eq!(
        vec![
            "# -- DMQ node of the block producer",
            "DMQ_VERSION='0.8.0.0'",
            "DMQ_INSTALL_DIR='/opt/dmq'",
            "DMQ_NODE_SOCKET_PATH='/dmq/ipc/node.socket'",
            "DMQ_NETWORK_MAGIC='2147483649'",
            "CARDANO_SHELLEY_GENESIS_FILE='/cardano/config/shelley-genesis.json'",
            "DMQ_HOST_ADDR='192.168.1.60'",
            "DMQ_PORT='6161'",
            "DMQ_RELAY_PEERS='192.168.1.30:6161'  # optional: DMQ relay peers",
        ],
        dmq_section
    );
}

#[test]
fn fails_when_a_required_dmq_value_is_not_set() {
    for key in [DMQ_HOST_ADDR, DMQ_NETWORK_MAGIC, NETWORK_MAGIC] {
        let mut store = full_store();
        store.unset(key);

        assert_eq!(
            Err(GenerationError::MissingRequiredValue {
                key: key.to_string()
            }),
            render_signer_setup_script(&store, GENERATED_BY, generated_at()),
            "{key}"
        );
    }
}

#[test]
fn unset_relay_peers_are_rendered_empty() {
    let mut store = full_store();
    store.unset(DMQ_RELAY_PEERS);

    let script = script(&store);

    assert_eq!(
        Some("DMQ_RELAY_PEERS=''  # optional: DMQ relay peers"),
        assignment(&script, "DMQ_RELAY_PEERS")
    );
}

#[test]
fn the_dmq_socket_and_magic_are_passed_to_the_signer() {
    let signer_env_vars = signer_env_vars(&script(&full_store()));

    for name in ["DMQ_NODE_SOCKET_PATH", "DMQ_NETWORK_MAGIC"] {
        assert!(
            signer_env_vars.contains(&name.to_string()),
            "{signer_env_vars:?}"
        );
    }
}

#[test]
fn the_required_values_and_the_constants_must_not_be_empty() {
    let script = script(&full_store());

    let line = assignment(&script, "REQUIRED_VARS").unwrap();
    for name in [
        "SERVICE_USER",
        "MITHRIL_INSTALL_DIR",
        "CARDANO_CLI_PATH",
        "NETWORK",
        "NETWORK_MAGIC",
        "DMQ_VERSION",
        "DMQ_INSTALL_DIR",
        "DMQ_HOST_ADDR",
    ] {
        assert!(
            line.contains(&format!("'{name}'")),
            "{name} must be required"
        );
    }
    for name in ["RELAY_ENDPOINT", "DMQ_RELAY_PEERS"] {
        assert!(!line.contains(&format!("'{name}'")), "{name} is optional");
    }
}

#[test]
fn fails_when_a_required_value_is_not_set() {
    let mut store = full_store();
    store.unset(SERVICE_USER);

    assert_eq!(
        Err(GenerationError::MissingRequiredValue {
            key: SERVICE_USER.to_string()
        }),
        render_signer_setup_script(&store, GENERATED_BY, generated_at())
    );
}

#[test]
fn fails_when_a_value_holds_a_newline() {
    let mut store = full_store();
    store.set(DB_DIRECTORY, "/cardano\n/db", Origin::User);

    assert_eq!(
        Err(GenerationError::MultilineValue {
            name: "DB_DIRECTORY".to_string()
        }),
        render_signer_setup_script(&store, GENERATED_BY, generated_at())
    );
}

#[test]
fn the_generation_date_is_written_in_utc_to_the_second() {
    let script = script(&full_store());

    assert!(
        script.contains("# Generated by mithril-setup TEST on 2026-01-02T03:04:05Z.\n"),
        "{script}"
    );
}

#[test]
fn the_public_script_is_generated_by_the_current_version_now() {
    let before = Utc::now().with_nanosecond(0).unwrap();
    let script = signer_setup_script(&full_store()).unwrap();
    let after = Utc::now();

    let prefix = format!(
        "# Generated by mithril-setup {} on ",
        env!("CARGO_PKG_VERSION")
    );
    let line = script
        .lines()
        .find_map(|line| line.strip_prefix(&prefix))
        .unwrap_or_else(|| panic!("No line starting with '{prefix}' in:\n{script}"));
    let generated_at = DateTime::parse_from_rfc3339(line.strip_suffix('.').unwrap())
        .unwrap()
        .to_utc();
    assert!(
        before <= generated_at && generated_at <= after,
        "{generated_at} is not between {before} and {after}"
    );
}
