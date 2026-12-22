use std::os::unix::fs::PermissionsExt;

use super::helpers::*;

/// Paths of a test directory where the script installs the components
struct TestPaths {
    dir: PathBuf,
    mithril_install_dir: PathBuf,
    dmq_install_dir: PathBuf,
    work_dir: PathBuf,
}

impl TestPaths {
    fn new(dir: PathBuf) -> Self {
        let paths = Self {
            mithril_install_dir: dir.join("mithril"),
            dmq_install_dir: dir.join("dmq"),
            work_dir: dir.join("work"),
            dir,
        };
        for path in [&paths.mithril_install_dir, &paths.dmq_install_dir, &paths.work_dir] {
            std::fs::create_dir_all(path).unwrap();
        }
        paths
    }

    /// [full_store] with every directory of the install in the test directory
    fn store(&self) -> Store {
        let mut store = full_store();
        for (key, path) in [
            (MITHRIL_INSTALL_DIR, self.mithril_install_dir.clone()),
            (DMQ_INSTALL_DIR, self.dmq_install_dir.clone()),
            (DATA_STORES_DIRECTORY, self.dir.join("stores")),
            (DMQ_NODE_SOCKET_PATH, self.dir.join("ipc/node.socket")),
        ] {
            store.set(key, &path.display().to_string(), Origin::User);
        }
        store
    }

    /// Write a binary, not executable, that runs the given shell command, and return its
    /// path
    fn provided_binary(&self, name: &str, command: &str) -> PathBuf {
        let path = self.dir.join("provided").join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, format!("#!/bin/sh\n{command}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        path
    }
}

/// Source the script generated for the store of the given paths, run the given commands
/// in a subshell from the test directory, with `systemctl` stubbed with an active
/// service and `curl`, `sh` (the Mithril installer) and `id` stubbed, and return their
/// output (standard and error) followed by their exit status, or `None` without bash
fn run(paths: &TestPaths, commands: &str) -> Option<String> {
    let script_path = write_script(&paths.dir, &script(&paths.store()));
    run_sourced(
        &script_path,
        &format!(
            "cd {dir}\n\
                     WORK_DIR={work_dir}\n\
                     systemctl() {{ echo \"systemctl $*\"; }}\n\
                     curl() {{ echo \"curl $*\"; return 1; }}\n\
                     sh() {{ echo \"sh $*\"; return 1; }}\n\
                     id() {{ :; }}\n\
                     status=0\n\
                     (\n{commands}\n) 2>&1 || status=$?\n\
                     echo \"exit=$status\"",
            dir = shell_quote(&paths.dir.display().to_string()),
            work_dir = shell_quote(&paths.work_dir.display().to_string()),
        ),
    )
}

mod arguments {
    use super::*;

    /// Parse the given arguments, and print the command and the binary locations
    fn parse(paths: &TestPaths, arguments: &str) -> Option<String> {
        run(
            paths,
            &format!(
                "parse_arguments {arguments}\n\
                         echo \"$COMMAND|$SIGNER_BINARY_LOCATION|$DMQ_BINARY_LOCATION\""
            ),
        )
    }

    #[test]
    fn the_locations_follow_the_command_in_both_forms() {
        let paths = TestPaths::new(test_dir!());

        let Some(output) = parse(
            &paths,
            "install --mithril-signer-binary-location /bin/signer \
                     --dmq-binary-location=/bin/dmq",
        ) else {
            return;
        };

        assert_eq!("install|/bin/signer|/bin/dmq\nexit=0\n", output);
    }

    #[test]
    fn the_command_is_install_by_default() {
        let paths = TestPaths::new(test_dir!());

        let Some(output) = parse(&paths, "--dmq-binary-location /bin/dmq") else {
            return;
        };

        assert_eq!("install||/bin/dmq\nexit=0\n", output);
    }

