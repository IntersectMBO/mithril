use super::helpers::*;

/// Run the given commands after sourcing the script generated for [full_store] with the
/// install directories `/srv/mithril` and `/srv/dmq`, with `write_file` and `jq` stubbed
/// so that nothing is written outside the test directory, and return their output, or
/// `None` without bash
fn run_with_custom_directories(dir: &Path, commands: &str) -> Option<String> {
    let mut store = full_store();
    store.set(MITHRIL_INSTALL_DIR, "/srv/mithril", Origin::User);
    store.set(DMQ_INSTALL_DIR, "/srv/dmq", Origin::User);
    let script_path = write_script(dir, &script(&store));

    run_sourced(
        &script_path,
        &format!(
            "write_file() {{ echo \"write_file $1\"; }}\n\
                     jq() {{ :; }}\n\
                     {commands}"
        ),
    )
}

/// `ExecStart` lines of the given output
fn exec_start_lines(output: &str) -> Vec<&str> {
    output.lines().filter(|line| line.starts_with("ExecStart=")).collect()
}

#[test]
fn the_units_run_the_binaries_of_the_install_directories() {
    let Some(output) = run_with_custom_directories(
        &test_dir!(),
        "install_systemd_unit() { printf '%s\\n' \"$2\"; }\n\
                 signer_install_service\n\
                 dmq_install_service",
    ) else {
        return;
    };

    assert_eq!(
        vec![
            "ExecStart=/srv/mithril/mithril-signer -vvv",
            "ExecStart=/srv/dmq/dmq-node --configuration-file /srv/dmq/config-bp.json \
                     --topology-file /srv/dmq/topology-bp.json --local-socket /dmq/ipc/node.socket \
                     --host-addr 192.168.1.60 --port 6161",
        ],
        exec_start_lines(&output)
    );
}

#[test]
fn the_signer_unit_loads_the_env_file_of_the_mithril_install_directory() {
    let Some(output) = run_with_custom_directories(
        &test_dir!(),
        "install_systemd_unit() { printf '%s\\n' \"$2\"; }\nsigner_install_service",
    ) else {
        return;
    };

    assert!(
        output.contains("EnvironmentFile=/srv/mithril/mithril-signer.env\n"),
        "{output}"
    );
}

#[test]
fn the_dmq_files_are_written_in_the_dmq_install_directory() {
    let Some(output) =
        run_with_custom_directories(&test_dir!(), "dmq_write_config\ndmq_write_topology")
    else {
        return;
    };

    let written: Vec<&str> = output
        .lines()
        .filter(|line| line.starts_with("write_file "))
        .collect();
    assert_eq!(
        vec![
            "write_file /srv/dmq/config-bp.json",
            "write_file /srv/dmq/topology-bp.json"
        ],
        written
    );
}

#[test]
fn uninstall_names_the_install_directories_it_keeps() {
    let dir = test_dir!();

    let Some(output) = run_with_custom_directories(
        &dir,
        &format!(
            "SYSTEMD_UNITS_DIR={}\n\
                     systemctl() {{ case \"$1\" in is-active | is-enabled) return 1 ;; esac; }}\n\
                     main uninstall",
            shell_quote(&dir.display().to_string())
        ),
    ) else {
        return;
    };

    assert!(
        output.contains(
            "Uninstalled. Kept /srv/mithril, /srv/dmq and the signer stores in \
                     /opt/mithril/stores"
        ),
        "{output}"
    );
}
