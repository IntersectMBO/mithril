use std::os::unix::fs::PermissionsExt;

use super::helpers::*;

/// `systemctl` stub of an installed service: active and enabled
const SYSTEMCTL_STUB: &str = "systemctl() { echo \"systemctl $*\"; }";

/// Run the given commands in a subshell, after sourcing the script generated for
/// [full_store] in the given directory, as a user with `sudo` stubbed, and return their
/// output (standard and error) followed by their exit status, or `None` without bash
fn run(dir: &Path, commands: &str) -> Option<String> {
    let script_path = write_script(dir, &script(&full_store()));
    run_sourced(
        &script_path,
        &format!(
            "{SYSTEMCTL_STUB}\n\
                     status=0\n\
                     (\n{commands}\n) 2>&1 || status=$?\n\
                     echo \"exit=$status\""
        ),
    )
}

#[test]
fn the_services_are_started_through_sudo() {
    let Some(output) = run(&test_dir!(), "signer_start_service\ndmq_start_service") else {
        return;
    };

    assert_eq!(
        "[mithril-signer-setup] Starting the service mithril-signer\n\
                 sudo systemctl enable mithril-signer\n\
                 systemctl enable mithril-signer\n\
                 sudo systemctl restart mithril-signer\n\
                 systemctl restart mithril-signer\n\
                 [mithril-signer-setup] Starting the service dmq-bp\n\
                 sudo systemctl enable dmq-bp\n\
                 systemctl enable dmq-bp\n\
                 sudo systemctl restart dmq-bp\n\
                 systemctl restart dmq-bp\n\
                 exit=0\n",
        output
    );
}

#[test]
fn the_status_of_a_service_is_read_without_sudo() {
    let Some(output) = run(&test_dir!(), "signer_summary >/dev/null; dmq_summary") else {
        return;
    };

    assert!(
        output.contains("systemctl --no-pager status dmq-bp"),
        "{output}"
    );
    assert!(
        !output.lines().any(|line| line.starts_with("sudo")),
        "{output}"
    );
}

/// Lines logged by the script in the given output
fn logs(output: &str) -> Vec<&str> {
    output
        .lines()
        .filter(|line| line.starts_with("[mithril-signer-setup]"))
        .collect()
}

#[test]
fn the_signer_summary_warns_first_without_a_mithril_relay() {
    let Some(output) = run(&test_dir!(), "RELAY_ENDPOINT=''\nsigner_summary") else {
        return;
    };

    assert_eq!(
        vec![
            "[mithril-signer-setup] Warning: RELAY_ENDPOINT is empty, so the signer contacts the aggregator directly from this machine",
            "[mithril-signer-setup] Warning: the production deployment, required on mainnet, goes through a Mithril relay on a Cardano relay: set it up with the manual, set RELAY_ENDPOINT at the top of this script and run it again (not needed for a naive deployment on a test network), see: https://mithril.network/doc/manual/operate/run-signer-node/relay-node#set-up-the-mithril-relay",
        ],
        logs(&output)[..2]
    );
    assert!(
        output.starts_with("systemctl --no-pager status mithril-signer\n"),
        "{output}"
    );
}

#[test]
fn the_signer_summary_names_the_mithril_relay() {
    let Some(output) = run(
        &test_dir!(),
        "RELAY_ENDPOINT='http://192.168.1.50:3132'\nsigner_summary",
    ) else {
        return;
    };

    assert_eq!(
        "[mithril-signer-setup] The signer reaches the aggregator through the Mithril relay http://192.168.1.50:3132",
        logs(&output)[0]
    );
    assert!(!output.contains("Warning"), "{output}");
}

#[test]
fn the_summary_lists_the_relays_and_the_steps_left_to_do() {
    let Some(output) = run(&test_dir!(), "dmq_summary") else {
        return;
    };

    assert!(
        output.contains("The DMQ node connects to the DMQ nodes of your relays: 192.168.1.30:6161"),
        "{output}"
    );
    assert!(
        output.contains("- set up the DMQ node of each of your relays (192.168.1.30:6161)"),
        "{output}"
    );
    assert!(!output.contains("Warning"), "{output}");
}