    #[test]
    fn a_relative_location_is_made_absolute_from_the_current_directory() {
        let paths = TestPaths::new(test_dir!());

        let Some(output) = parse(
            &paths,
            "--mithril-signer-binary-location target/mithril-signer",
        ) else {
            return;
        };

        assert_eq!(
            format!(
                "install|{}/target/mithril-signer|\nexit=0\n",
                paths.dir.display()
            ),
            output
        );
    }

    #[test]
    fn a_command_without_option_has_no_location() {
        let paths = TestPaths::new(test_dir!());

        let Some(output) = parse(&paths, "uninstall") else {
            return;
        };

        assert_eq!("uninstall||\nexit=0\n", output);
    }

    #[test]
    fn invalid_arguments_fail_with_the_usage() {
        let paths = TestPaths::new(test_dir!());

        for (arguments, message) in [
            ("--force", "Unknown option: '--force'"),
            (
                "--dmq-binary-location",
                "--dmq-binary-location expects the path of a binary",
            ),
            (
                "--dmq-binary-location --mithril-signer-binary-location /bin/signer",
                "--dmq-binary-location expects the path of a binary",
            ),
            (
                "--mithril-signer-binary-location=",
                "--mithril-signer-binary-location expects the path of a binary",
            ),
            (
                "--dmq-binary-location /bin/dmq --dmq-binary-location=/bin/dmq",
                "--dmq-binary-location is given more than once",
            ),
            (
                "uninstall --dmq-binary-location /bin/dmq",
                "The binary locations are options of install only, not of 'uninstall'",
            ),
            (
                "--mithril-signer-binary-location /bin/signer help",
                "The binary locations are options of install only, not of 'help'",
            ),
        ] {
            let Some(output) = parse(&paths, arguments) else {
                return;
            };

            assert!(
                output.contains("[install | uninstall] [options]"),
                "{output}"
            );
            assert!(
                output.ends_with(&format!(
                    "[mithril-signer-setup] Error: {message}\nexit=1\n"
                )),
                "for {arguments}: {output}"
            );
        }
    }

    #[test]
    fn the_usage_lists_the_options() {
        let paths = TestPaths::new(test_dir!());

        let Some(output) = run(&paths, "main --help") else {
            return;
        };

        for option in ["--mithril-signer-binary-location", "--dmq-binary-location"] {
            assert!(output.contains(&format!("  {option} <path>")), "{output}");
        }
        assert!(output.ends_with("exit=0\n"), "{output}");
    }
}

mod checks {
    use super::*;

    fn check_locations(paths: &TestPaths, assignments: &str) -> Option<String> {
        run(paths, &format!("{assignments}\ncheck_binary_locations"))
    }

    #[test]
    fn accept_readable_files_of_the_installed_components() {
        let paths = TestPaths::new(test_dir!());
        let signer = paths.provided_binary("mithril-signer", "true");
        let dmq = paths.provided_binary("dmq-node", "true");

        let Some(output) = check_locations(
            &paths,
            &format!(
                "SIGNER_BINARY_LOCATION={}\nDMQ_BINARY_LOCATION={}",
                shell_quote(&signer.display().to_string()),
                shell_quote(&dmq.display().to_string())
            ),
        ) else {
            return;
        };

        assert_eq!("exit=0\n", output);
    }

    #[test]
    fn reject_a_missing_path_or_a_directory() {
        let paths = TestPaths::new(test_dir!());
        let missing = paths.dir.join("missing");

        for path in [&missing, &paths.dir] {
            let Some(output) = check_locations(
                &paths,
                &format!(
                    "DMQ_BINARY_LOCATION={}",
                    shell_quote(&path.display().to_string())
                ),
            ) else {
                return;
            };

            assert_eq!(
                format!(
                    "[mithril-signer-setup] Error: --dmq-binary-location: '{}' is not a \
                             file\nexit=1\n",
                    path.display()
                ),
                output
            );
        }
    }

