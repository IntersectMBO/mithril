use super::helpers::*;

/// Run `main` with the given arguments in a subshell, as a user with `sudo` and
/// `systemctl` stubbed and the systemd units in the given directory, and return its
/// output (standard and error) followed by its exit status, or `None` without bash
fn run_main(
    script_path: &Path,
    units_dir: &Path,
    systemctl_stub: &str,
    args: &str,
) -> Option<String> {
    run_sourced(
        script_path,
        &format!(
            "SYSTEMD_UNITS_DIR='{}'\n\
                     systemctl() {{ {systemctl_stub} }}\n\
                     status=0\n\
                     ( main {args} ) 2>&1 || status=$?\n\
                     echo \"exit=$status\"",
            units_dir.display()
        ),
    )
}

/// `systemctl` stub of an installed service: active and enabled
const ACTIVE_SERVICE: &str = "echo \"systemctl $*\"; return 0;";

/// `systemctl` stub of a service that is not installed
const MISSING_SERVICE: &str =
    "echo \"systemctl $*\"; case \"$1\" in is-active | is-enabled) return 1 ;; esac;";

#[test]
fn uninstall_stops_and_disables_the_signer_then_the_dmq_node_and_removes_their_units() {
    let dir = test_dir!();
    let script_path = write_script(&dir, &script(&full_store()));
    let signer_unit_path = dir.join("mithril-signer.service");
    let dmq_unit_path = dir.join("dmq-bp.service");
    std::fs::write(&signer_unit_path, "[Unit]\n").unwrap();
    std::fs::write(&dmq_unit_path, "[Unit]\n").unwrap();

    let Some(output) = run_main(&script_path, &dir, ACTIVE_SERVICE, "uninstall") else {
        return;
    };

    assert_eq!(
        format!(
            "[mithril-signer-setup] Some commands change the system: they run as root through sudo\n\
                     sudo -v\n\
                     systemctl is-active --quiet mithril-signer\n\
                     [mithril-signer-setup] Stopping the service mithril-signer\n\
                     sudo systemctl stop mithril-signer\n\
                     systemctl stop mithril-signer\n\
                     systemctl is-enabled --quiet mithril-signer\n\
                     [mithril-signer-setup] Disabling the service mithril-signer\n\
                     sudo systemctl disable mithril-signer\n\
                     systemctl disable mithril-signer\n\
                     sudo rm -f {signer_unit}\n\
                     [mithril-signer-setup] Removed the service {signer_unit}\n\
                     systemctl is-active --quiet dmq-bp\n\
                     [mithril-signer-setup] Stopping the service dmq-bp\n\
                     sudo systemctl stop dmq-bp\n\
                     systemctl stop dmq-bp\n\
                     systemctl is-enabled --quiet dmq-bp\n\
                     [mithril-signer-setup] Disabling the service dmq-bp\n\
                     sudo systemctl disable dmq-bp\n\
                     systemctl disable dmq-bp\n\
                     sudo rm -f {dmq_unit}\n\
                     [mithril-signer-setup] Removed the service {dmq_unit}\n\
                     sudo systemctl daemon-reload\n\
                     systemctl daemon-reload\n\
                     [mithril-signer-setup] Uninstalled. Kept /opt/mithril, /opt/dmq and the signer stores in /opt/mithril/stores\n\
                     exit=0\n",
            signer_unit = signer_unit_path.display(),
            dmq_unit = dmq_unit_path.display()
        ),
        output
    );
    assert!(
        !signer_unit_path.exists(),
        "the signer unit must be removed"
    );
    assert!(!dmq_unit_path.exists(), "the DMQ node unit must be removed");
}

#[test]
fn uninstall_succeeds_when_the_signer_is_not_installed() {
    let dir = test_dir!();
    let script_path = write_script(&dir, &script(&full_store()));

    let Some(output) = run_main(&script_path, &dir, MISSING_SERVICE, "uninstall") else {
        return;
    };

    assert!(
        output.contains("The service mithril-signer is not installed"),
        "{output}"
    );
    assert!(!output.contains("systemctl stop"), "{output}");
    assert!(!output.contains("systemctl disable"), "{output}");
    assert!(output.ends_with("exit=0\n"), "{output}");
}

#[test]
fn uninstall_does_not_check_the_values_of_the_installation() {
    let dir = test_dir!();
    let mut store = full_store();
    store.set(SERVICE_USER, "no-such-user-for-the-test", Origin::User);
    let script_path = write_script(&dir, &script(&store));

    let Some(output) = run_main(&script_path, &dir, MISSING_SERVICE, "uninstall") else {
        return;
    };

    assert!(output.ends_with("exit=0\n"), "{output}");
}

#[test]
fn help_prints_the_usage() {
    let dir = test_dir!();
    let script_path = write_script(&dir, &script(&full_store()));

    let Some(output) = run_main(&script_path, &dir, MISSING_SERVICE, "--help") else {
        return;
    };

    assert!(output.contains("[install | uninstall]"), "{output}");
    assert!(!output.contains("systemctl"), "{output}");
    assert!(output.ends_with("exit=0\n"), "{output}");
}

#[test]
fn an_unknown_command_fails_with_the_usage() {
    let dir = test_dir!();
    let script_path = write_script(&dir, &script(&full_store()));

    let Some(output) = run_main(&script_path, &dir, MISSING_SERVICE, "remove") else {
        return;
    };

    assert!(output.contains("[install | uninstall]"), "{output}");
    assert!(
        output.contains("Error: Unknown command: 'remove'"),
        "{output}"
    );
    assert!(!output.contains("systemctl"), "{output}");
    assert!(output.ends_with("exit=1\n"), "{output}");
}

#[test]
fn more_than_one_command_fails_with_the_usage() {
    let dir = test_dir!();
    let script_path = write_script(&dir, &script(&full_store()));

    let Some(output) = run_main(&script_path, &dir, MISSING_SERVICE, "uninstall install") else {
        return;
    };

    assert!(
        output.contains("Error: Expected at most one command, got: uninstall install"),
        "{output}"
    );
    assert!(!output.contains("systemctl"), "{output}");
    assert!(output.ends_with("exit=1\n"), "{output}");
}