#[test]
fn the_summary_warns_first_when_the_dmq_node_has_no_peer() {
    let Some(output) = run(&test_dir!(), "DMQ_RELAY_PEERS=''\ndmq_summary") else {
        return;
    };

    let logs: Vec<&str> = output
        .lines()
        .filter(|line| line.starts_with("[mithril-signer-setup]"))
        .collect();
    assert_eq!(
        vec![
            "[mithril-signer-setup] Warning: the DMQ node runs without any peer, so the signatures of the signer do not reach the DMQ network (they still reach the aggregator)",
            "[mithril-signer-setup] Warning: set up the DMQ node of each of your relays, set them in DMQ_RELAY_PEERS at the top of this script and run it again",
        ],
        logs[..2]
    );
    assert!(!output.contains("connects to"), "{output}");
}

#[test]
fn a_file_is_written_as_the_user_then_installed_through_sudo() {
    let dir = test_dir!();
    let work_dir = dir.join("work");
    std::fs::create_dir_all(&work_dir).unwrap();
    let path = dir.join("config.json");

    let Some(output) = run(
        &dir,
        &format!(
            "WORK_DIR={}\nwrite_file {} '{{\"key\": \"it'\\''s\"}}'",
            shell_quote(&work_dir.display().to_string()),
            shell_quote(&path.display().to_string())
        ),
    ) else {
        return;
    };

    let lines: Vec<&str> = output.lines().collect();
    assert_eq!(3, lines.len(), "{output}");
    assert!(
        lines[0].starts_with(&format!("sudo install -m 0644 {}/", work_dir.display()))
            && lines[0].ends_with(&format!(" {}.tmp", path.display())),
        "{output}"
    );
    assert_eq!(
        format!("sudo mv -f {path}.tmp {path}", path = path.display()),
        lines[1]
    );
    assert_eq!("exit=0", lines[2]);
    assert_eq!(
        "{\"key\": \"it's\"}\n",
        std::fs::read_to_string(&path).unwrap()
    );
    assert_eq!(
        0o644,
        std::fs::metadata(&path).unwrap().permissions().mode() & 0o777
    );
    assert_eq!(
        0,
        std::fs::read_dir(&work_dir).unwrap().count(),
        "the temporary file must be removed"
    );
}

#[test]
fn nothing_runs_through_sudo_when_the_script_runs_as_root() {
    let dir = test_dir!();
    std::fs::write(dir.join("mithril-signer.service"), "[Unit]\n").unwrap();

    let Some(output) = run(
        &dir,
        &format!(
            "is_root() {{ return 0; }}\n\
                     SYSTEMD_UNITS_DIR={}\n\
                     main uninstall",
            shell_quote(&dir.display().to_string())
        ),
    ) else {
        return;
    };

    assert!(output.contains("systemctl stop mithril-signer"), "{output}");
    assert!(
        !output.lines().any(|line| line.starts_with("sudo")),
        "{output}"
    );
    assert!(output.ends_with("exit=0\n"), "{output}");
    assert!(!dir.join("mithril-signer.service").exists());
}

#[test]
fn check_privileges_fails_without_sudo() {
    let Some(output) = run(
        &test_dir!(),
        "unset -f sudo\nPATH=/nonexistent\ncheck_privileges",
    ) else {
        return;
    };

    assert_eq!(
        "[mithril-signer-setup] Error: 'sudo' is required to run the commands that change \
                 the system, or run this script as root\n\
                 exit=1\n",
        output
    );
}

#[test]
fn check_privileges_fails_when_sudo_refuses() {
    let Some(output) = run(&test_dir!(), "sudo() { return 1; }\ncheck_privileges") else {
        return;
    };

    assert_eq!(
        "[mithril-signer-setup] Some commands change the system: they run as root through sudo\n\
                 [mithril-signer-setup] Error: sudo refused the commands that change the system\n\
                 exit=1\n",
        output
    );
}

#[test]
fn install_checks_the_privileges_before_any_download() {
    let Some(output) = run(
        &test_dir!(),
        // The service user of the test store does not exist on the test host
        "id() { :; }\n\
                 uname() { echo x86_64; }\n\
                 curl() { echo \"curl $*\"; }\n\
                 sudo() { return 1; }\n\
                 main install",
    ) else {
        return;
    };

    assert!(
        output.contains("Error: sudo refused the commands that change the system"),
        "{output}"
    );
    assert!(!output.contains("curl"), "{output}");
    assert!(output.ends_with("exit=1\n"), "{output}");
}