    #[test]
    fn reject_an_unreadable_file() {
        let is_root = Command::new("id")
            .arg("-u")
            .output()
            .is_ok_and(|output| output.stdout == b"0\n");
        if is_root {
            // root reads any file
            return;
        }
        let paths = TestPaths::new(test_dir!());
        let signer = paths.provided_binary("mithril-signer", "true");
        std::fs::set_permissions(&signer, std::fs::Permissions::from_mode(0o000)).unwrap();

        let Some(output) = check_locations(
            &paths,
            &format!(
                "SIGNER_BINARY_LOCATION={}",
                shell_quote(&signer.display().to_string())
            ),
        ) else {
            return;
        };

        assert_eq!(
            format!(
                "[mithril-signer-setup] Error: --mithril-signer-binary-location: '{}' is \
                         not readable\nexit=1\n",
                signer.display()
            ),
            output
        );
    }

    #[test]
    fn the_download_tools_are_required_only_for_a_downloaded_component() {
        let paths = TestPaths::new(test_dir!());
        // `jq`, `install` and `systemctl` are found as functions, the download tools,
        // stubbed by `run`, are not found at all
        let requirements = "unset -f curl sh\njq() { :; }\ninstall() { :; }\nPATH=/nonexistent\n\
                                    check_requirements";

        for (locations, expected) in [
            (
                "SIGNER_BINARY_LOCATION=/s\nDMQ_BINARY_LOCATION=/d",
                "exit=0\n",
            ),
            (
                "SIGNER_BINARY_LOCATION=/s",
                "[mithril-signer-setup] Error: 'curl' is required, but it is not found in \
                         the PATH\nexit=1\n",
            ),
            (
                "DMQ_BINARY_LOCATION=/d",
                "[mithril-signer-setup] Error: 'curl' is required, but it is not found in \
                         the PATH\nexit=1\n",
            ),
        ] {
            let Some(output) = run(&paths, &format!("{locations}\n{requirements}")) else {
                return;
            };

            assert_eq!(expected, output, "for {locations}");
        }
    }

    #[test]
    fn a_provided_dmq_node_is_not_limited_to_x86_64() {
        let paths = TestPaths::new(test_dir!());

        let Some(output) = run(
            &paths,
            "DMQ_BINARY_LOCATION=/d\nuname() { echo aarch64; }\ndmq_check_variables",
        ) else {
            return;
        };

        assert_eq!("exit=0\n", output);
    }

    #[test]
    fn a_bad_location_fails_before_sudo_is_asked() {
        let paths = TestPaths::new(test_dir!());

        let Some(output) = run(
            &paths,
            "jq() { :; }\nuname() { echo x86_64; }\n\
                     main install --dmq-binary-location missing/dmq-node",
        ) else {
            return;
        };

        assert!(
            output.ends_with(&format!(
                "[mithril-signer-setup] Error: --dmq-binary-location: \
                         '{}/missing/dmq-node' is not a file\nexit=1\n",
                paths.dir.display()
            )),
            "{output}"
        );
        assert!(
            !output.lines().any(|line| line.starts_with("sudo")),
            "{output}"
        );
    }
}

mod install {
    use super::*;

    #[test]
    fn the_provided_signer_is_copied_verified_then_installed() {
        let paths = TestPaths::new(test_dir!());
        let signer = paths.provided_binary("mithril-signer", "echo mithril-signer 0.2.999");

        let Some(output) = run(
            &paths,
            &format!(
                "SIGNER_BINARY_LOCATION={}\n\
                         signer_fetch_binary\nsigner_stop_service\nsigner_install_binary",
                shell_quote(&signer.display().to_string())
            ),
        ) else {
            return;
        };

        assert_eq!(
            format!(
                "[mithril-signer-setup] Using the Mithril signer provided at {signer}\n\
                         [mithril-signer-setup] Version of the provided binary: mithril-signer 0.2.999\n\
                         systemctl is-active --quiet mithril-signer\n\
                         [mithril-signer-setup] Stopping the service mithril-signer\n\
                         sudo systemctl stop mithril-signer\n\
                         systemctl stop mithril-signer\n\
                         sudo install -m 0755 {work}/mithril-signer/mithril-signer \
                         {install}/mithril-signer\n\
                         [mithril-signer-setup] Installed {install}/mithril-signer\n\
                         exit=0\n",
                signer = signer.display(),
                work = paths.work_dir.display(),
                install = paths.mithril_install_dir.display(),
            ),
            output
        );
        let installed = paths.mithril_install_dir.join("mithril-signer");
        assert_eq!(
            std::fs::read(&signer).unwrap(),
            std::fs::read(&installed).unwrap()
        );
        assert_eq!(
            0o755,
            std::fs::metadata(&installed).unwrap().permissions().mode() & 0o777
        );
    }

    #[test]
    fn the_provided_dmq_node_is_copied_verified_then_installed() {
        let paths = TestPaths::new(test_dir!());
        let dmq = paths.provided_binary("dmq-node", "echo dmq-node version: 0.9.0.0");

        let Some(output) = run(
            &paths,
            &format!(
                "DMQ_BINARY_LOCATION={}\n\
                         dmq_fetch_binary\ndmq_stop_service\ndmq_install_binary",
                shell_quote(&dmq.display().to_string())
            ),
        ) else {
            return;
        };

        assert_eq!(
            format!(
                "[mithril-signer-setup] Using the DMQ node provided at {dmq}\n\
                         [mithril-signer-setup] Version of the provided binary: dmq-node version: 0.9.0.0\n\
                         systemctl is-active --quiet dmq-bp\n\
                         [mithril-signer-setup] Stopping the service dmq-bp\n\
                         sudo systemctl stop dmq-bp\n\
                         systemctl stop dmq-bp\n\
                         sudo install -m 0755 {work}/dmq-node/dmq-node {install}/dmq-node\n\
                         [mithril-signer-setup] Installed {install}/dmq-node\n\
                         exit=0\n",
                dmq = dmq.display(),
                work = paths.work_dir.display(),
                install = paths.dmq_install_dir.display(),
            ),
            output
        );
        assert!(paths.dmq_install_dir.join("dmq-node").exists());
    }

    #[test]
    fn a_provided_binary_that_does_not_run_leaves_the_running_service_untouched() {
        let paths = TestPaths::new(test_dir!());
        let signer = paths.provided_binary("mithril-signer", "exit 1");
        let dmq = paths.provided_binary("dmq-node", "exit 1");

        for (assignment, function, message, installed) in [
            (
                format!("SIGNER_BINARY_LOCATION={}", signer.display()),
                "signer_fetch_binary",
                "The provided Mithril signer does not run on this host",
                paths.mithril_install_dir.join("mithril-signer"),
            ),
            (
                format!("DMQ_BINARY_LOCATION={}", dmq.display()),
                "dmq_fetch_binary",
                "The provided DMQ node does not run on this host",
                paths.dmq_install_dir.join("dmq-node"),
            ),
        ] {
            let Some(output) = run(&paths, &format!("{assignment}\n{function}")) else {
                return;
            };

            assert!(
                output.ends_with(&format!(
                    "[mithril-signer-setup] Error: {message}\nexit=1\n"
                )),
                "{output}"
            );
            assert!(!output.contains("systemctl"), "{output}");
            assert!(!installed.exists());
        }
    }

    #[test]
    fn a_failed_download_suggests_to_provide_the_binary() {
        let paths = TestPaths::new(test_dir!());

        for (function, message, installed) in [
            (
                "signer_fetch_binary",
                "Could not download the Mithril signer: you can download or build it \
                         yourself, then provide it with --mithril-signer-binary-location <path>",
                paths.mithril_install_dir.join("mithril-signer"),
            ),
            (
                "dmq_fetch_binary",
                "Could not download the DMQ node 0.8.0.0: you can download or build it \
                         yourself, then provide it with --dmq-binary-location <path>",
                paths.dmq_install_dir.join("dmq-node"),
            ),
        ] {
            // `curl` is stubbed to fail by `run`
            let Some(output) = run(&paths, function) else {
                return;
            };

            assert!(
                output.ends_with(&format!(
                    "[mithril-signer-setup] Error: {message}\nexit=1\n"
                )),
                "{output}"
            );
            assert!(!output.contains("systemctl"), "{output}");
            assert!(!installed.exists());
        }
    }

    #[test]
    fn install_with_both_binaries_provided_downloads_nothing() {
        let paths = TestPaths::new(test_dir!());
        let signer = paths.provided_binary("mithril-signer", "echo mithril-signer 0.2.999");
        let dmq = paths.provided_binary("dmq-node", "echo dmq-node version: 0.9.0.0");

        let Some(output) = run(
            &paths,
            &format!(
                "SYSTEMD_UNITS_DIR={dir}\n\
                         jq() {{ echo '{{}}'; }}\n\
                         chown() {{ :; }}\n\
                         main install --mithril-signer-binary-location {signer} \
                         --dmq-binary-location={dmq}",
                dir = shell_quote(&paths.dir.display().to_string()),
                signer = shell_quote(&signer.display().to_string()),
                dmq = shell_quote(&dmq.display().to_string()),
            ),
        ) else {
            return;
        };

        assert!(output.ends_with("exit=0\n"), "{output}");
        assert!(!output.contains("curl"), "{output}");
        assert!(!output.contains("Downloading"), "{output}");
        assert!(paths.mithril_install_dir.join("mithril-signer").exists());
        assert!(paths.dmq_install_dir.join("dmq-node").exists());
    }

    /// Run `main install` with the given commands first, both services active, the
    /// Mithril signer and the DMQ node provided by the given binaries
    fn install_with(
        paths: &TestPaths,
        commands: &str,
        signer: &Path,
        dmq: &Path,
    ) -> Option<String> {
        run(
            paths,
            &format!(
                "SYSTEMD_UNITS_DIR={dir}\n\
                         jq() {{ echo '{{}}'; }}\n\
                         chown() {{ :; }}\n\
                         {commands}\n\
                         main install --mithril-signer-binary-location {signer} \
                         --dmq-binary-location {dmq}",
                dir = shell_quote(&paths.dir.display().to_string()),
                signer = shell_quote(&signer.display().to_string()),
                dmq = shell_quote(&dmq.display().to_string()),
            ),
        )
    }

    /// Assert that the install failed with the given message, before any service was
    /// stopped or any binary installed, the previous DMQ node kept
    fn assert_fails_with_the_services_untouched(paths: &TestPaths, output: &str, message: &str) {
        assert!(
            output.ends_with(&format!(
                "[mithril-signer-setup] Error: {message}\nexit=1\n"
            )),
            "{output}"
        );
        assert!(!output.contains("systemctl stop"), "{output}");
        assert!(!output.contains("install -m 0755"), "{output}");
        assert_eq!(
            "previous",
            std::fs::read_to_string(paths.dmq_install_dir.join("dmq-node")).unwrap()
        );
        assert!(!paths.mithril_install_dir.join("mithril-signer").exists());
    }

    #[test]
    fn a_failed_signer_leaves_the_running_dmq_node_untouched() {
        let paths = TestPaths::new(test_dir!());
        std::fs::write(paths.dmq_install_dir.join("dmq-node"), "previous").unwrap();
        let dmq = paths.provided_binary("dmq-node", "echo dmq-node version: 0.9.0.0");
        let signer = paths.provided_binary("mithril-signer", "exit 1");

        let Some(output) = install_with(&paths, "", &signer, &dmq) else {
            return;
        };

        assert_fails_with_the_services_untouched(
            &paths,
            &output,
            "The provided Mithril signer does not run on this host",
        );
    }

    #[test]
    fn a_failed_signer_download_leaves_the_running_dmq_node_untouched() {
        let paths = TestPaths::new(test_dir!());
        std::fs::write(paths.dmq_install_dir.join("dmq-node"), "previous").unwrap();
        let dmq = paths.provided_binary("dmq-node", "echo dmq-node version: 0.9.0.0");

        // `curl` is stubbed to fail by `run`
        let Some(output) = run(
            &paths,
            &format!(
                "SYSTEMD_UNITS_DIR={dir}\n\
                         jq() {{ echo '{{}}'; }}\n\
                         chown() {{ :; }}\n\
                         main install --dmq-binary-location {dmq}",
                dir = shell_quote(&paths.dir.display().to_string()),
                dmq = shell_quote(&dmq.display().to_string()),
            ),
        ) else {
            return;
        };

        assert_fails_with_the_services_untouched(
            &paths,
            &output,
            "Could not download the Mithril signer: you can download or build it \
                     yourself, then provide it with --mithril-signer-binary-location <path>",
        );
    }

    #[test]
    fn a_failed_dmq_node_leaves_the_running_services_untouched() {
        let paths = TestPaths::new(test_dir!());
        std::fs::write(paths.dmq_install_dir.join("dmq-node"), "previous").unwrap();
        let dmq = paths.provided_binary("dmq-node", "exit 1");
        let signer = paths.provided_binary("mithril-signer", "echo mithril-signer 0.2.999");

        let Some(output) = install_with(&paths, "", &signer, &dmq) else {
            return;
        };

        assert_fails_with_the_services_untouched(
            &paths,
            &output,
            "The provided DMQ node does not run on this host",
        );
    }

    #[test]
    fn a_failed_rendering_of_the_dmq_files_leaves_the_running_services_untouched() {
        let paths = TestPaths::new(test_dir!());
        std::fs::write(paths.dmq_install_dir.join("dmq-node"), "previous").unwrap();
        let dmq = paths.provided_binary("dmq-node", "echo dmq-node version: 0.9.0.0");
        let signer = paths.provided_binary("mithril-signer", "echo mithril-signer 0.2.999");

        let Some(output) = install_with(&paths, "jq() { return 1; }", &signer, &dmq) else {
            return;
        };

        assert_fails_with_the_services_untouched(
            &paths,
            &output,
            "Could not render the configuration of the DMQ node",
        );
    }

    #[test]
    fn install_checks_every_binary_then_stops_installs_and_starts_the_services() {
        let paths = TestPaths::new(test_dir!());
        let dmq = paths.provided_binary("dmq-node", "echo dmq-node version: 0.9.0.0");
        let signer = paths.provided_binary("mithril-signer", "echo mithril-signer 0.2.999");

        let Some(output) = install_with(&paths, "", &signer, &dmq) else {
            return;
        };

        assert!(output.ends_with("exit=0\n"), "{output}");
        let steps: Vec<&str> = output
            .lines()
            .filter_map(|line| {
                if line.contains("Version of the provided binary: dmq-node") {
                    Some("check dmq-node")
                } else if line.contains("Version of the provided binary: mithril-signer") {
                    Some("check mithril-signer")
                } else if line.contains("Wrote the env file ") {
                    Some("env file")
                } else if line.starts_with("sudo systemctl stop ") {
                    Some(&line["sudo systemctl ".len()..])
                } else if line.starts_with("sudo install -m 0755 ") {
                    line.rsplit('/').next()
                } else if line.starts_with("sudo systemctl restart ")
                    || line == "sudo systemctl daemon-reload"
                {
                    Some(&line["sudo systemctl ".len()..])
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(
            vec![
                "check dmq-node",
                "check mithril-signer",
                "stop mithril-signer",
                "stop dmq-bp",
                "dmq-node",
                "mithril-signer",
                "env file",
                "daemon-reload",
                "restart dmq-bp",
                "restart mithril-signer",
            ],
            steps
        );
    }
}
